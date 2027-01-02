// Mapping between the repeat dialog's form and the core's RepeatRule, plus the texts that describe a rule.
// It builds rules; the core decides whether a rule is valid.
import type { Freq } from "../core/generated/Freq";
import type { MonthlyBy } from "../core/generated/MonthlyBy";
import type { RepeatRule } from "../core/generated/RepeatRule";
import type { Weekday } from "../core/generated/Weekday";
import { weekdayOf } from "./dateLabels";

/** The core's weekday strings (chrono's serde names), indexed by JS getDay() (0 = Sunday). */
export const WEEKDAY_CODES = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"] as const satisfies readonly Weekday[];
export const WEEKDAY_NAMES = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"] as const;
export const MONTH_NAMES = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"] as const;

export type RepeatForm = {
  freq: Freq;
  interval: number;
  weekdays: Weekday[];
  monthlyKind: "day" | "nth";
  /** The day of the month of the rule being edited, if it has one. */
  monthDay: number | null;
  endKind: "never" | "on" | "after";
  endOn: string;
  endAfter: number;
};

const parts = (ymd: string) => {
  const [y, m, d] = ymd.split("-").map(Number);
  return { y, m, d };
};

/** The date one month after `ymd` (clamped to the end of that month). */
export function addMonth(ymd: string): string {
  const { y, m, d } = parts(ymd);
  const last = new Date(Date.UTC(y, m + 1, 0)).getUTCDate();
  const t = new Date(Date.UTC(y, m, Math.min(d, last)));
  return `${String(t.getUTCFullYear()).padStart(4, "0")}-${String(t.getUTCMonth() + 1).padStart(2, "0")}-${String(t.getUTCDate()).padStart(2, "0")}`;
}

/** Which occurrence of its weekday `ymd` is in its month: 1..4, or -1 for the 5th (the last). */
export function nthWeekdayOf(ymd: string): { n: number; weekday: Weekday } {
  const { d } = parts(ymd);
  const n = Math.ceil(d / 7);
  return { n: n > 4 ? -1 : n, weekday: WEEKDAY_CODES[weekdayOf(ymd)] };
}

/** The day that a monthly repeat from `ymd` is on. A rule for the 31st keeps it in a shorter month, where it is on the last day. */
export function monthDayOf(f: Pick<RepeatForm, "monthDay">, ymd: string): number {
  const { y, m, d } = parts(ymd);
  const last = new Date(Date.UTC(y, m, 0)).getUTCDate();
  return d === last ? Math.max(d, f.monthDay ?? 0) : d;
}

const ordinal = (n: number): string => (n === -1 ? "last" : ["", "1st", "2nd", "3rd", "4th"][n]);
const dayName = (code: Weekday): string => WEEKDAY_NAMES[WEEKDAY_CODES.indexOf(code)] ?? code;

export const nthLabel = (ymd: string): string => {
  const { n, weekday } = nthWeekdayOf(ymd);
  return `the ${ordinal(n)} ${dayName(weekday)}`;
};

export function defaultForm(startsYmd: string): RepeatForm {
  return { freq: "Daily", interval: 1, weekdays: [], monthlyKind: "day", monthDay: null, endKind: "never", endOn: addMonth(startsYmd), endAfter: 30 };
}

export function ruleToForm(rule: RepeatRule, startsYmd: string): RepeatForm {
  const base = defaultForm(startsYmd);
  const end = rule.end;
  return {
    ...base,
    freq: rule.freq,
    interval: rule.interval,
    weekdays: [...rule.weekdays],
    monthlyKind: rule.monthly && "NthWeekday" in rule.monthly ? "nth" : "day",
    monthDay: rule.monthly && "DayOfMonth" in rule.monthly ? rule.monthly.DayOfMonth : null,
    endKind: end === "Never" ? "never" : "On" in end ? "on" : "after",
    endOn: typeof end === "object" && "On" in end ? end.On : base.endOn,
    endAfter: typeof end === "object" && "After" in end ? end.After : base.endAfter,
  };
}

export function formToRule(f: RepeatForm, startsYmd: string): RepeatRule {
  let monthly: MonthlyBy | null = null;
  if (f.freq === "Monthly") monthly = f.monthlyKind === "day" ? { DayOfMonth: monthDayOf(f, startsYmd) } : { NthWeekday: nthWeekdayOf(startsYmd) };
  return {
    freq: f.freq,
    interval: f.interval,
    weekdays: f.freq === "Weekly" ? [...f.weekdays] : [],
    monthly,
    end: f.endKind === "never" ? "Never" : f.endKind === "on" ? { On: f.endOn } : { After: f.endAfter },
  };
}

export type Preset = "none" | "daily" | "weekly" | "monthly" | "yearly";

/** The Create dialog's preset rules for a start date. */
export function presetRule(p: Exclude<Preset, "none">, startsYmd: string): RepeatRule {
  const rule = (freq: Freq, weekdays: Weekday[] = [], monthly: MonthlyBy | null = null): RepeatRule => ({ freq, interval: 1, weekdays, monthly, end: "Never" });
  switch (p) {
    case "daily":
      return rule("Daily");
    case "weekly":
      return rule("Weekly", [WEEKDAY_CODES[weekdayOf(startsYmd)]]);
    case "monthly":
      return rule("Monthly", [], { DayOfMonth: parts(startsYmd).d });
    case "yearly":
      return rule("Yearly");
  }
}

export const presetLabel = (p: Preset, startsYmd: string): string => {
  const { m, d } = parts(startsYmd);
  switch (p) {
    case "none":
      return "Does not repeat";
    case "daily":
      return "Daily";
    case "weekly":
      return `Weekly on ${dayName(WEEKDAY_CODES[weekdayOf(startsYmd)])}`;
    case "monthly":
      return `Monthly on day ${d}`;
    case "yearly":
      return `Annually on ${MONTH_NAMES[m - 1]} ${d}`;
  }
};

/** The preset a rule equals for this start date, or null for a custom rule. */
export function presetOf(rule: RepeatRule | null, startsYmd: string): Preset | null {
  if (rule === null) return "none";
  for (const p of ["daily", "weekly", "monthly", "yearly"] as const) if (JSON.stringify(presetRule(p, startsYmd)) === JSON.stringify(rule)) return p;
  return null;
}

/** A short description of a rule, e.g. "Every 2 weeks on Mon, Wed, ends after 3 times". */
export function repeatSummary(rule: RepeatRule): string {
  const unit = { Daily: "day", Weekly: "week", Monthly: "month", Yearly: "year" }[rule.freq];
  let s = rule.interval === 1 ? `Every ${unit}` : `Every ${rule.interval} ${unit}s`;
  if (rule.freq === "Weekly" && rule.weekdays.length > 0) s += ` on ${rule.weekdays.join(", ")}`;
  if (rule.monthly) {
    s += "DayOfMonth" in rule.monthly ? ` on day ${rule.monthly.DayOfMonth}` : ` on ${rule.monthly.NthWeekday.n === -1 ? "the last" : `the ${ordinal(rule.monthly.NthWeekday.n)}`} ${dayName(rule.monthly.NthWeekday.weekday)}`;
  }
  if (rule.end !== "Never") s += "On" in rule.end ? `, until ${rule.end.On}` : `, ${rule.end.After} times`;
  return s;
}

