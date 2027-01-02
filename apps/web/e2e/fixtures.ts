import { test as base, expect, type Page } from "@playwright/test";
import { execFile, spawn } from "node:child_process";
import { createHmac, randomUUID } from "node:crypto";
import { existsSync, mkdtempSync, rmSync } from "node:fs";
import { createServer } from "node:net";
import { DatabaseSync } from "node:sqlite";
import { tmpdir } from "node:os";
import path from "node:path";
import { promisify } from "node:util";
import type { SignInStep } from "../src/engine/rpc";
import type { LinkState } from "../src/core/generated/LinkState";
import { appUrlOf, syncPortOf } from "./ports";

const execFileAsync = promisify(execFile);
const repoRoot = path.resolve(import.meta.dirname, "../../..");

/** This worker's number, from 0; a worker started after a failure gets the number of the one it replaces. */
const worker = Number(process.env.TEST_PARALLEL_INDEX ?? "0");
export const syncPort = syncPortOf(worker);
export const syncTarget = process.env.VELVET_SYNC_TARGET ?? `http://127.0.0.1:${syncPort}`;

/** True when `GET <url>/` answers "Velvet server v…": the server under test is a velvet-server, not a stock one. */
async function isVelvetServer(url: string): Promise<boolean> {
  try {
    const res = await fetch(`${url}/`, { signal: AbortSignal.timeout(1500) });
    return res.ok && (await res.text()).startsWith("Velvet server v");
  } catch {
    return false;
  }
}

function velvetServerBin(): string {
  if (process.env.VELVET_SERVER_BIN) return path.resolve(repoRoot, process.env.VELVET_SERVER_BIN);
  const base = path.join(repoRoot, "target", "debug", "velvet-server");
  return existsSync(base + ".exe") ? base + ".exe" : base;
}

function cliBin(): string {
  if (process.env.VELVET_CLI_BIN) return path.resolve(repoRoot, process.env.VELVET_CLI_BIN);
  const base = path.join(repoRoot, "target", "debug", "velvet");
  return existsSync(base + ".exe") ? base + ".exe" : base;
}

/**
 * A velvet-server on `127.0.0.1:<port>` with a temp data dir (`dataDir`, for `velvet-server admin`); `stop` kills it and
 * removes the dir. Anyone can sign up, and the rate limits are out of the way (every test makes an account). `env`
 * adds to or overrides its settings (such as `SIGNUP` or the SMTP ones). `accountsOf`: another server's data dir, whose
 * account database this one starts with (no sync data): a server the accounts moved to, before any upload, with the same
 * client ids, sessions and passwords (as velvet-core's `spawn_velvet_server_with_accounts_of`). Make the accounts first.
 */
