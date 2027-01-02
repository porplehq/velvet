import { describe, expect, it } from "vitest";
import type { RepeatRule } from "../core/generated/RepeatRule";
import { addMonth, defaultForm, formToRule, nthWeekdayOf, presetOf, presetRule, repeatSummary, ruleToForm } from "./repeat";

// 2026-12-03 is a Thursday, the first of its weekday in December.
const START = "2026-12-03";

describe("rule/form mapping", () => {
  it("roundtrips a monthly nth-weekday rule ending after 3", () => {
    const rule: RepeatRule = { freq: "Monthly", interval: 1, weekdays: [], monthly: { NthWeekday: { n: 1, weekday: "Thu" } }, end: { After: 3 } };
    const form = ruleToForm(rule, START);
    expect(form).toMatchObject({ freq: "Monthly", monthlyKind: "nth", endKind: "after", endAfter: 3 });
    expect(formToRule(form, START)).toEqual(rule);
  });
  it("roundtrips weekly weekdays and an end date", () => {
    const rule: RepeatRule = { freq: "Weekly", interval: 2, weekdays: ["Mon", "Wed"], monthly: null, end: { On: "2027-01-31" } };
    expect(formToRule(ruleToForm(rule, START), START)).toEqual(rule);
  });
  it("keeps the 31st when edited in a shorter month", () => {
    const rule = presetRule("monthly", "2027-01-31");
    const form = ruleToForm(rule, "2027-02-28");
    expect(formToRule(form, "2027-02-28")).toEqual(rule);
    expect(formToRule(form, "2027-02-27").monthly).toEqual({ DayOfMonth: 27 });
    expect(formToRule(form, "2028-02-28").monthly).toEqual({ DayOfMonth: 28 }); // a leap year
    expect(formToRule({ ...defaultForm("2027-02-28"), freq: "Monthly" }, "2027-02-28").monthly).toEqual({ DayOfMonth: 28 });
    expect(formToRule(ruleToForm(presetRule("monthly", "2027-01-15"), "2027-01-31"), "2027-01-31").monthly).toEqual({ DayOfMonth: 31 });
  });
  it("drops options that do not apply to the frequency", () => {
    const f = { ...defaultForm(START), freq: "Daily" as const, weekdays: ["Mon" as const], monthlyKind: "nth" as const };
    expect(formToRule(f, START)).toEqual({ freq: "Daily", interval: 1, weekdays: [], monthly: null, end: "Never" });
  });
  it("defaults the On date to a month after the start and After to 30", () => {
    expect(defaultForm(START)).toMatchObject({ endOn: "2027-01-03", endAfter: 30 });
    expect(addMonth("2026-01-31")).toBe("2026-02-28");
  });
});

describe("nthWeekdayOf", () => {
  it("counts the occurrence and maps the 5th to last", () => {
    expect(nthWeekdayOf("2026-12-03")).toEqual({ n: 1, weekday: "Thu" });
    expect(nthWeekdayOf("2026-12-24")).toEqual({ n: 4, weekday: "Thu" });
    expect(nthWeekdayOf("2026-12-31")).toEqual({ n: -1, weekday: "Thu" });
  });
});

describe("presets and summary", () => {
  it("recognises presets", () => {
    expect(presetOf(null, START)).toBe("none");
    expect(presetOf(presetRule("weekly", START), START)).toBe("weekly");
    expect(presetOf(presetRule("weekly", START), "2026-12-04")).toBeNull();
  });
  it("summarises", () => {
    expect(repeatSummary(presetRule("daily", START))).toBe("Every day");
    expect(repeatSummary({ freq: "Weekly", interval: 2, weekdays: ["Mon", "Wed"], monthly: null, end: { After: 3 } })).toBe("Every 2 weeks on Mon, Wed, 3 times");
    expect(repeatSummary({ freq: "Monthly", interval: 1, weekdays: [], monthly: { NthWeekday: { n: -1, weekday: "Fri" } }, end: "Never" })).toBe("Every month on the last Friday");
  });
});
