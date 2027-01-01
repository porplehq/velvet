import type { Command } from "../core/generated/Command";
import type { ErrorBody } from "../core/generated/ErrorBody";
import type { Reminder } from "../core/generated/Reminder";
import type { ListKey } from "../core/generated/ListKey";
import type { RepeatRule } from "../core/generated/RepeatRule";
import type { When } from "../core/generated/When";
import type { ErrorKind } from "../core/generated/ErrorKind";
import type { JoinCheck } from "../core/generated/JoinCheck";
import type { JoinMode } from "../core/generated/JoinMode";
import type { ServerProbe } from "../core/generated/ServerProbe";
import type { Me } from "../core/generated/Me";
import type { NewPasskey } from "../core/generated/NewPasskey";
import type { FreeLink } from "../core/generated/FreeLink";
import type { Order } from "../core/generated/Order";
import type { PasskeyAnswer } from "../core/generated/PasskeyAnswer";
import type { Plan } from "../core/generated/Plan";
import type { ServerInfo } from "../core/generated/ServerInfo";
import type { SessionInfo } from "../core/generated/SessionInfo";
import type { Strength } from "../core/generated/Strength";
import type { SearchQuery } from "../core/generated/SearchQuery";
import type { SyncProblem } from "../core/generated/SyncProblem";

/** The second step of a sign-in: a code (an app's or a recovery code) or a passkey. */
export type Second = { code?: string; passkey?: PasskeyAnswer };

/** `welcome`: nothing chosen yet. `local`: this device only, no sync. `synced`: has an account. */
export type DeviceMode = "welcome" | "local" | "synced";

export type SyncState = {
  /**
   * `history_mismatch`: the server's tasks don't follow this device's (offer KeepRemote or Merge).
   * `signed_out`: the account is kept but has no session (sign in again). `email_unconfirmed`: the account's address
   * isn't confirmed yet. `rotation_in_progress`: the account's key is being replaced (sync waits). `rotation_unfinished`:
   * this device's key replacement didn't settle (cancel it). `disabled`: the server's operator disabled the account.
   * `subscription_required`, `subscription_lapsed`: the account never had a subscription, or it ended (see `message`).
   * `error`: the sync failed for another reason (storage, an answer Velvet can't read); the next one tries again.
   * `moved`: the server redirects elsewhere (reload to follow it). `update_required`: the data is from a newer Velvet (writes and
   * syncs stop until this one is updated; reading keeps working), or the server dropped this version (only syncs stop).
   * `moved` and `disabled` stop background syncs; `update_required` doesn't, as the server may support this version again.
   */
  status: "idle" | "syncing" | "local" | "moved" | SyncProblem;
  lastSyncedMs: number | null;
  /** With `signed_out`: the server was restored to before this device's key. */
  restored?: true;
  /** What to show instead of the app's own words, from the server: always with the two `subscription_` statuses. */
  message?: string;
};

/**
 * The account this device signs in to; never the token or the key. `syncedBefore`: this device's tasks have synced
 * with an account before (so "Add this device's changes" can apply to a mismatch). `pendingKey`: this device holds an
 * unfinished key replacement's new key (removing this device's data would lose it).
 */
export type AccountState = {
  server: string;
  email: string;
  clientId: string;
  keyFormat: 2;
  signedIn: boolean;
  syncedBefore: boolean;
  pendingKey: boolean;
} | null;

/** How often each side of a device being linked asks. */
export const LINK_POLL_MS = 2000;

/** Where a sign-in stands: every sign-in op resolves with the next step. */
export type SignInStep =
  /** Set up with a code: `number` is chosen on the other device; `signInWait` says when it was. */
  | { step: "number"; number: number }
  /** The other device agreed: `signInLinked` goes on. */
  | { step: "linked" }
  /**
   * This device's tasks last synced with another account (`other`: its email, null when unknown); `email` is the
   * account being signed in to. `signInContinue` takes `add_local` or `remove_local`; back or cancel drops the sign-in.
   */
  | { step: "other_account"; other: string | null; email: string }
  /** The account has tasks: enter its 24 words or its key. `rotated`: its key was replaced on another device. */
  | { step: "key"; rotated: boolean }
  /** A new key: show its words; `signInContinue {choice: "words_saved"}` goes on. */
  | { step: "words"; words: string }
  /** Both sides have tasks: choose a `JoinMode` ("Rejoin" only when `rejoin`). */
  | { step: "question"; recommendRejoin: boolean; rejoin: boolean }
  /** Signed up; the address needs confirming before anything syncs. Everything is stored. */
  | { step: "unconfirmed" }
  /** Signed in; `applied`: this device's changes added onto a replaced key's history. */
  | { step: "done"; applied: number; leftOut: number; putBack?: number };