export async function spawnVelvetServer(
  port: string,
  env: Record<string, string> = {},
  accountsOf?: string,
): Promise<VelvetServer> {
  const url = `http://127.0.0.1:${port}`;
  const bin = velvetServerBin();
  if (!existsSync(bin)) throw new Error(`velvet-server not found at ${bin}: build it: cargo build -p velvet-server`);
  const dir = mkdtempSync(path.join(tmpdir(), "velvet-server-"));
  if (accountsOf !== undefined) copyAccounts(accountsOf, dir);
  const childEnv = {
    ...Object.fromEntries(Object.entries(process.env).filter(([k]) => k !== "SMTP_URL" && k !== "SMTP_FROM")),
    LISTEN: `127.0.0.1:${port}`,
    DATA_DIR: dir,
    WEB_URL: "http://web.test",
    SIGNUP: "open",
    RATE_SIGNUP_PER_HOUR: "100000",
    RATE_LOGIN_PER_MIN: "100000",
    RATE_LOGIN_IP_PER_MIN: "100000",
    RATE_PAIR_PER_MIN: "100000",
    LOG_LEVEL: "info",
    ...env,
  };
  // The server's output since it came up (every run of it, after a restart), for tests that read its log lines.
  let log = "";
  let current: ReturnType<typeof launch> | null = null;

  function launch() {
    const proc = spawn(bin, [], { stdio: ["ignore", "pipe", "pipe"], env: childEnv });
    // Kept until the server is up for the start-up error, then in `log`.
    let output = "";
    let listening = true;
    const collect = (d: Buffer) => {
      if (listening) output += d.toString();
      else log += d.toString();
    };
    proc.stdout.on("data", collect);
    proc.stderr.on("data", collect);
    let dead: string | null = null;
    const exited = new Promise<void>((resolve) => {
      proc.once("error", (e) => {
        dead = `failed to spawn: ${e.message}`;
        resolve();
      });
      proc.once("exit", (code) => {
        dead = `exited with code ${code}`;
        resolve();
      });
    });
    const kill = async () => {
      proc.kill();
      let timer: ReturnType<typeof setTimeout> | undefined;
      await Promise.race([exited, new Promise((r) => (timer = setTimeout(r, 5000)))]);
      clearTimeout(timer);
    };
    const waitUp = async () => {
      // Only this child prints "velvet-server listening", so a taken port (another process answering) can't pass for it.
      let up = false;
      for (let i = 0; i < 100 && !up && dead === null; i++) {
        up = output.includes("velvet-server listening") && (await isVelvetServer(url));
        if (!up) await new Promise((r) => setTimeout(r, 200));
      }
      listening = false;
      if (up) log += output;
      return up ? null : `velvet-server did not start on ${url} (${dead ?? "timeout"}): ${output}`;
    };
    return { kill, waitUp };
  }

  const stop = async () => {
    await current?.kill();
    rmSync(dir, { recursive: true, force: true, maxRetries: 5 });
  };
  current = launch();
  const failed = await current.waitUp();
  if (failed !== null) {
    await stop();
    throw new Error(failed);
  }
  return {
    url,
    dataDir: dir,
    stop,
    log: () => log,
    async restart() {
      await current?.kill();
      current = launch();
      const failed = await current.waitUp();
      if (failed !== null) throw new Error(failed);
    },
  };
}

/** A server `spawnVelvetServer` started. */
export type VelvetServer = {
  url: string;
  dataDir: string;
  stop(): Promise<void>;
  /** Everything the server has printed since it came up. */
  log(): string;
  /** Kills the server and starts it again on the same port and data dir (open streams break). */
  restart(): Promise<void>;
};

/**
 * The account ids with an event stream opened in `log`, in order of opening, and the streams of `account` the log leaves
 * open. Playwright can't see a SharedWorker's requests, so tests count streams from the server's own log lines
 * (`event stream opened` / `closed`, with the account and session ids).
 */
export function streamAccounts(log: string): string[] {
  return [...log.matchAll(/event stream opened.*?account=(\d+)/g)].map((m) => m[1]!);
}
export function openStreams(log: string, account: string): number {
  const count = (what: string) => [...log.matchAll(new RegExp(`event stream ${what}.*?account=${account}(?!\\d)`, "g"))].length;
  return count("opened") - count("closed");
}

/**
 * Copies the account database (`velvet_server::DB_FILE`) of the server whose data dir is `from` into `to`. `VACUUM INTO`
 * makes a consistent copy while that server runs (its database is in WAL mode: a file copy could miss recent commits).
 */
function copyAccounts(from: string, to: string): void {
  const db = new DatabaseSync(path.join(from, "velvet-server.sqlite3"));
  try {
    db.prepare("VACUUM INTO ?").run(path.join(to, "velvet-server.sqlite3"));
  } finally {
    db.close();
  }
}

/** A port that was free a moment ago. */
export function freePort(): Promise<string> {
  return new Promise((resolve, reject) => {
    const srv = createServer();
    srv.once("error", reject);
    srv.listen(0, "127.0.0.1", () => {
      const addr = srv.address();
      srv.close(() => (addr && typeof addr === "object" ? resolve(String(addr.port)) : reject(new Error("no port"))));
    });
  });
}

