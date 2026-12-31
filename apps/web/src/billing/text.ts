// All that the web app says about the subscription, in one place. The phone app and the command line have the core's
// `subscription.rs`. The server has the rest (`billing/text.rs`): why sync is
// paused, and what deleting the account means. Prices and numbers of days come from the server.
import type { Billing } from "../core/generated/Billing";
import type { Plan } from "../core/generated/Plan";
import type { Price } from "../core/generated/Price";

export type Interval = "month" | "year";

const DAY_MS = 24 * 60 * 60 * 1000;
/** Dates at least this far away say their year. */
const FAR_MS = 180 * DAY_MS;

export const HEADING = "Sync your tasks across devices";
export const ENCRYPTED = "End-to-end encrypted.";
export const FREE = "Free. No card needed.";
/** Stripe adds tax to the prices, and shows it before the person pays. */
export const TAX = "Plus tax, if any.";
export const WHERE = "Country of residence";
/** Before a link to {@link SELF_HOST}. */
export const NOT_THERE = "Unfortunately, Velvet Tasks Sync isn't available in your country yet. We're making sure we comply with all local rules first. In the meantime, you can ";
export const SELF_HOST = "https://github.com/porplehq/velvet/blob/main/docs/self-hosting.md";
/** On the list of who to tell when it opens in their country. */
export const WAITING = {
  title: "Email me when it opens",
  sent: "Check your email and open the link to confirm.",
  done: (country: string) => `We'll email you when Velvet Tasks Sync opens in ${country}. Then we'll delete your email.`,
  remove: "Remove my email",
  removed: "Your email is removed.",
  open: "Velvet Tasks Sync is open in your country now.",
} as const;
/** The server sells sync, but only a free link lets new people in. */
export const COMING_SOON = "Velvet Tasks Sync is coming soon. If you have a free link, open it to sign up.";
export const NO_SALES = "This server doesn't sell subscriptions.";
export const NO_STRIPE = "Couldn't reach Stripe. Try again in a moment.";

export const priceText = (p: Price) => {
  const format = new Intl.NumberFormat("en-US", { style: "currency", currency: p.currency.toUpperCase() });
  return format.format(p.amount / 10 ** (format.resolvedOptions().maximumFractionDigits ?? 2));
};

export const dayText = (ms: number, now: number) =>
  new Intl.DateTimeFormat("en-US", { month: "long", day: "numeric", ...(ms - now >= FAR_MS && { year: "numeric" }) }).format(ms);

const REGIONS = new Intl.DisplayNames("en", { type: "region" });
export const countryName = (code: string) => REGIONS.of(code) ?? code;

/** ISO 3166-1's codes, and Kosovo's. `Intl` can't list them. */
const COUNTRIES = (
  "AD AE AF AG AI AL AM AO AQ AR AS AT AU AW AX AZ BA BB BD BE BF BG BH BI BJ BL BM BN BO BQ BR BS BT BV BW BY BZ CA CC CD CF CG CH CI CK CL CM " +
  "CN CO CR CU CV CW CX CY CZ DE DJ DK DM DO DZ EC EE EG EH ER ES ET FI FJ FK FM FO FR GA GB GD GE GF GG GH GI GL GM GN GP GQ GR GS GT GU GW GY " +
  "HK HM HN HR HT HU ID IE IL IM IN IO IQ IR IS IT JE JM JO JP KE KG KH KI KM KN KP KR KW KY KZ LA LB LC LI LK LR LS LT LU LV LY MA MC MD ME MF " +
  "MG MH MK ML MM MN MO MP MQ MR MS MT MU MV MW MX MY MZ NA NC NE NF NG NI NL NO NP NR NU NZ OM PA PE PF PG PH PK PL PM PN PR PS PT PW PY QA RE " +
  "RO RS RU RW SA SB SC SD SE SG SH SI SJ SK SL SM SN SO SR SS ST SV SX SY SZ TC TD TF TG TH TJ TK TL TM TN TO TR TT TV TW TZ UA UG UM US UY UZ " +
  "VA VC VE VG VI VN VU WF WS XK YE YT ZA ZM ZW"
).split(" ");

/** Every country but those in `sold`, by name. */
export const otherCountries = (sold: string[]) =>
  COUNTRIES.filter((c) => !sold.includes(c)).sort((a, b) => countryName(a).localeCompare(countryName(b), "en"));

export function choiceText(plan: Plan, interval: Interval): string {
  const price = `${priceText(plan[interval])} a ${interval}`;
  if (interval === "month" || plan.month.currency !== plan.year.currency) return price;
  const saved = Math.floor(100 * (1 - plan.year.amount / (12 * plan.month.amount)));
  return saved > 0 ? `${price} (save ${saved}%)` : price;
}