/**
 * An agent token's expiry: never, 30 or 90 days, a time (ms), or a date (`YYYY-MM-DD`) that is the last day it works
 * in `tz` (IANA; the core resolves it, as the CLI's `--expires <date>`).
 */
export type TokenExpiry = "never" | { days: 30 | 90 } | { at_ms: number } | { date: string; tz: string };

/**
 * What `rotateKey` did. `done`: the account is under the key `words` spells; `applied`: this device's changes added
 * onto its history; `earlier`: it is the key of an earlier replacement from this device that had gone through (no new
 * one was started). `unknown`: the server didn't answer the commit; the new key is kept and settled later.
 */
export type RotateOutcome = { outcome: "done"; words: string; applied: number; leftOut: number; earlier: boolean } | { outcome: "unknown" };

/** What `rotateAbort` did; `applied` as `RotateOutcome`'s. */
export type AbortOutcome = { outcome: "cancelled" } | { outcome: "adopted"; applied: number; leftOut: number };

export type { JoinCheck, JoinMode, Me, ServerInfo, ServerProbe, SessionInfo, Strength };

/** The name of the token Set up Taskwarrior makes (velvet-core's `taskwarrior::TOKEN_NAME`, which the CLI uses too). */
export const TASKWARRIOR_TOKEN = "Taskwarrior";

/** A session list holds a Taskwarrior token. */
export const hasTaskwarrior = (sessions: SessionInfo[]) => sessions.some((s) => s.kind === "token" && s.name === TASKWARRIOR_TOKEN);

/** `setUpTaskwarrior`'s answer: velvet-core's `TaskwarriorSettings` and the new token's id. */
export type TaskwarriorSetup = { settings: { server_url: string; client_id: string; encryption_secret: string }; tokenId: number };

