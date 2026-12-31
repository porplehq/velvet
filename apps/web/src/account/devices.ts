// The words and rules of Settings → Account and devices: setup-code countdown, token names, scopes, expiry, and the agent's settings.
import type { TokenExpiry } from "../engine/rpc";
import { fullDateTime } from "../lib/dateLabels";

/** What linking a new device says, on either side. */
export const LINK = {
  intro: "Your new device signs in and gets your encryption key, with nothing to type.",
  scan: "Scan this code on your new device, or paste it there.",
  title: "Link this device?",
  asks: (device: string) => `${device} wants to join your account. It will be able to see and change all your tasks.`,
  choose: "Choose the number it shows:",
  deny: "Don't link",
  linking: "Linking…",
  linked: "Device linked.",
  expired: "This code has expired.",
  number: "Choose this number on your other device.",
  waiting: "Waiting for your other device…",
};

/** A token's scopes, in the server's order, each with its line. `sync` is always included. */
export const SCOPES: { scope: string; line: string }[] = [
  { scope: "sync", line: "Sync tasks and register for push. Always included." },
  { scope: "account:read", line: "See the account and its devices and tokens." },
  { scope: "devices:write", line: "Sign out other devices and tokens." },
  { scope: "tokens:write", line: "Create tokens, with at most this token's own scopes." },
];

/** A token's scopes in `SCOPES`' order (any the web doesn't know last), comma-separated. */
export function scopesText(scopes: string[]): string {
  const rank = (x: string) => {
    const i = SCOPES.findIndex((s) => s.scope === x);
    return i === -1 ? SCOPES.length : i;
  };
  return [...scopes].sort((a, b) => rank(a) - rank(b)).join(", ");
}

/**
 * A setup code's lifetime: the spec's 10 minutes (the server's `PAIRING_MINUTES` default). The server's answer has
 * the expiry on its own clock but not its time now, so the page counts this down from when the code arrived instead
 * of comparing the server's clock with its own.
 */
export const PAIR_LIFETIME_MS = 10 * 60_000;

/** How long a setup code that arrived at `receivedMs` has left at `nowMs`, from 0 to `PAIR_LIFETIME_MS`. */
export function pairLeftMs(receivedMs: number, nowMs: number): number {
  return Math.min(PAIR_LIFETIME_MS, Math.max(0, PAIR_LIFETIME_MS - (nowMs - receivedMs)));
}

/** "Expires in N minutes" for a setup code `leftMs` from expiring (rounded up), or null once it has expired. */
export function expiresInText(leftMs: number): string | null {
  if (leftMs <= 0) return null;
  const n = Math.ceil(leftMs / 60_000);
  return n === 1 ? "Expires in 1 minute" : `Expires in ${n} minutes`;
}

/** A token's name as the server takes it (trimmed, 1 to 100 characters), or null. */
export function tokenName(name: string): string | null {
  const n = name.trim();
  const len = [...n].length;
  return len >= 1 && len <= 100 ? n : null;
}

/** "Never expires" or "Expires Jan 31, 2027, 12:00 AM". */
export function tokenExpiryText(expiresMs: number | null, tz: string): string {
  return expiresMs === null ? "Never expires" : `Expires ${fullDateTime(expiresMs, tz)}`;
}

/** The local date of `ms` as `YYYY-MM-DD` (a date field's value). */
export function ymd(ms: number): string {
  const d = new Date(ms);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
}

export type ExpiryChoice = "never" | "30" | "90" | "date";

/**
 * The expiry to ask for; a date (`YYYY-MM-DD`, from the date field) goes with this device's zone `tz`, and the core
 * makes it the last day the token works (and refuses a past one). Null while no date is picked.
 */
export function tokenExpiry(choice: ExpiryChoice, date: string, tz: string): TokenExpiry | null {
  if (choice === "never") return "never";
  if (choice === "30") return { days: 30 };
  if (choice === "90") return { days: 90 };
  return date === "" ? null : { date, tz };
}

/** What an agent sets besides the key (as `velvet token create` prints it), one `NAME=value` a line. */
export function agentEnv(r: { token: string; server: string; clientId: string; keyFormat: number }): string {
  return [`VELVET_SERVER=${r.server}`, `VELVET_TOKEN=${r.token}`, `VELVET_CLIENT_ID=${r.clientId}`, `VELVET_KEY_FORMAT=${r.keyFormat}`].join("\n");
}