/** What the person is about to order: `terms` in bold, `more` below it, and the sentence they tick. */
export type Offer = { terms: string; more: string[]; agree: string; button: string };

export function offerText(plan: Plan, interval: Interval, kind: "trial" | "paid" | "free", now: number): Offer {
  if (kind === "free") return { terms: FREE, more: [], agree: "Start now. I agree to the ", button: "Continue" };
  const price = priceText(plan[interval]);
  if (kind === "paid")
    return {
      terms: `${price} today, and every ${interval} until you cancel.`,
      more: [TAX, "Cancel any time in Settings."],
      agree: `Start now. I agree to pay ${price} a ${interval} until I cancel, and to the `,
      button: "Continue to payment",
    };
  const end = new Date(now);
  end.setDate(end.getDate() + plan.trial_days);
  const day = dayText(end.getTime(), now);
  return {
    terms: `Free for ${plan.trial_days} days. Then ${price} on ${day}, and every ${interval} until you cancel.`,
    more: [TAX, `Cancel in Settings before ${day} and you pay nothing.`, `First payment refunded if you ask within ${plan.refund_days} days.`],
    agree: `Start now. I agree to pay ${price} a ${interval} after the trial until I cancel, and to the `,
    button: "Continue to payment",
  };
}

/** What the person agreed to, as they read it; the server keeps it with the subscription. */
export const consentText = (o: Offer) => [o.terms, ...o.more, `${o.agree}terms and refund policy.`].join(" ");

/** The pages that work without signing in. */
export const CANCEL = {
  title: "Cancel subscription",
  link: "Cancel without signing in",
  ask: "Enter your email and we'll send you a link to cancel.",
  sent: "Check your email. If you have a subscription, the link is there.",
  open: "You'll confirm on the next page.",
  done: "If you cancelled, sync works until the end of the time you've paid for, or of your trial.",
  invalid: "This link is invalid or has expired.",
} as const;
/** In law this is withdrawing from the contract. Before the EU opens, the title and the button have to say so: "Withdraw from contract", "Confirm withdrawal". */
export const WITHDRAW = {
  title: "Get a refund",
  check: "Cancel my subscription and refund my payment.",
  confirm: "Request refund",
  sent: "Request sent. We've emailed you a copy.",
  failed: "Couldn't send it. Try again in a moment.",
  name: "Write your name in letters.",
} as const;
/** After the reason it couldn't be sent. */
export const orEmail = (plan: Plan | null) => (plan === null ? "" : ` Or email it to ${plan.support}.`);
export const withdrawText = (plan: Plan | null) =>
  plan === null
    ? "Changed your mind? Ask for a refund here. This also cancels your subscription."
    : `Changed your mind? You can get a full refund within ${plan.refund_days} days of your first payment. This also cancels your subscription.`;

/** The subscription in a sentence, and what can be done about it. */
export type Status = { text: string; bad?: boolean; action: "cancel" | "resume" | "card" | "renew" | "subscribe" | null };

export const ACTION = { cancel: "Cancel subscription", resume: "Resume", card: "Update card", renew: "Renew", subscribe: "Subscribe" } as const;

const RUNNING = ["trialing", "active", "past_due", "unpaid", "paused"];
/** Whether Stripe has a subscription running for it, paid or not: it can't order another. */
export const isRunning = (b: Billing) => RUNNING.includes(b.status);

export function statusText(b: Billing, plan: Plan | null, now: number): Status {
  const interval = b.interval === "year" || b.interval === "month" ? b.interval : null;
  const price = plan === null || interval === null ? null : priceText(plan[interval]);
  const day = b.paid_until === null ? null : dayText(b.paid_until, now);
  if (isRunning(b)) {
    if (b.free && !b.ends) return { text: "Free account.", action: null };
    if (b.status !== "trialing" && b.status !== "active") return { text: "Payment failed. Update your card to keep syncing.", bad: true, action: "card" };
    if (day === null) return { text: "Subscribed.", action: "cancel" };
    if (b.ends) return { text: `Cancelled. Sync works until ${day}.`, action: "resume" };
    if (b.status === "trialing") return { text: `Trial ends ${day}.${price === null ? "" : ` Then ${price} a ${interval}.`}`, action: "cancel" };
    return { text: `Renews ${day}${price === null ? "" : ` for ${price}`}.`, action: "cancel" };
  }
  if (b.sync === "on" && day !== null) return { text: b.paid_until! > now ? `Cancelled. Sync works until ${day}.` : "Your subscription has ended.", action: "renew" };
  if (b.sync === "never") return { text: b.sync_message ?? "No subscription.", action: "subscribe" };
  return { text: b.sync_message ?? "Your subscription has ended.", bad: true, action: "renew" };
}
