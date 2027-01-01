// The engine host shared by the SharedWorker and dedicated-worker entry points.
/// <reference types="vite/client" />
import init, { DeviceJoiner, DeviceLinker, VelvetWasm } from "../../pkg/velvet_wasm.js";
import type { AppCheck } from "../core/generated/AppCheck";
import type { LinkState } from "../core/generated/LinkState";
import type { Plan } from "../core/generated/Plan";
import type { SyncFailure } from "../core/generated/SyncFailure";
import { webDeviceName } from "../lib/deviceName";
import { ownSyncUrl } from "../lib/server";
import {
  type AccountState,
  type AbortOutcome,
  BUSY_TEXT,
  type Event,
  type FromWorker,
  type JoinCheck,
  type JoinMode,
  type Me,
  type Notice,
  type Request,
  type RotateOutcome,
  type ServerInfo,
  type ServerProbe,
  type SignInStep,
  type BillingSession,
  TERMS_CHANGED,
  type SyncState,
  TASKWARRIOR_TOKEN,
  type TaskwarriorSetup,
  type ToWorker,
  type TokenExpiry,
  toErrorBody,
} from "./rpc";
import {
  type PutBack,
  type Replayed,
  type SessionConfig,
  type Signed,
  adoptPending,
  chooseLocalOnly,
  configOf,
  deviceModeOf,
  finishAdopted,
  forgetAccount,
  isMoved,
  pendingOutcome,
  settleAborted,
  signedSession,
  syncAttempt,
} from "./session";
import { type PendingKey, clearAll, del, get, put, settings } from "./settings";
import { createLiveStream } from "./liveStream";
import { type StartupSync, createStartupSync } from "./startupSync";
import { type LinkedSession, type Signed as NewSession, createSignIn } from "./signin";
import { createWaitingEdits } from "./waitingEdits";
import { currentTz, msUntilMidnight, setTzOverride, todayIn, tzTracker } from "./time";

const DB_NAME = "velvet";
const EDIT_SYNC_DELAY_MS = 2000;
const VISIBLE_SYNC_INTERVAL_MS = 60_000;
const PORT_TIMEOUT_MS = 90_000;
const SWEEP_INTERVAL_MS = 30_000;

// Playwright's page.clock does not reach workers, so tests shift the worker's clock through
// the `testNow` request. Only an e2e build (VITE_E2E=1, set by the e2e webServer) honours it;
// otherwise the offset is always 0.
let nowOffset = 0;
const now = () => Date.now() + nowOffset;

// ---- settings (see settings.ts), owned by this worker only ----


const J = JSON.stringify;

// The strength meter (zxcvbn) is its own wasm module, about a third of the engine's size: loaded on the first score a
// password screen asks for, once per worker. A failed load is tried again on the next score.
type StrengthModule = typeof import("../../pkg-strength/velvet_strength.js");
let strengthModule: Promise<StrengthModule> | null = null;
function loadStrength(): Promise<StrengthModule> {
  if (strengthModule === null) {
    const loading = import("../../pkg-strength/velvet_strength.js").then(async (m) => {
      await m.default();
      return m;
    });
    loading.catch(() => {
      if (strengthModule === loading) strengthModule = null;
    });
    strengthModule = loading;
  }
  return strengthModule;
}

/** An error the page reads as the core's (`kind`, `message`). */
const coreError = (kind: string, message: string, code?: string) => new Error(J({ kind, message, ...(code !== undefined && { code }) }));

const SIGNED_OUT = "Signed out. Sign in again to keep syncing.";

export interface PortLike {
  postMessage(m: FromWorker): void;
}

