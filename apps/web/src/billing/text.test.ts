import { describe, expect, it } from "vitest";
import type { Billing } from "../core/generated/Billing";
import type { Plan } from "../core/generated/Plan";
import { choiceText, consentText, countryName, offerText, otherCountries, statusText } from "./text";

const NOW = new Date(2026, 11, 28, 15).getTime();
const at = (y: number, m: number, d: number) => new Date(y, m - 1, d, 12).getTime();
const plan: Plan = {
  month: { amount: 299, currency: "usd" },
  year: { amount: 2999, currency: "usd" },
  trial_days: 14,
  refund_days: 14,
  countries: ["US"],
  terms: "https://example.test/terms",
  refund_policy: "https://example.test/refunds",
  support: "help@example.test",
};
const billing = (b: Partial<Billing>): Billing => ({
  sync: "on",
  sync_message: null,
  status: "active",
  interval: "month",
  free: false,
  ends: false,
  paid_until: at(2027, 2, 11),
  trial_used: true,
  delete_warning: null,
  refund_policy: null,
  page: null,
  ...b,
});

describe("what is offered", () => {
  it("names both prices and what a year saves", () => {
    expect(choiceText(plan, "month")).toBe("$2.99 a month");
    expect(choiceText(plan, "year")).toBe("$29.99 a year (save 16%)");
  });

  it("dates the trial's end, for a month and a year", () => {
    const month = offerText(plan, "month", "trial", NOW);
    expect(month.terms).toBe("Free for 14 days. Then $2.99 on January 11, and every month until you cancel.");
    expect(month.more).toEqual(["Plus tax, if any.", "Cancel in Settings before January 11 and you pay nothing.", "First payment refunded if you ask within 14 days."]);
    expect(offerText(plan, "year", "trial", NOW).terms).toBe("Free for 14 days. Then $29.99 on January 11, and every year until you cancel.");
  });

  it("charges today after an earlier trial, and never for a free link", () => {
    expect(offerText(plan, "month", "paid", NOW).terms).toBe("$2.99 today, and every month until you cancel.");
    const free = offerText(plan, "month", "free", NOW);
    expect(consentText(free)).toBe("Free. No card needed. Start now. I agree to the terms and refund policy.");
  });

  it("keeps what was agreed to within what the server takes", () => {
    for (const interval of ["month", "year"] as const) for (const kind of ["trial", "paid", "free"] as const) expect(consentText(offerText(plan, interval, kind, NOW)).length).toBeLessThanOrEqual(500);
  });
});

describe("the countries it isn't sold in", () => {
  it("are all the others, each with a name, by name", () => {
    const names = otherCountries(["US"]).map(countryName);
    expect(names).toHaveLength(249);
    expect(new Set(names).size).toBe(249);
    expect(names.filter((n) => /^[A-Z]{2}$/.test(n))).toEqual([]);
    expect(names).not.toContain("United States");
    expect(names.slice(0, 3)).toEqual(["Afghanistan", "Åland Islands", "Albania"]);
    expect(names.at(-1)).toBe("Zimbabwe");
  });
});

describe("the subscription", () => {
  const text = (b: Partial<Billing>) => {
    const s = statusText(billing(b), plan, NOW);
    return [s.text, s.action];
  };

  it("says where it stands and what to do", () => {
    expect(text({ status: "trialing", paid_until: at(2027, 1, 11) })).toEqual(["Trial ends January 11. Then $2.99 a month.", "cancel"]);
    expect(text({})).toEqual(["Renews February 11 for $2.99.", "cancel"]);
    expect(text({ interval: "year", paid_until: at(2027, 12, 28) })).toEqual(["Renews December 28, 2027 for $29.99.", "cancel"]);
    expect(text({ ends: true })).toEqual(["Cancelled. Sync works until February 11.", "resume"]);
    expect(text({ status: "past_due" })).toEqual(["Payment failed. Update your card to keep syncing.", "card"]);
    expect(text({ free: true })).toEqual(["Free account.", null]);
  });

  it("after it ended offers a new one, in the server's words once sync is paused", () => {
    expect(text({ status: "canceled" })).toEqual(["Cancelled. Sync works until February 11.", "renew"]);
    expect(text({ status: "canceled", paid_until: NOW - 1000 })).toEqual(["Your subscription has ended.", "renew"]);
    expect(text({ status: "canceled", sync: "read_only", sync_message: "Paused." })).toEqual(["Paused.", "renew"]);
    expect(text({ status: "none", sync: "never", sync_message: "Subscribe.", paid_until: null })).toEqual(["Subscribe.", "subscribe"]);
  });

  it("leaves the price out when it isn't known", () => {
    expect(statusText(billing({}), null, NOW).text).toBe("Renews February 11.");
    expect(text({ interval: null })).toEqual(["Renews February 11.", "cancel"]);
  });
});