/**
 * Runs `velvet-server admin <args>` on the databases in `dataDir` and returns what it printed. `env` as the server's
 * (`spawnVelvetServer`'s), for the settings a command reads (such as `SIGNUP` for `invite`).
 */
export async function velvetAdmin(dataDir: string, args: string[], env: Record<string, string> = {}): Promise<string> {
  const { stdout } = await execFileAsync(velvetServerBin(), ["admin", ...args], {
    encoding: "utf8",
    env: { ...process.env, DATA_DIR: dataDir, WEB_URL: "http://web.test", ...env },
  });
  return stdout;
}

/**
 * Deletes the sync data of `clientId` from the server whose data dir is `dataDir`: the account stays, its tasks are
 * gone (a server restored without them). It mirrors the server's own `SyncStorage::purge`
 * (crates/velvet-server/src/sync/storage.rs): the `versions` rows and the `clients` row (snapshot included) of the
 * client id, in one transaction, in `taskchampion-sync-server.sqlite3` (`SYNC_DB_FILE`). The server keeps running;
 * SQLite's locking orders this against its own writes.
 */
export function purgeSyncData(dataDir: string, clientId: string): void {
  const db = new DatabaseSync(path.join(dataDir, "taskchampion-sync-server.sqlite3"));
  try {
    db.exec("BEGIN IMMEDIATE");
    db.prepare("DELETE FROM versions WHERE client_id = ?").run(clientId);
    db.prepare("DELETE FROM clients WHERE client_id = ?").run(clientId);
    db.exec("COMMIT");
  } finally {
    db.close();
  }
}

/** Takes the sync data of `clientId` back by its last version, as a restore of an older backup does. See {@link purgeSyncData}. */
export function forgetLastVersion(dataDir: string, clientId: string): void {
  const db = new DatabaseSync(path.join(dataDir, "taskchampion-sync-server.sqlite3"));
  try {
    db.exec("BEGIN IMMEDIATE");
    const last = db.prepare("SELECT version_id, parent_version_id FROM versions WHERE version_id = (SELECT latest_version_id FROM clients WHERE client_id = ?)").get(clientId);
    if (last === undefined) throw new Error("the account has no version");
    db.prepare("DELETE FROM versions WHERE version_id = ?").run(last.version_id as string);
    db.prepare("UPDATE clients SET latest_version_id = ? WHERE client_id = ?").run(last.parent_version_id as string, clientId);
    db.exec("COMMIT");
  } finally {
    db.close();
  }
}

/**
 * Sends this page's `/sync/...` requests to `target` instead of the shared server (the CSP keeps the app on its own
 * origin, and the preview's proxy goes to the shared one). Playwright routes only the page's and its dedicated
 * workers' requests, so the engine runs as a dedicated worker (the app's fallback without SharedWorker). Call before
 * opening the app. A target that is down answers as a network failure; a function target is read per request.
 */
export async function routeSync(page: Page, target: string | (() => string)): Promise<void> {
  const to = typeof target === "string" ? () => target : target;
  await page.addInitScript(() => {
    delete (window as unknown as { SharedWorker?: unknown }).SharedWorker;
  });
  await page.route("**/sync/**", async (route) => {
    const u = new URL(route.request().url());
    try {
      const response = await route.fetch({ url: to() + u.pathname.replace(/^\/sync/, "") + u.search, maxRedirects: 0 });
      await route.fulfill({ response });
    } catch {
      await route.abort("connectionrefused").catch(() => {});
    }
  });
}

export type Cli = (args: string[], onStderr?: (text: string) => void) => Promise<string>;

type Fixtures = {
  /** A new browser context with one page, pointed at the app with the test hook on. */
  freshPage: Page;
  /** Runs the velvet CLI against a temp data dir (one per test). */
  cli: Cli;
};

type WorkerFixtures = {
  /** This worker's server: its URL, and its data dir (null for a `VELVET_SYNC_TARGET`, which this run didn't start). */
  sharedServer: { url: string; dataDir: string | null; server: VelvetServer | null };
  syncServer: string;
};