/** Starts the engine (once per worker) and returns the connection handler. */
export function createEngineHost(): { attach(port: PortLike): (msg: ToWorker) => void; ready: Promise<void> } {
  type PortState = { visible: boolean; lastSeen: number };
  const ports = new Map<PortLike, PortState>();

  function post(port: PortLike, m: FromWorker) {
    try {
      port.postMessage(m);
    } catch (e) {
      console.error("velvet worker: post failed", e);
    }
  }

  function broadcast(e: Event) {
    for (const port of ports.keys()) post(port, e);
  }

  // ---- sync scheduler ----

  let syncState: SyncState = { status: "idle", lastSyncedMs: null };
  let inflight: Promise<SyncState> | null = null;
  let rerun = false;
  let editTimer: ReturnType<typeof setTimeout> | undefined;
  let velvet: VelvetWasm;
  let zone: ReturnType<typeof tzTracker> | undefined;
  // Bumped when the device's session or mode changes, so an in-flight sync cannot overwrite the newer state.
  let keyEpoch = 0;
  // True while a sign-in, a join or a key replacement runs: the scheduler stays off the engine until it is done.
  let joining = false;
  // Set once the engine is open: until then there is nothing to sync.
  let startup: StartupSync | undefined;

  // What voided syncs did (see `exclusive`): said with the next state, unless the device left its account meanwhile.
  let held: Notice = {};

  /** Tells the pages the state, then what just happened (`did`), if anything did: as one notice, since a page shows only the last. */
  function setSyncState(next: SyncState, did: Notice = {}) {
    syncState = next;
    broadcast({ type: "sync", state: syncState });
    const notice = both(held, did);
    held = {};
    if (next.status !== "local" && Object.values(notice).some(Boolean)) broadcast({ type: "notice", notice });
    reconcileLive();
  }

  /** Two notices as one; what the later one says wins. */
  const both = (a: Notice, b: Notice): Notice => ({
    applied: b.applied || a.applied,
    leftOut: b.leftOut || a.leftOut,
    putBack: b.putBack || a.putBack,
    keySettled: b.keySettled ?? a.keySettled,
  });

  // ---- the core, as the session modules take it ----

  const me = async (server: string, token: string) => JSON.parse(await VelvetWasm.me(server, token)) as Me;
  const rejoin = async (cfg: SessionConfig): Promise<Replayed> => {
    const out = JSON.parse(await velvet.rejoin(J(cfg))) as { applied: number; left_out: number };
    return { applied: out.applied, leftOut: out.left_out };
  };
  const putBackOf = (json: string): PutBack => {
    const out = JSON.parse(json) as { put_back: number; left_out: number };
    return { putBack: out.put_back, leftOut: out.left_out };
  };
  const joinSession = async (cfg: SessionConfig, last: string | null, mode: JoinMode | null) => putBackOf(await velvet.joinSession(J(cfg), last, mode));
  const newSession = async (json: Promise<string>) => JSON.parse(await json) as NewSession;

  const knowsAccount = (clientId: string, last: string | null) => velvet.knowsAccount(clientId, last);

  /** Whether the server dropped this version (see the core's `min_app`). */
  const tooOld = async (server: string, again: boolean): Promise<boolean> => {
    const last = await get("minApp");
    const { known, too_old } = JSON.parse(await VelvetWasm.appCheck(server, last && J(last), Date.now(), again)) as AppCheck;
    // Not stored: asked again by the next sync.
    if (known !== null && known.asked_ms !== last?.asked_ms) await put("minApp", known).catch((e: unknown) => console.error("velvet worker: minimum version not stored", e));
    return too_old;
  };

  const signIn = createSignIn({
    settings,
    deviceName: webDeviceName(self.navigator.userAgent),
    normalizeServer: (s) => VelvetWasm.normalizeServer(s),
    info: async (server) => JSON.parse(await VelvetWasm.accountInfo(server)) as ServerInfo,
    signup: async (server, email, password, name, invite, free) => {
      await VelvetWasm.appSupported(server);
      return newSession(VelvetWasm.signup(server, email, password, name, invite, free && JSON.stringify(free)));
    },
    login: async (server, email, password, name, second) => {
      await VelvetWasm.appSupported(server);
      return newSession(VelvetWasm.login(server, email, password, name, second.code, second.passkey && J(second.passkey)));
    },
    link: async (code, name) => {
      const j = await DeviceJoiner.start(code, name);
      return { server: j.server, number: j.number, poll: async () => JSON.parse(await j.poll()) as LinkedSession | null };
    },
    logout: (server, token) => VelvetWasm.logout(server, token),
    me,
    parseKey: (text) => JSON.parse(VelvetWasm.parseKey(text)) as { key: string },
    newKey: () => VelvetWasm.newKey(),
    keyWords: (raw) => VelvetWasm.keyWords(raw),
    probeSession: async (cfg) => (await VelvetWasm.probeSession(J(cfg))) as ServerProbe,
    checkSessionKey: async (cfg) => (await VelvetWasm.checkSessionKey(J(cfg))) as "unlocks" | "no_data",
    knowsAccount,
    putBack: async (cfg, password, current) => JSON.parse(await velvet.putBack(J(cfg), password, current)) as { client_id: string; key_format: number },
    checkJoinSession: async (cfg, last) => JSON.parse(await velvet.checkJoinSession(J(cfg), last)) as JoinCheck,
    joinSession,
    rejoin,
    hasLocalData: () => Promise.resolve(velvet.hasLocalData()),
    clear: () => velvet.clear(),
  });

  const edits = createWaitingEdits({
    settings,
    exec: async (command) => JSON.parse(await velvet.exec(J(command))) as unknown,
    addTaskAs: async (id, task) => JSON.parse(await velvet.addTaskAs(id, J(task))) as unknown,
    busy: () => joining || inflight !== null,
    newId: () => crypto.randomUUID(),
  });

  async function syncOnce() {
    const epoch = keyEpoch;
    if (joining) return; // the join syncs by itself
    const started = () => {
      if (epoch === keyEpoch) setSyncState({ status: "syncing", lastSyncedMs: syncState.lastSyncedMs });
    };
    const attempt = await syncAttempt({
      settings,
      syncSession: async (cfg) => putBackOf(await velvet.syncSession(J(cfg))),
      joinSession,
      whySyncFailed: async (x, e) => JSON.parse(await velvet.whySyncFailed(x.server, x.token, x.account.clientId, e.kind, e.code)) as SyncFailure,
      rejoin,
      me,
      tooOld,
      isMoved,
      started,
    });
    if (epoch !== keyEpoch) {
      held = both(held, attempt);
      return;
    }
    if (attempt.error) console.error("velvet worker: sync failed", attempt.error);
    setSyncState(
      {
        status: attempt.status,
        lastSyncedMs: attempt.synced ? Date.now() : syncState.lastSyncedMs,
        ...(attempt.restored !== undefined && { restored: attempt.restored }),
        ...(attempt.message !== undefined && { message: attempt.message }),
      },
      attempt,
    );
  }

  /** Runs a sync; a request that arrives while one runs makes it run once more. */
  function requestSync(): Promise<SyncState> {
    startup?.done();
    if (inflight) {
      rerun = true;
      return inflight;
    }
    inflight = (async () => {
      try {
        do {
          rerun = false;
          await syncOnce();
        } while (rerun);
      } finally {
        inflight = null;
      }
      return syncState;
    })();
    return inflight;
  }

  function syncNow() {
    requestSync().catch((e: unknown) => console.error("velvet worker: sync error", e));
  }

  /** What the 60 s timer does: the day check, and a sync when some page is visible. */
  function checkDayAndSyncIfVisible() {
    void checkDay();
    if ([...ports.values()].some((p) => p.visible)) backgroundSync();
  }

  /** A sync nobody asked for (timer, edit, focus): none while the server moved or the account is disabled. */
  function backgroundSync() {
    startup?.request();
  }

  function syncUnlessStopped() {
    if (syncState.status === "moved" || syncState.status === "disabled") return;
    syncNow();
  }

  // ---- the live channel (see liveStream.ts) ----

  // The server's `info`, once per server for this worker's life (a failed fetch isn't kept).
  const pushInfo = new Map<string, Promise<boolean>>();
  function pushOn(server: string): Promise<boolean> {
    let p = pushInfo.get(server);
    if (p === undefined) {
      p = VelvetWasm.accountInfo(server).then((json) => (JSON.parse(json) as ServerInfo).push);
      pushInfo.set(server, p);
      p.catch(() => {
        if (pushInfo.get(server) === p) pushInfo.delete(server);
      });
    }
    return p;
  }

  // The session the stream runs for (or ran for, until a later `start`), and the newest reconcile.
  let live: { server: string; token: string } | null = null;
  let liveRun = 0;
  const liveStream = createLiveStream({
    fetch: (input, init) => fetch(input, init),
    onSync: () => backgroundSync(),
    // The session is dead: the sync that follows finds out and signs this device out. `live` stays, so nothing restarts the stream until the session changes.
    onUnauthorized: () => backgroundSync(),
  });

  // Without a subscription too: it goes on as soon as another device syncs again.
  const LIVE_IN = new Set<SyncState["status"]>(["idle", "error", "subscription_required", "subscription_lapsed"]);

  /** Opens the stream when a page is visible, the device is synced and the server has the channel; closes it otherwise. */
  function reconcileLive() {
    reconcileLiveAsync().catch((e: unknown) => console.error("velvet worker: live channel", e));
  }

  async function reconcileLiveAsync() {
    // A sync in progress changes nothing about whether the stream should run.
    if (syncState.status === "syncing") return;
    const run = ++liveRun;
    let want: { server: string; token: string } | null = null;
    if (LIVE_IN.has(syncState.status) && [...ports.values()].some((p) => p.visible)) {
      const x = await signedSession(settings);
      if (x !== null && (await pushOn(x.server).catch(() => false)) && run === liveRun) want = { server: x.server, token: x.token };
    }
    if (run !== liveRun) return;
    if (want === null) {
      if (live !== null) liveStream.stop();
      live = null;
    } else if (live?.server !== want.server || live.token !== want.token) {
      live = want;
      liveStream.start(want.server, want.token);
    }
  }

  /**
   * Runs `f` with the scheduler off the engine (a sign-in, a join, a key replacement); an in-flight sync is voided. With
   * `voids` false (an op that only reads the session), the in-flight sync finishes and keeps its result: `f` runs after
   * it, with the key it may have settled.
   */
  async function exclusive<T>(f: () => Promise<T>, voids = true): Promise<T> {
    if (joining) throw coreError("invalid_input", BUSY_TEXT, "busy");
    joining = true;
    if (voids) keyEpoch++;
    try {
      if (inflight) await inflight.catch(() => undefined);
      return await f();
    } finally {
      joining = false;
    }
  }

  /**
   * After an upload or a join the person chose: records the account, and finishes an adopted key's switch (its pending
   * key is this account's now), so the scheduler doesn't adopt and rejoin it again.
   */
  async function joined(x: Signed) {
    const p = await get("pendingKey");
    if (p !== null && p.client_id === x.account.clientId) await finishAdopted(settings, x);
    else await put("lastClientId", x.account.clientId);
  }

  /** This device's session, or the signed-out error. */
  async function signed(): Promise<Signed> {
    const x = await signedSession(settings);
    if (x === null) throw coreError("signed_out", SIGNED_OUT);
    return x;
  }

  /** Runs an account request with this device's session; a `signed_out` answer deletes the session. */
  async function withSession<T>(f: (x: Signed) => Promise<T>): Promise<T> {
    const x = await signed();
    try {
      return await f(x);
    } catch (e) {
      // Only the session that failed: a sign-in may have stored a newer one meanwhile.
      if (toErrorBody(e).kind === "signed_out" && (await get("session")) === x.token) {
        await del("session");
        keyEpoch++;
        setSyncState({ status: "signed_out", lastSyncedMs: syncState.lastSyncedMs });
      }
      throw e;
    }
  }

  /** Runs `f` as the billing page's own session, else as this device's; null when there is neither. */
  async function withBilling<T>(own: BillingSession | null, f: (server: string, token: string) => Promise<T>): Promise<T | null> {
    if (own !== null) return f(own.server, own.token);
    return (await get("session")) === null ? null : withSession((x) => f(x.server, x.token));
  }

  async function billingPlan(own: BillingSession | null): Promise<Plan> {
    const [server, session] = await Promise.all([get("server"), get("session")]);
    const from = own?.server ?? (server !== null && session !== null ? server : ownSyncUrl(self.location.origin));
    return JSON.parse(await VelvetWasm.billingPlan(from)) as Plan;
  }

  // The device being linked from here: the latest setup code's, for all tabs.
  let linker: DeviceLinker | null = null;
  const linkerOf = (code: string): DeviceLinker => {
    if (linker === null || linker.code !== code) throw coreError("account", "This setup code has expired. Make a new one.");
    return linker;
  };

  /** A sign-in op; a sign-in that ends stored makes this device synced. */
  async function signInOp(f: () => Promise<SignInStep>): Promise<SignInStep> {
    const step = await exclusive(f);
    if (step.step === "done") {
      setSyncState({ status: "idle", lastSyncedMs: Date.now() });
      syncNow();
    } else if (step.step === "unconfirmed") syncNow();
    return step;
  }

  /**
   * The new key, after `rotateKey`'s commit (or a pending key's settle) went through: adopts it and rejoins. `retry`: the
   * rejoin failed, so the caller asks for a sync once its exclusive section ends (inside it the scheduler is off).
   */
  async function adopt(x: Signed, p: PendingKey): Promise<Replayed & { retry: boolean }> {
    const adopted = await adoptPending(settings, x, p);
    try {
      const replayed = await rejoin(configOf(adopted));
      await finishAdopted(settings, adopted);
      setSyncState({ status: "idle", lastSyncedMs: Date.now() });
      return { ...replayed, retry: false };
    } catch (e) {
      // The key is this device's now; the pending key stays, so the next sync rejoins again.
      console.error("velvet worker: the key was replaced, but this device couldn't switch to it yet", toErrorBody(e).kind);
      return { applied: 0, leftOut: 0, retry: true };
    }
  }

  async function rotateKey(password: string): Promise<RotateOutcome> {
    let retry = false;
    const out = await exclusive<RotateOutcome>(() =>
      withSession(async (x) => {
        await VelvetWasm.checkPassword(x.server, x.token, password);
        // A replacement this device didn't learn the outcome of: settle it first (abort it if it is still open).
        const earlier = await get("pendingKey");
        if (earlier !== null) {
          let now = await me(x.server, x.token);
          let outcome = pendingOutcome(earlier.client_id, earlier.old_client_id, false, now.client_id);
          if (outcome === "keep") {
            await VelvetWasm.rotateAbort(x.server, x.token, password);
            now = await me(x.server, x.token);
            outcome = pendingOutcome(earlier.client_id, earlier.old_client_id, true, now.client_id);
          }
          if (outcome === "adopt") {
            const r = await adopt(x, earlier);
            retry = r.retry;
            return { outcome: "done", words: VelvetWasm.keyWords(earlier.key), applied: r.applied, leftOut: r.leftOut, earlier: true };
          }
          await del("pendingKey");
        }
        const account = await me(x.server, x.token);
        if (account.client_id !== x.account.clientId) {
          throw coreError("invalid_input", "This account now uses a different encryption key. A signed-in device shows it.");
        }
        const cfg = configOf(x);
        // Any failure here leaves the old key in use.
        const prepared = JSON.parse(await velvet.rotatePrepare(J(cfg), password)) as { pending: PendingKey; dropped_earlier: boolean };
        const p = prepared.pending;
        try {
          await put("pendingKey", p); // from before the commit until its outcome is known
        } catch (e) {
          await VelvetWasm.rotateAbort(x.server, x.token, password).catch(() => undefined);
          throw e;
        }
        type Commit = { outcome: "done"; key_format: number } | { outcome: "dropped"; error: unknown } | { outcome: "unknown"; error: unknown };
        const commit = JSON.parse(await VelvetWasm.rotateCommit(x.server, x.token, password, J(p))) as Commit;
        if (commit.outcome === "dropped") {
          await del("pendingKey");
          throw new Error(J(commit.error));
        }
        if (commit.outcome === "unknown") {
          setSyncState({ status: "rotation_unfinished", lastSyncedMs: syncState.lastSyncedMs });
          return { outcome: "unknown" };
        }
        const r = await adopt(x, p);
        retry = r.retry;
        return { outcome: "done", words: VelvetWasm.keyWords(p.key), applied: r.applied, leftOut: r.leftOut, earlier: false };
      }),
    );
    if (retry) syncNow();
    return out;
  }

  function scheduleEditSync() {
    clearTimeout(editTimer);
    editTimer = setTimeout(backgroundSync, EDIT_SYNC_DELAY_MS);
  }

  // ---- redraws as time passes: a new day, or a task's time ----

  let lastToday = todayIn(currentTz(), now());

  // Follows a time-zone change (travel) while idle: the engine's republish broadcasts a change,
  // and the redraw timer moves to the new zone.
  async function syncZone() {
    if (zone && (await zone.sync())) armRedraw();
  }

  async function checkDay() {
    await syncZone();
    const t = todayIn(currentTz(), now());
    if (t !== lastToday || (nextChange !== undefined && now() >= nextChange)) {
      lastToday = t;
      armRedraw();
      broadcast({ type: "change", revision: velvet.revision() });
    }
  }

  let redrawTimer: ReturnType<typeof setTimeout> | undefined;
  // When a task's time next passes (ms); undefined when none is left.
  let nextChange: number | undefined;
  function armRedraw() {
    clearTimeout(redrawTimer);
    const t = now();
    nextChange = velvet.nextChange(t);
    const midnight = msUntilMidnight(currentTz(), t) + 250;
    redrawTimer = setTimeout(
      // A timer can fire a little early: then nothing has changed yet, and it is set again.
      () => void checkDay().then(armRedraw),
      nextChange === undefined ? midnight : Math.min(midnight, nextChange - t + 20),
    );
  }

  // ---- after another version of the app had an engine of its own (see app/updated.ts) ----

  let rereading: Promise<void> | null = null;

  /**
   * Runs the edits that engine left waiting, and reads the stored tasks again. The core reads them again for a new time
   * zone only, so it gets another and at once this one: nothing it is asked runs in between.
   */
  async function reread(): Promise<void> {
    await edits.takeOver();
    const tz = zone?.current() ?? currentTz();
    await Promise.all([velvet.setTz(tz === "UTC" ? "Asia/Tokyo" : "UTC"), velvet.setTz(tz)]);
  }

  // ---- requests ----

  async function handle(req: Request): Promise<unknown> {
    // The machine's zone can change while the worker lives: tell the engine before answering.
    await syncZone();
    while (rereading !== null) await rereading.catch(() => undefined); // no view of the other time zone
    const today = () => todayIn(currentTz(), now());
    switch (req.op) {
      case "exec": {
        const before = velvet.revision();
        const out: unknown = await edits.run(req.command, req.taskId);
        if (velvet.revision() !== before) scheduleEditSync();
        return out;
      }
      case "lists":
        return JSON.parse(velvet.lists(today(), now()));
      case "listView":
        return JSON.parse(velvet.listView(JSON.stringify(req.key), today(), now()));
      case "allTasks":
        startup?.viewed();
        return JSON.parse(velvet.allTasks(JSON.stringify(req.keys), today(), now()));
      case "starred":
        startup?.viewed();
        return JSON.parse(velvet.starredView(today(), now()));
      case "search":
        return JSON.parse(velvet.search(JSON.stringify(req.query), today(), now()));
      case "tags":
        return JSON.parse(velvet.tags());
      case "ownPriorities":
        return JSON.parse(velvet.ownPriorities());
      case "agenda":
        startup?.viewed();
        return JSON.parse(velvet.agenda(today(), now()));
      case "task":
        return JSON.parse(velvet.task(req.taskId, today(), now()));
      case "reminders":
        return JSON.parse(velvet.reminders(req.fromMs, req.toMs, req.allDayMinutes ?? undefined));
      case "planReminders":
        return JSON.parse(VelvetWasm.planReminders(JSON.stringify(req.list), req.nowMs, JSON.stringify(req.shown)));
      case "pruneShown":
        return JSON.parse(VelvetWasm.pruneShown(JSON.stringify(req.shown), req.nowMs));
      case "sync":
        return requestSync();
      case "deviceMode":
        return deviceModeOf(settings);
      case "setLocalOnly": {
        // A signed-out device with an account forgets it (see chooseLocalOnly); a signed-in one is refused.
        await exclusive(() => chooseLocalOnly(settings));
        setSyncState({ status: "local", lastSyncedMs: null });
        return null;
      }
      case "serverInfo":
        return JSON.parse(await VelvetWasm.accountInfo(VelvetWasm.normalizeServer(req.server))) as ServerInfo;
      case "checkRepeat":
        VelvetWasm.checkRepeat(JSON.stringify(req.rule), JSON.stringify(req.when), req.deadline ?? undefined);
        return null;
      case "checkTag":
        return VelvetWasm.checkTag(req.name);
      case "showKey": {
        const password = req.password;
        // Exclusive: a key replacement (in any tab) can't hand out the key it is replacing.
        return exclusive(
          () =>
            withSession(async (x) => {
              await VelvetWasm.checkPassword(x.server, x.token, password);
              return { words: VelvetWasm.keyWords(x.key), raw: x.key };
            }),
          false,
        );
      }
      case "setUpTaskwarrior": {
        const password = req.password;
        // As showKey: exclusive, so a key replacement can't hand out the key it is replacing.
        return exclusive(
          () =>
            withSession(async (x): Promise<TaskwarriorSetup> => {
              await VelvetWasm.checkPassword(x.server, x.token, password);
              const t = JSON.parse(await VelvetWasm.createToken(x.server, x.token, TASKWARRIOR_TOKEN, J([]), J("never" satisfies TokenExpiry))) as { token: string; id: number };
              const settings = JSON.parse(VelvetWasm.taskwarriorSettings(x.server, t.token, x.account.clientId, x.key)) as TaskwarriorSetup["settings"];
              return { settings, tokenId: t.id };
            }),
          false,
        );
      }
      case "testNow":
        if (import.meta.env.VITE_E2E !== "1") throw new Error("testNow is only available in e2e builds");
        if (req.ms !== null && !Number.isFinite(req.ms)) throw new Error("testNow needs a finite ms or null");
        nowOffset = req.ms === null ? 0 : req.ms - Date.now();
        await checkDay();
        return null;
      case "testTick":
        if (import.meta.env.VITE_E2E !== "1") throw new Error("testTick is only available in e2e builds");
        checkDayAndSyncIfVisible();
        // The timer does not wait for its sync; the test does, so a request it made is over before the test looks.
        if (inflight) await inflight.catch(() => undefined);
        return null;
      case "testTz":
        if (import.meta.env.VITE_E2E !== "1") throw new Error("testTz is only available in e2e builds");
        // Stands in for the machine's zone changing (travel); the day check then follows it the way it does in real use.
        setTzOverride(req.tz);
        await checkDay();
        return null;
      case "account": {
        const [account, server, session, last, pending] = await Promise.all([get("account"), get("server"), get("session"), get("lastClientId"), get("pendingKey")]);
        if (account === null || server === null) return null;
        const state: AccountState = {
          server,
          email: account.email,
          clientId: account.clientId,
          keyFormat: account.keyFormat,
          signedIn: session !== null,
          syncedBefore: last !== null,
          pendingKey: pending !== null,
        };
        return state;
      }
      case "signup":
        return signInOp(() => signIn.signup(req.server, req.email, req.password, req.invite, req.free));
      case "login":
        return signInOp(() => signIn.login(req.server, req.email, req.password, req));
      case "secondStepOptions":
        return JSON.parse(await VelvetWasm.secondStepOptions(req.server === null ? ownSyncUrl(self.location.origin) : VelvetWasm.normalizeServer(req.server), req.email.trim(), req.password)) as unknown;
      case "redeemCode":
        return signInOp(() => signIn.redeemCode(req.code));
      case "signInWait":
        return signIn.wait();
      case "signInLinked":
        return signInOp(() => signIn.linked());
      case "signInKey":
        return signInOp(() => signIn.key(req.key));
      case "signInContinue":
        return signInOp(() => signIn.continue(req.choice));
      case "signInCancel":
        await signIn.cancel();
        return null;
      case "signOut": {
        const removeData = req.removeData;
        await exclusive(async () => {
          await signIn.cancel();
          const [server, token] = await Promise.all([get("server"), get("session")]);
          if (server !== null && token !== null) {
            // Best effort: the session goes from this device whatever the server says.
            await VelvetWasm.logout(server, token).catch((e: unknown) => console.error("velvet worker: couldn't revoke the session", toErrorBody(e).kind));
          }
          await del("session");
          if (removeData) {
            await velvet.clear();
            await clearAll(); // back to the welcome screen
          }
        });
        setSyncState({ status: removeData ? "local" : "signed_out", lastSyncedMs: removeData ? null : syncState.lastSyncedMs });
        syncNow();
        return null;
      }
      case "strength": {
        const local = req.email.split("@")[0] ?? "";
        const { strength } = await loadStrength();
        return JSON.parse(strength(req.password, J([req.email, local].filter((s) => s !== "")))) as unknown;
      }
      case "me":
        return withSession((x) => me(x.server, x.token));
      case "billingPlan":
        return billingPlan(req.session);
      case "billingLogin": {
        const server = ownSyncUrl(self.location.origin);
        const { token } = JSON.parse(await VelvetWasm.login(server, req.email.trim(), req.password, "Billing page", req.code, req.passkey && J(req.passkey))) as { token: string };
        const own: BillingSession = { server, token };
        return own;
      }
      case "billingLogout":
        await VelvetWasm.logout(req.session.server, req.session.token);
        return null;
      case "billingMe":
        return withBilling(req.session, me);
      case "billingOpen": {
        const { session, shown } = req;
        return withBilling(session, async (server, token) => {
          // Another tab may have signed this device in to another account, or used the trial.
          const [now, plan] = await Promise.all([me(server, token), "order" in req ? billingPlan(session) : null]);
          const same = now.client_id === shown.clientId && (!("order" in req) || (now.billing?.trial_used === shown.trialUsed && J(plan) === J(shown.plan)));
          if (!same) throw coreError("invalid_input", "This page was out of date. Check it and try again.", TERMS_CHANGED);
          return "order" in req ? VelvetWasm.billingCheckout(server, token, J(req.order)) : VelvetWasm.billingPortal(server, token, req.manage ?? undefined);
        });
      }
      case "billingCancelRequest":
        await VelvetWasm.billingCancelRequest(ownSyncUrl(self.location.origin), req.email.trim());
        return null;
      case "billingCancel":
        return VelvetWasm.billingCancel(ownSyncUrl(self.location.origin), req.token);
      case "billingWithdraw":
        await VelvetWasm.billingWithdraw(ownSyncUrl(self.location.origin), req.name.trim(), req.email.trim());
        return null;
      case "billingWait":
        await VelvetWasm.billingWait(ownSyncUrl(self.location.origin), req.email.trim(), req.country);
        return null;
      case "billingWaitConfirm":
        return VelvetWasm.billingWaitConfirm(ownSyncUrl(self.location.origin), req.token);
      case "billingWaitRemove":
        await VelvetWasm.billingWaitRemove(ownSyncUrl(self.location.origin), req.token);
        return null;
      case "sessions":
        return withSession(async (x) => JSON.parse(await VelvetWasm.sessions(x.server, x.token)) as unknown);
      case "revokeSession": {
        const id = req.sessionId;
        await withSession((x) => VelvetWasm.revokeSession(x.server, x.token, id));
        return null;
      }
      case "createToken": {
        const { name, scopes, expiry } = req;
        return withSession(async (x) => {
          const t = JSON.parse(await VelvetWasm.createToken(x.server, x.token, name, J(scopes), J(expiry))) as { token: string; id: number };
          // What an agent needs besides the key (as `velvet token create` prints).
          return { token: t.token, id: t.id, server: x.server, clientId: x.account.clientId, keyFormat: x.account.keyFormat };
        });
      }
      case "changePassword": {
        const { current, next, revoke } = req;
        await withSession((x) => VelvetWasm.changePassword(x.server, x.token, current, next, J(revoke)));
        return null;
      }
      case "verifyResend":
        await withSession((x) => VelvetWasm.verifyResend(x.server, x.token));
        return null;
      case "secondStep":
        return withSession(async (x) => JSON.parse(await VelvetWasm.secondStep(x.server, x.token)) as unknown);
      case "secondStepApp": {
        const password = req.password;
        return withSession(async (x) => JSON.parse(await VelvetWasm.secondStepApp(x.server, x.token, password)) as unknown);
      }
      case "secondStepConfirm": {
        const code = req.code;
        return withSession(async (x) => JSON.parse(await VelvetWasm.secondStepConfirm(x.server, x.token, code)) as unknown);
      }
      case "secondStepPasskey": {
        const password = req.password;
        return withSession(async (x) => JSON.parse(await VelvetWasm.secondStepPasskey(x.server, x.token, password)) as unknown);
      }
      case "secondStepPasskeyConfirm": {
        const made = J(req.made);
        return withSession(async (x) => JSON.parse(await VelvetWasm.secondStepPasskeyConfirm(x.server, x.token, made)) as unknown);
      }
      case "secondStepPasskeyRemove": {
        const { password, passkey } = req;
        await withSession((x) => VelvetWasm.secondStepPasskeyRemove(x.server, x.token, password, passkey));
        return null;
      }
      case "secondStepRecoveryCodes": {
        const password = req.password;
        return withSession(async (x) => JSON.parse(await VelvetWasm.secondStepRecoveryCodes(x.server, x.token, password)) as unknown);
      }
      case "secondStepOff": {
        const password = req.password;
        await withSession((x) => VelvetWasm.secondStepOff(x.server, x.token, password));
        return null;
      }
      // The emailed links open on this site: its own server.
      case "verifyEmail":
        await VelvetWasm.verifyEmail(ownSyncUrl(self.location.origin), req.token);
        if (syncState.status === "email_unconfirmed") syncNow();
        return null;
      case "resetRequest":
        await VelvetWasm.resetRequest(req.server === null ? ownSyncUrl(self.location.origin) : VelvetWasm.normalizeServer(req.server), req.email);
        return null;
      case "resetConfirm":
        await VelvetWasm.resetConfirm(ownSyncUrl(self.location.origin), req.token, req.password);
        return null;
      case "pairCode":
        return withSession(async (x) => {
          linker = await DeviceLinker.start(x.server, x.token);
          return { code: linker.code };
        });
      case "pairPoll":
        return withSession(async () => {
          const l = linkerOf(req.code);
          const state = JSON.parse(await l.poll()) as LinkState;
          if (state.state === "linked" && linker === l) linker = null;
          return state;
        });
      case "pairChoose":
        // Exclusive: a key replacement (in any tab) can't hand out the key it is replacing.
        return exclusive(
          () =>
            withSession(async (x) => {
              await linkerOf(req.code).choose(req.number, J({ server: x.server, token: x.token, client_id: x.account.clientId, key: x.key, key_format: x.account.keyFormat }), x.account.email);
              return null;
            }),
          false,
        );
      case "pairDeny":
        await withSession(() => {
          const l = linkerOf(req.code);
          linker = null;
          return l.deny();
        });
        return null;
      case "rotateKey":
        return rotateKey(req.password);
      case "rotateAbort": {
        const password = req.password;
        // (The server answers 204 when nothing is pending, so an abort after another device's is no error.)
        const settled = await exclusive(() =>
          withSession(async (x) => {
            await VelvetWasm.rotateAbort(x.server, x.token, password);
            // (A failed rejoin is retried by the sync below.)
            return settleAborted(settings, x, me, adopt);
          }),
        );
        const did: Notice =
          settled.outcome === "adopted" ? { keySettled: "adopted", applied: settled.applied, leftOut: settled.leftOut } : settled.dropped ? { keySettled: "dropped" } : {};
        setSyncState({ status: "idle", lastSyncedMs: syncState.lastSyncedMs }, did);
        syncNow();
        const result: AbortOutcome = settled.outcome === "adopted" ? { outcome: "adopted", applied: settled.applied, leftOut: settled.leftOut } : { outcome: "cancelled" };
        return result;
      }
      case "deleteAccount": {
        const password = req.password;
        await exclusive(() =>
          withSession(async (x) => {
            await VelvetWasm.deleteAccount(x.server, x.token, password);
            // Local data stays on the device: it is local only now. A pending key of this account goes with it.
            await forgetAccount(settings, true);
          }),
        );
        setSyncState({ status: "local", lastSyncedMs: null });
        return null;
      }
      case "resolveSession": {
        const mode = req.mode;
        const { applied, leftOut } = await exclusive(() =>
          withSession(async (x) => {
            const cfg = configOf(x);
            const replayed = mode === "Rejoin" ? await rejoin(cfg) : (await joinSession(cfg, await get("lastClientId"), mode), { applied: 0, leftOut: 0 });
            await joined(x);
            return replayed;
          }),
        );
        setSyncState({ status: "idle", lastSyncedMs: Date.now() }, { applied, leftOut });
        return { applied, leftOut };
      }
      case "reread":
        // Behind a sync it would hold up every request until the network answers.
        while (joining || inflight !== null) await new Promise((r) => setTimeout(r, 500));
        rereading ??= reread().finally(() => (rereading = null));
        await rereading;
        return null;
      case "poke":
        if (req.reason === "focus") backgroundSync();
        else scheduleEditSync();
        return null;
    }
  }

  // Resolves once the engine is set up; rejects if setup fails.
  const ready: Promise<void> = (async () => {
    await init();
    const startTz = currentTz();
    velvet = await VelvetWasm.open(DB_NAME, startTz);
    await edits.replay().catch((e: unknown) => console.error("velvet worker: couldn't read the waiting edits", e));
    zone = tzTracker(
      currentTz,
      startTz,
      (z) => velvet.setTz(z),
      (e, z) => console.error(`velvet worker: cannot switch to time zone ${z}; keeping the previous one`, e),
    );
    velvet.onChange((revision: number) => {
      try {
        armRedraw();
        broadcast({ type: "change", revision });
      } catch (e) {
        console.error("velvet worker: change callback", e);
      }
    });
    armRedraw();
    setInterval(checkDayAndSyncIfVisible, VISIBLE_SYNC_INTERVAL_MS);
    setInterval(() => {
      const cutoff = Date.now() - PORT_TIMEOUT_MS;
      let dropped = false;
      for (const [port, st] of ports)
        if (st.lastSeen < cutoff) {
          ports.delete(port);
          dropped = true;
        }
      if (dropped) reconcileLive();
    }, SWEEP_INTERVAL_MS);
    startup = createStartupSync(syncUnlessStopped);
  })();
  ready.catch((e: unknown) => console.error("velvet worker: failed to start", e));


  /** Registers a page connection; returns the function that handles that page's messages. */
  function attach(port: PortLike): (msg: ToWorker) => void {
    ports.set(port, { visible: true, lastSeen: Date.now() });
    post(port, { type: "sync", state: syncState });
    return (msg) => {
      const wasVisible = [...ports.values()].some((p) => p.visible);
      // A page we dropped as silent is alive after all: take it back. Its visibility is unknown until its next
      // heartbeat (which carries it), so assume hidden: a wrong "hidden" costs one interval, a wrong "visible" syncs for a hidden tab.
      let st = ports.get(port);
      if (!st && !("type" in msg && msg.type === "close")) {
        st = { visible: "type" in msg && (msg.type === "visibility" || msg.type === "heartbeat") ? msg.visible : false, lastSeen: Date.now() };
        ports.set(port, st);
      }
      if (st) st.lastSeen = Date.now();
      if ("type" in msg) {
        if (msg.type === "close") ports.delete(port);
        else if ((msg.type === "visibility" || msg.type === "heartbeat") && st) st.visible = msg.visible;
        if (wasVisible !== [...ports.values()].some((p) => p.visible)) reconcileLive();
        return;
      }
      ready
        .then(() => handle(msg))
        .then(
          (result) => post(port, { id: msg.id, ok: true, result }),
          (e: unknown) => post(port, { id: msg.id, ok: false, error: toErrorBody(e) }),
        );
    };
  }

  return { attach, ready };
}
