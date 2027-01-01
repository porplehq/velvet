import { useSyncExternalStore } from "react";

/**
 * The pages the server's emailed links open: `#/verify?token=…`, `#/reset?token=…`, `#/signup[?invite=…]`, `#/billing`.
 * Stripe's pages come back to `#/billing/done` or `#/billing/cancelled`; `#/free/<code>` is a link to a free account.
 * `#/cancel` and `#/withdraw` work without signing in; Stripe's page to cancel comes back to `#/cancel/done`.
 * `#/waiting?token=…`: on the list of who to tell when it opens in their country.
 */
export type HashRoute =
  | { page: "verify" | "reset" | "waiting"; token: string }
  | { page: "signup"; invite: string | null }
  | { page: "billing"; back: boolean; code: string | null }
  | { page: "cancel"; token: string | null; done: boolean }
  | { page: "withdraw" };

/** Opens the billing page. */
export const openBilling = () => {
  location.hash = "#/billing";
};

/** The link page `hash` names; null for anything else (a link that needs a token and has none too). Extra parameters are ignored. */
export function parseHashRoute(hash: string): HashRoute | null {
  if (!hash.startsWith("#/")) return null;
  const rest = hash.slice(2);
  const q = rest.indexOf("?");
  const path = q === -1 ? rest : rest.slice(0, q);
  const params = new URLSearchParams(q === -1 ? "" : rest.slice(q + 1));
  if (path.startsWith("free/")) {
    const code = path.slice("free/".length);
    return /^[\w-]+$/.test(code) ? { page: "billing", back: false, code } : null;
  }
  switch (path) {
    case "billing":
    case "billing/cancelled":
      return { page: "billing", back: false, code: null };
    case "billing/done":
      return { page: "billing", back: true, code: null };
    case "cancel":
      return { page: "cancel", token: params.get("token") || null, done: false };
    case "cancel/done":
      return { page: "cancel", token: null, done: true };
    case "withdraw":
      return { page: "withdraw" };
    case "verify":
    case "reset":
    case "waiting": {
      const token = params.get("token");
      return token ? { page: path, token } : null;
    }
    case "signup":
      return { page: "signup", invite: params.get("invite") || null };
    default:
      return null;
  }
}

const LEAVE_EVENT = "velvet:leave-hash";

function subscribe(cb: () => void): () => void {
  window.addEventListener("hashchange", cb);
  window.addEventListener(LEAVE_EVENT, cb);
  return () => {
    window.removeEventListener("hashchange", cb);
    window.removeEventListener(LEAVE_EVENT, cb);
  };
}

// The hash string is the snapshot (stable between changes); callers parse it.
const snapshot = () => location.hash;

/** The link page the URL names now, or null. */
export function useHashRoute(): HashRoute | null {
  return parseHashRoute(useSyncExternalStore(subscribe, snapshot));
}

/** Drops the hash from the URL (no new history entry) and tells {@link useHashRoute}. */
export function leaveHashRoute() {
  history.replaceState(history.state, "", location.pathname + location.search);
  window.dispatchEvent(new Event(LEAVE_EVENT));
}