export const test = base.extend<Fixtures, WorkerFixtures>({
  baseURL: appUrlOf(worker),

  sharedServer: [
    // eslint-disable-next-line no-empty-pattern
    async ({}, use) => {
      if (process.env.VELVET_SYNC_TARGET) {
        if (!(await isVelvetServer(syncTarget))) {
          throw new Error(`VELVET_SYNC_TARGET (${syncTarget}) isn't a reachable velvet-server`);
        }
        await use({ url: syncTarget, dataDir: null, server: null });
        return;
      }
      const own = await spawnVelvetServer(syncPort);
      try {
        await use({ url: own.url, dataDir: own.dataDir, server: own });
      } finally {
        await own.stop();
      }
    },
    { scope: "worker", auto: true },
  ],

  syncServer: [async ({ sharedServer }, use) => use(sharedServer.url), { scope: "worker" }],

  freshPage: async ({ browser, syncServer }, use) => {
    void syncServer;
    const context = await browser.newContext();
    const page = await context.newPage();
    page.on("pageerror", (e) => console.log("[pageerror]", e.message));
    await use(page);
    await context.close();
  },

  cli: async ({ syncServer }, use) => {
    void syncServer;
    const data = mkdtempSync(path.join(tmpdir(), "velvet-cli-"));
    const run: Cli = async (args, onStderr) => {
      const child = execFileAsync(cliBin(), ["--data", data, ...args], {
        encoding: "utf8",
        // No inherited VELVET_* (a developer's real token, key or server) reaches the test CLI.
        env: Object.fromEntries(Object.entries(process.env).filter(([k]) => !k.toUpperCase().startsWith("VELVET_"))),
      });
      if (onStderr) child.child.stderr?.on("data", onStderr);
      child.child.stdin?.end();
      const { stdout } = await child;
      return stdout;
    };
    await use(run);
    rmSync(data, { recursive: true, force: true, maxRetries: 5 });
  },
});

export { expect };

/** A setup code for `page`'s account. */
export function pairCode(page: Page): Promise<string> {
  return page.evaluate(() => window.__velvet!.call<{ code: string }>({ op: "pairCode" }).then((r) => r.code));
}

/** On `page`, whose setup code `code` is: agrees to the device that shows `number`. */
export async function agree(page: Page, code: string, number: number): Promise<void> {
  await expect.poll(() => page.evaluate((code) => window.__velvet!.call<LinkState>({ op: "pairPoll", code }).then((s) => s.state), code)).toBe("asks");
  await page.evaluate((x) => window.__velvet!.call({ op: "pairChoose", ...x }), { code, number });
}

/** Sets up `b`, at its welcome screen, with `a`'s setup code. Returns the code, a secret (for a console-leak check). */
export async function link(a: Page, b: Page): Promise<string> {
  const code = await pairCode(a);
  const step = await b.evaluate((code) => window.__velvet!.call<SignInStep>({ op: "redeemCode", code }), code);
  if (step.step !== "number") throw new Error(`expected a number, got ${step.step}`);
  await agree(a, code, step.number);
  await expect.poll(() => b.evaluate(() => window.__velvet!.call<SignInStep>({ op: "signInWait" }).then((s) => s.step))).toBe("linked");
  expect((await b.evaluate(() => window.__velvet!.call<SignInStep>({ op: "signInLinked" }))).step).toBe("done");
  return code;
}

/** Sets up the CLI on `page`'s account with a setup code. Returns the code, as `link`. */
export async function cliJoin(page: Page, cli: Cli): Promise<string> {
  const code = await pairCode(page);
  let agreed: Promise<void> | null = null;
  let said = "";
  await cli(["join", code], (text) => {
    said += text;
    const number = /Choose (\d+) on/.exec(said)?.[1];
    if (number !== undefined) agreed ??= agree(page, code, Number(number));
  });
  await agreed;
  return code;
}

/**
 * Opens the app with the test hook and waits for the engine and the board.
 * Unless `paired: false`, a browser still at the welcome screen signs up a new account first (`signUp`), so the app
 * shows the board. Onboarding tests pass `paired: false`.
 */