export type Request = { id: number } & (
  /** `taskId`: the id an AddTask gives its task; adding it again does nothing. */
  | { op: "exec"; command: Command; taskId?: string }
  | { op: "lists" }
  | { op: "listView"; key: ListKey }
  | { op: "allTasks"; keys: ListKey[] }
  /** Resolves to a `StarredView`: Starred's sort, and its tasks with their headings. */
  | { op: "starred" }
  /** Resolves to a `SearchResult`. */
  | { op: "search"; query: SearchQuery }
  /** Resolves to a `TagSummary[]`: every tag on an open or completed task, in alphabetical order. */
  | { op: "tags" }
  /** Resolves to a `string[]`: the priorities other than High, Medium and Low on open and completed tasks, in alphabetical order. */
  | { op: "ownPriorities" }
  | { op: "agenda" }
  | { op: "task"; taskId: string }
  | { op: "reminders"; fromMs: number; toMs: number; allDayMinutes: number | null }
  /** The core's reminder policy: what to show now and what to arm timers for. `shown` maps key to fire time (ms). */
  | { op: "planReminders"; list: Reminder[]; nowMs: number; shown: Record<string, number> }
  | { op: "pruneShown"; shown: Record<string, number>; nowMs: number }
  | { op: "sync" }
  | { op: "deviceMode" }
  /** Welcome's "Use on this device only". */
  | { op: "setLocalOnly" }
  /** What the server at `server` offers (resolves to a `ServerInfo`). */
  | { op: "serverInfo"; server: string }
  /** The account (resolves to an `AccountState`). */
  | { op: "account" }
  | { op: "signup"; server: string; email: string; password: string; invite: string | null; free?: FreeLink | null }
  /** `code`: once this failed with `second_step_required`, the authenticator app's or a recovery code. */
  | ({ op: "login"; server: string; email: string; password: string } & Second)
  /** What the account can sign in with after its password (resolves to a `SecondStepOptions`). `server`: null for this site's. */
  | { op: "secondStepOptions"; server: string | null; email: string; password: string }
  /** A setup code: resolves to the `number` step. */
  | { op: "redeemCode"; code: string }
  /** At the `number` step, every `LINK_POLL_MS`: that step again, or `linked`. */
  | { op: "signInWait" }
  | { op: "signInLinked" }
  /** At the `key` step: 24 words or the raw key. */
  | { op: "signInKey"; key: string }
  | { op: "signInContinue"; choice: "words_saved" | "add_local" | "remove_local" | JoinMode }
  /** Drops a sign-in in progress: its session is revoked, nothing is stored. */
  | { op: "signInCancel" }
  /** Signs out (the session is revoked when the server answers); `removeData` also empties this device. */
  | { op: "signOut"; removeData: boolean }
  | { op: "strength"; password: string; email: string }
  | { op: "me" }
  /** What the server sells (resolves to a `Plan`). In these, `session` is the billing page's own; null: this device's. */
  | { op: "billingPlan"; session: BillingSession | null }
  /** Signs in for one billing page alone (resolves to its `BillingSession`). Nothing is stored; the page ends it. */
  | ({ op: "billingLogin"; email: string; password: string } & Second)
  | { op: "billingLogout"; session: BillingSession }
  /** The account the billing page is for (resolves to a `Me`, or null when nobody is signed in). */
  | { op: "billingMe"; session: BillingSession | null }
  /**
   * The address of Stripe's page: to pay for `order`, or to manage the subscription. Null when nobody is signed in.
   * Rejects with `TERMS_CHANGED` when the account, or for an order the terms, are no longer the ones `shown`.
   */
  | { op: "billingOpen"; session: BillingSession | null; shown: Shown; order: Order }
  | { op: "billingOpen"; session: BillingSession | null; shown: Shown; manage: "cancel" | "card" | null }
  /** These need no sign-in, and never say whether an address has an account. The first emails a link to cancel. */
  | { op: "billingCancelRequest"; email: string }
  /** The address of Stripe's page to cancel, with the emailed link's token. */
  | { op: "billingCancel"; token: string }
  | { op: "billingWithdraw"; name: string; email: string }
  /** Asks for an email when it opens in `country`. The emailed link's token confirms that (resolves to the country) or takes it back. */
  | { op: "billingWait"; email: string; country: string }
  | { op: "billingWaitConfirm" | "billingWaitRemove"; token: string }
  | { op: "sessions" }
  /** `sessionId`: a `SessionInfo` id (`id` is the request's own). */
  | { op: "revokeSession"; sessionId: number }
  /** Resolves to `{token, id, server, clientId, keyFormat}`: the token is shown once. */
  | { op: "createToken"; name: string; scopes: string[]; expiry: TokenExpiry }
  /** `revoke`: the ids of sessions to sign out. */
  | { op: "changePassword"; current: string; next: string; revoke: number[] }
  | { op: "verifyResend" }
  /** Two-step sign-in (resolves to a `SecondStep`). */
  | { op: "secondStep" }
  /** A new authenticator app (resolves to an `AppSetup`); `secondStepConfirm` puts it to use. */
  | { op: "secondStepApp"; password: string }
  /** Resolves to the recovery codes, or null when the ones there are stay. */
  | { op: "secondStepConfirm"; code: string }
  /** For the browser to make a passkey (resolves to a `PasskeySetup`); `secondStepPasskeyConfirm` adds it. */
  | { op: "secondStepPasskey"; password: string }
  /** Resolves as `secondStepConfirm`. */
  | { op: "secondStepPasskeyConfirm"; made: NewPasskey }
  | { op: "secondStepPasskeyRemove"; password: string; passkey: string }
  | { op: "secondStepRecoveryCodes"; password: string }
  | { op: "secondStepOff"; password: string }
  | { op: "verifyEmail"; token: string }
  /** `server`: null for this site's. */
  | { op: "resetRequest"; server: string | null; email: string }
  | { op: "resetConfirm"; token: string; password: string }
  /** A setup code for another device (resolves to `{code}`); it ends the one before. */
  | { op: "pairCode" }
  /** How far the setup code `code` got: a `LinkState`, asked every `LINK_POLL_MS`. An error ends it. */
  | { op: "pairPoll"; code: string }
  /** The number chosen; the wrong one ends it. */
  | { op: "pairChoose"; code: string; number: number }
  | { op: "pairDeny"; code: string }
  /** Replaces the account's encryption key (resolves to a `RotateOutcome`). */
  | { op: "rotateKey"; password: string }
  /**
   * Drops a pending key replacement (this device's or another's). Resolves to an `AbortOutcome`: `adopted` when this
   * device's own replacement had in fact gone through (its key is adopted, as a sync would).
   */
  | { op: "rotateAbort"; password: string }
  /** Deletes the account; this device keeps its tasks, local only. */
  | { op: "deleteAccount"; password: string }
  /** After `history_mismatch`: joins the account's server keeping its tasks, merging, or rejoining. Resolves to `{applied}`: this device's changes a Rejoin added. */
  | { op: "resolveSession"; mode: "KeepRemote" | "Merge" | "Rejoin" }
  /** Checks a repeat the way saving the task would (valid rule, a date, no deadline) without saving; rejects with the core's error. */
  | { op: "checkRepeat"; rule: RepeatRule; when: When | null; deadline: string | null }
  /** Checks the name of a new tag; resolves to the name to store (without a `#` in front) or rejects with the core's error. */
  | { op: "checkTag"; name: string }
  /** The account's encryption key after the password (resolves to `{words, raw}`). */
  | { op: "showKey"; password: string }
  /**
   * After the password, creates a token named Taskwarrior (sync only, no expiry) and resolves to a `TaskwarriorSetup`:
   * Taskwarrior's settings for it (the key among them) and the token's id.
   */
  | { op: "setUpTaskwarrior"; password: string }
  | { op: "poke"; reason: "focus" | "edit" }
  /** Another version of the app, with an engine of its own, may have changed the tasks and is gone. */
  | { op: "reread" }
  /** Test-only (reached through the `?test=1` hook): shifts the worker's notion of now; null restores the real clock. */
  | { op: "testNow"; ms: number | null }
  /** Test-only (e2e builds): runs the worker's 60 s timer callback once, now (page.clock cannot reach worker timers). */
  | { op: "testTick" }
  /** Test-only (e2e builds): makes the worker see this IANA zone as the machine's (a trip); null restores the real one. */
  | { op: "testTz"; tz: string | null }
);

