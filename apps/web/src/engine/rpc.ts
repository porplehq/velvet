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
import type { ServerInfo } from "../core/generated/ServerInfo";
import type { SessionInfo } from "../core/generated/SessionInfo";
import type { Strength } from "../core/generated/Strength";
import type { SearchQuery } from "../core/generated/SearchQuery";

/** `welcome`: nothing chosen yet. `local`: this device only, no sync. `synced`: has an account. */
export type DeviceMode = "welcome" | "local" | "synced";

export type SyncState = {
  /**
   * `history_mismatch`: the server's tasks don't follow this device's (offer KeepRemote or Merge).
   * `signed_out`: the account is kept but has no session (sign in again). `email_unconfirmed`: the account's address
   * isn't confirmed yet. `rotation_in_progress`: the account's key is being replaced (sync waits). `rotation_unfinished`:
   * this device's key replacement didn't settle (cancel it). `disabled`: the server's operator disabled the account.
   * `error`: the sync failed for another reason (storage, an answer Velvet can't read); the next one tries again.
   * `moved`: the server redirects elsewhere (reload to follow it). `update_required`: the data is from a newer Velvet (writes and
   * syncs stop until this one is updated; reading keeps working). `moved`, `disabled` and `update_required` stop background syncs.
   */
  status:
    | "idle"
    | "syncing"
    | "offline"
    | "error"
    | "rejected"
    | "history_mismatch"
    | "local"
    | "signed_out"
    | "email_unconfirmed"
    | "rotation_in_progress"
    | "rotation_unfinished"
    | "disabled"
    | "update_required"
    | "moved";
  lastSyncedMs: number | null;
  /** With `signed_out`: the server was restored to before this device's key. */
  restored?: true;
  /** Set once, on the state after a sync that rejoined the account's new history: this device's changes it added. */
  applied?: number;
  /** With `applied`: this device's changes it left out (the account's version is newer, or it deleted it). */
  leftOut?: number;
  /** Set once: how many changes the server had lost and this device put back. */
  putBack?: number;
  /**
   * Set once, on the state after this device's pending key (a key replacement whose outcome it didn't learn) settled:
   * `adopted` (the replacement had gone through: this device uses the new key now) or `dropped` (it never will).
   */
  keySettled?: "adopted" | "dropped";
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

/** Where a sign-in stands: every sign-in op resolves with the next step. */
export type SignInStep =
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
  | { op: "signup"; server: string; email: string; password: string; invite: string | null }
  | { op: "login"; server: string; email: string; password: string }
  /** A pairing code. */
  | { op: "redeemCode"; code: string }
  /** At the `key` step: 24 words or the raw key. */
  | { op: "signInKey"; key: string }
  | { op: "signInContinue"; choice: "words_saved" | "add_local" | "remove_local" | JoinMode }
  /** Drops a sign-in in progress: its session is revoked, nothing is stored. */
  | { op: "signInCancel" }
  /** Signs out (the session is revoked when the server answers); `removeData` also empties this device. */
  | { op: "signOut"; removeData: boolean }
  | { op: "strength"; password: string; email: string }
  | { op: "me" }
  | { op: "sessions" }
  /** `sessionId`: a `SessionInfo` id (`id` is the request's own). */
  | { op: "revokeSession"; sessionId: number }
  /** Resolves to `{token, id, server, clientId, keyFormat}`: the token is shown once. */
  | { op: "createToken"; name: string; scopes: string[]; expiry: TokenExpiry }
  /** `revoke`: the ids of sessions to sign out. */
  | { op: "changePassword"; current: string; next: string; revoke: number[] }
  | { op: "verifyResend" }
  | { op: "verifyEmail"; token: string }
  | { op: "resetRequest"; server: string; email: string }
  | { op: "resetConfirm"; token: string; password: string }
  /** A pairing code for another device (resolves to `{code, expiresMs}`). */
  | { op: "pairCode" }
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

/** A request as the caller writes it: the client assigns the id. */
export type RequestBody = Request extends infer R ? (R extends unknown ? Omit<R, "id"> : never) : never;

export type Event = { type: "change"; revision: number } | { type: "sync"; state: SyncState };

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

/**
 * The sync state to show after `prev` when `prev` was never rendered (two states arrived in one batch): `prev`'s
 * one-shot `keySettled`, `applied`, `leftOut` and `putBack` move onto `next` (whose own values win), so they aren't lost; not onto a `local`
 * state (a device that left its account). Otherwise `next`.
 */
export function foldSyncState(prev: SyncState, next: SyncState, prevRendered: boolean): SyncState {
  if (prevRendered || next.status === "local" || (prev.keySettled === undefined && prev.applied === undefined && prev.leftOut === undefined && prev.putBack === undefined)) return next;
  return {
    ...next,
    ...(next.keySettled === undefined && prev.keySettled !== undefined && { keySettled: prev.keySettled }),
    ...(next.applied === undefined && prev.applied !== undefined && { applied: prev.applied }),
    ...(next.leftOut === undefined && prev.leftOut !== undefined && { leftOut: prev.leftOut }),
    ...(next.putBack === undefined && prev.putBack !== undefined && { putBack: prev.putBack }),
  };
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
const KNOWN_KINDS: Record<ErrorKind, true> = { invalid_input: true, not_found: true, duplicate_list_name: true, duplicate_tag_name: true, sync_unreachable: true, sync_rejected: true, unknown_account: true, history_mismatch: true, signed_out: true, wrong_key: true, rotation_in_progress: true, email_unconfirmed: true, update_required: true, account: true, storage: true, corrupt: true };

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

/** The sync status a failed sync shows; `error` for failures with no status of their own (they are logged). */
export function syncStatusFor(kind: ErrorKind): SyncState["status"] {
  switch (kind) {
    case "sync_rejected":
      return "rejected";
    case "history_mismatch":
    case "signed_out":
    case "rotation_in_progress":
    case "email_unconfirmed":
    case "update_required":
      return kind;
    case "sync_unreachable":
      return "offline";
    default:
      return "error";
  }
}