export async function openApp(page: Page, opts: { paired?: boolean } = {}): Promise<void> {
  await page.goto("/?test=1");
  await page.waitForFunction(() => window.__velvet !== undefined, null, { timeout: 30_000 });
  if (opts.paired === false) return;
  if ((await page.evaluate(() => window.__velvet!.call<string>({ op: "deviceMode" }))) === "welcome") await signUp(page);
  // The engine can be ready before the app has rendered its lists. Until then the sidebar is still growing (its
  // "Create new list" button moves down when the rows arrive, so a click can miss it) and the board is a placeholder
  // that is replaced by the real one: wait for both.
  // On a phone the sidebar is closed.
  if ((page.viewportSize()?.width ?? 1280) >= 600) await page.getByRole("navigation", { name: "Sidebar" }).getByRole("listitem").first().waitFor();
  await page.getByTestId("list-card").first().waitFor();
}

/**
 * Writes `values` into the worker's settings store (IndexedDB `velvet-settings`, object store `kv`), creating it as the
 * worker does. `page` must be on the app's origin; the worker reads the settings at its next request.
 */
export async function writeSettings(page: Page, values: Record<string, unknown>): Promise<void> {
  await page.evaluate(
    (values) =>
      new Promise<void>((resolve, reject) => {
        const open = indexedDB.open("velvet-settings", 1);
        open.onupgradeneeded = () => open.result.createObjectStore("kv");
        open.onerror = () => reject(open.error ?? new Error("cannot open settings"));
        open.onsuccess = () => {
          const tx = open.result.transaction("kv", "readwrite");
          for (const [name, value] of Object.entries(values)) tx.objectStore("kv").put(value, name);
          tx.oncomplete = () => {
            open.result.close();
            resolve();
          };
          tx.onerror = () => reject(tx.error ?? new Error("settings write failed"));
        };
      }),
    values,
  );
}

/**
 * Makes this device's tasks look like another account's: the client id it synced with last, and the one in its sync
 * journal (IndexedDB `<replica>-sync-journal`), become ids no account has.
 */
export async function asAnotherAccounts(page: Page): Promise<void> {
  await writeSettings(page, { lastClientId: randomUUID() });
  await page.evaluate(async (id) => {
    const names = (await indexedDB.databases()).map((d) => d.name!).filter((n) => n.endsWith("-sync-journal"));
    if (names.length === 0) throw new Error("no sync journal");
    for (const name of names) {
      await new Promise<void>((resolve, reject) => {
        const open = indexedDB.open(name);
        open.onerror = () => reject(open.error ?? new Error("cannot open the journal"));
        open.onsuccess = () => {
          const tx = open.result.transaction("syncs", "readwrite");
          tx.objectStore("syncs").openCursor().onsuccess = (e) => {
            const at = (e.target as IDBRequest<IDBCursorWithValue | null>).result;
            if (at === null) return;
            const entry = JSON.parse(at.value as string) as { a?: string };
            if (entry.a !== undefined) at.update(JSON.stringify({ ...entry, a: id }));
            at.continue();
          };
          tx.oncomplete = () => {
            open.result.close();
            resolve();
          };
          tx.onerror = () => reject(tx.error ?? new Error("journal write failed"));
        };
      });
    }
  }, randomUUID());
}

/** One value of the worker's settings store (undefined when it is missing). */
export function readSetting(page: Page, name: string): Promise<unknown> {
  return page.evaluate(
    (name) =>
      new Promise<unknown>((resolve, reject) => {
        const open = indexedDB.open("velvet-settings", 1);
        open.onupgradeneeded = () => open.result.createObjectStore("kv");
        open.onerror = () => reject(open.error ?? new Error("cannot open settings"));
        open.onsuccess = () => {
          const r = open.result.transaction("kv").objectStore("kv").get(name);
          r.onsuccess = () => {
            open.result.close();
            resolve(r.result);
          };
          r.onerror = () => reject(r.error ?? new Error("settings read failed"));
        };
      }),
    name,
  );
}