/** A sign-in of one billing page, on a device that isn't signed in. Only that page has it. */
export type BillingSession = { server: string; token: string };

/** What the page said when the person pressed the button. */
export type Shown = { clientId: string; trialUsed: boolean; plan: Plan | null };

/** The code of a `billingOpen` refused because the page is out of date. */
export const TERMS_CHANGED = "terms_changed";

/** A request as the caller writes it: the client assigns the id. */
export type RequestBody = Request extends infer R ? (R extends unknown ? Omit<R, "id"> : never) : never;

/** What a sync (or a settled key replacement) just did, said once. The state says what is true now. */
export type Notice = {
  /** This device's changes added to the account's new history. */
  applied?: number;
  /** With `applied`: this device's changes it left out (the account's version is newer, or it deleted it). */
  leftOut?: number;
  /** How many changes the server had lost and this device put back. */
  putBack?: number;
  /**
   * This device's pending key (a key replacement whose outcome it didn't learn) settled: `adopted` (the replacement had
   * gone through: this device uses the new key now) or `dropped` (it never will).
   */
  keySettled?: "adopted" | "dropped";
};

export type Event = { type: "change"; revision: number } | { type: "sync"; state: SyncState } | { type: "notice"; notice: Notice };

/**
 * Page-to-worker messages that are not requests: tab visibility (for the 60 s sync timer),
 * a heartbeat that repeats the visibility (the worker drops ports silent for 90 s), and close (page is going away).
 */
export type PageMessage = { type: "visibility"; visible: boolean } | { type: "heartbeat"; visible: boolean } | { type: "close" };

export type ToWorker = Request | PageMessage;

/** Dedicated-worker fallback handshake: the first message the page gets. */
export type Handshake = { type: "ready" } | { type: "locked" } | { type: "error"; message: string };

export type Response = { id: number } & ({ ok: true; result: unknown } | { ok: false; error: ErrorBody });

export type FromWorker = Response | Event | Handshake;

export function isResponse(m: FromWorker): m is Response {
  return "id" in m;
}

/** Another tab already runs the engine (only in the dedicated-worker fallback). */
export class EngineBusyError extends Error {
  constructor() {
    super("Velvet is open in another tab");
    this.name = "EngineBusyError";
  }
}

/** An op refused because another one that changes this device's sync runs (code `busy`; any tab's: one worker). */
export const BUSY_TEXT = "Something else is changing this device's sync, maybe in another tab. Try again in a moment.";

/** The error a failed call rejects with. */
export class EngineError extends Error {
  readonly kind: ErrorBody["kind"];
  /** The server's error code, on `account` errors. */
  readonly code: string | undefined;
  constructor(body: ErrorBody) {
    super(body.message);
    this.name = "EngineError";
    this.kind = body.kind;
    this.code = body.code;
  }
}

// A Record, so adding an ErrorKind in Rust (and regenerating) fails to compile until it is listed here.
const KNOWN_KINDS: Record<ErrorKind, true> = { invalid_input: true, not_found: true, duplicate_list_name: true, duplicate_tag_name: true, sync_unreachable: true, sync_rejected: true, unknown_account: true, history_mismatch: true, signed_out: true, wrong_key: true, rotation_in_progress: true, email_unconfirmed: true, not_subscribed: true, update_required: true, account: true, storage: true, corrupt: true };

/** Parses the JSON body wasm errors carry; anything else (including an unknown `kind`) becomes a `storage` error. */
export function toErrorBody(e: unknown): ErrorBody {
  const message = e instanceof Error ? e.message : String(e);
  try {
    const parsed = JSON.parse(message) as Partial<ErrorBody>;
    if (typeof parsed.kind === "string" && Object.hasOwn(KNOWN_KINDS, parsed.kind) && typeof parsed.message === "string") {
      return { kind: parsed.kind, message: parsed.message, ...(typeof parsed.code === "string" && { code: parsed.code }) };
    }
  } catch {
    // not JSON
  }
  return { kind: "storage", message };
}