/** The password of every test account. */
export const TEST_PASSWORD = "a long test password, not a real one";

/**
 * Creates an account on the app's own server through the worker (a random `t-<uuid>@example.test`) and signs this
 * browser in: `signup`, then past the words step until `done`.
 */
export async function signUp(page: Page): Promise<{ email: string; password: string }> {
  const email = `t-${randomUUID()}@example.test`;
  const password = TEST_PASSWORD;
  await page.evaluate(
    async ({ email, password }) => {
      const velvet = window.__velvet!;
      let step = await velvet.call<SignInStep>({ op: "signup", server: `${location.origin}/sync`, email, password, invite: null });
      while (step.step !== "done") {
        if (step.step !== "words") throw new Error(`signup stopped at the ${step.step} step`);
        step = await velvet.call<SignInStep>({ op: "signInContinue", choice: "words_saved" });
      }
    },
    { email, password },
  );
  return { email, password };
}

/** The code an authenticator app with `secret` shows, `ahead` steps of 30 seconds from now. */
export function appCode(secret: string, ahead = 0): string {
  const bits = [...secret].map((c) => "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567".indexOf(c).toString(2).padStart(5, "0")).join("");
  const key = Buffer.from((bits.match(/.{8}/g) ?? []).map((b) => parseInt(b, 2)));
  const step = Buffer.alloc(8);
  step.writeBigUInt64BE(BigInt(Math.floor(Date.now() / 30_000) + ahead));
  const mac = createHmac("sha1", key).update(step).digest();
  const at = mac[19]! & 0xf;
  return String((mac.readUInt32BE(at) & 0x7fffffff) % 1_000_000).padStart(6, "0");
}

/** A second browser on `a`'s account (a new context, paired with a setup code), as another device would be. */
export async function pairedDevice(a: Page): Promise<Page> {
  const b = await (await a.context().browser()!.newContext()).newPage();
  await openApp(b, { paired: false });
  await link(a, b);
  return b;
}

/** Waits until no row is sliding into place (a test's own setup makes rows slide too). */
export async function settle(page: Page): Promise<void> {
  await page.waitForFunction(() => [...document.querySelectorAll("[data-flip-id]")].every((el) => el.getAnimations().length === 0));
}

/** Shows Microsoft To Do in the import dialog, which doesn't offer it yet. Call before the dialog opens. */
export const offerMicrosoft = (page: Page) => page.evaluate(() => localStorage.setItem("velvet.importMicrosoft", "1"));

/** `holdCommands` for the commands that move a task or a list. */
export const holdMoves = (page: Page) => holdCommands(page, ["MoveTask", "MoveList"]);

/**
 * Call before `openApp`. `hold` keeps the commands with these names sent from then on from reaching the core, as a core busy with
 * a sync would; `release` sends them on, in order.
 */
export async function holdCommands(page: Page, names: string[]): Promise<{ hold(): Promise<void>; release(): Promise<void> }> {
  await page.addInitScript((names) => {
    const held: (() => void)[] = [];
    let holding = false;
    for (const proto of [MessagePort.prototype, Worker.prototype] as { postMessage(m: unknown): void }[]) {
      const post = proto.postMessage;
      proto.postMessage = function (this: EventTarget, m: unknown) {
        const command = (m as { op?: string; command?: object } | undefined)?.command;
        if (holding && command && names.some((n) => n in command)) held.push(() => post.call(this, m));
        else post.call(this, m);
      };
    }
    Object.assign(window, {
      __move: {
        hold: () => void (holding = true),
        release: () => {
          holding = false;
          held.splice(0).forEach((send) => send());
        },
      },
    });
  }, names);
  type W = { __move: { hold(): void; release(): void } };
  return {
    hold: () => page.evaluate(() => (window as unknown as W).__move.hold()),
    release: () => page.evaluate(() => (window as unknown as W).__move.release()),
  };
}
