//! Repeat rules: the mapping between `RepeatRule` and the `iter` RRULE text.
//! The next occurrence is `iter::next_anchor`'s job.

use crate::error::{Result, VelvetError};
use crate::model::*;
use chrono::{Datelike, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Utc, Weekday};
use chrono_tz::Tz;
use std::collections::HashSet;

fn bad(msg: impl Into<String>) -> VelvetError {
    VelvetError::InvalidInput(msg.into())
}

fn wd_code(w: Weekday) -> &'static str {
    match w {
        Weekday::Mon => "MO",
        Weekday::Tue => "TU",
        Weekday::Wed => "WE",
        Weekday::Thu => "TH",
        Weekday::Fri => "FR",
        Weekday::Sat => "SA",
        Weekday::Sun => "SU",
    }
}

fn parse_wd(s: &str) -> Result<Weekday> {
    Ok(match s {
        "MO" => Weekday::Mon,
        "TU" => Weekday::Tue,
        "WE" => Weekday::Wed,
        "TH" => Weekday::Thu,
        "FR" => Weekday::Fri,
        "SA" => Weekday::Sat,
        "SU" => Weekday::Sun,
        _ => return Err(bad(format!("unknown weekday {s:?}"))),
    })
}

/// The rules a task's schedule must meet to repeat: a valid rule, a date, and no deadline. `add_task` and
/// `update_task` apply it when saving; the web app's repeat dialog asks for it too, so a refusal shows before the save.
pub fn check_schedule(
    rule: &RepeatRule,
    when: Option<&When>,
    deadline: Option<NaiveDate>,
) -> Result<()> {
    rule.validate()?;
    if when.is_none() {
        return Err(bad("a repeating task needs a date"));
    }
    if deadline.is_some() {
        return Err(bad("a repeating task can't have a deadline"));
    }
    Ok(())
}

impl RepeatRule {
    pub fn validate(&self) -> Result<()> {
        if self.interval < 1 {
            return Err(bad("repeat interval must be at least 1"));
        }
        if !self.weekdays.is_empty() && self.freq != Freq::Weekly {
            return Err(bad("weekdays are only valid for weekly repeats"));
        }
        match &self.monthly {
            None => {}
            Some(_) if self.freq != Freq::Monthly => {
                return Err(bad("monthly options require a monthly repeat"));
            }
            Some(MonthlyBy::DayOfMonth(d)) if !(1..=31).contains(d) => {
                return Err(bad("day of month must be 1..=31"));
            }
            Some(MonthlyBy::NthWeekday { n, .. }) if !((1..=4).contains(n) || *n == -1) => {
                return Err(bad("nth weekday must be 1..=4 or -1 (last)"));
            }
            Some(_) => {}
        }
        if self.end == RepeatEnd::After(0) {
            return Err(bad("repeat count must be at least 1"));
        }
        Ok(())
    }

    /// The `iter` value Velvet stores: an RRULE without DTSTART. `UNTIL` is
    /// the UTC instant of 23:59:59 local on the end date in `tz`
    /// (`YYYYMMDDTHHMMSSZ`); `COUNT` is kept, as `iter_count` indexes into it.
    pub fn to_iter(&self, tz: Tz) -> String {
        let freq = match self.freq {
            Freq::Daily => "DAILY",
            Freq::Weekly => "WEEKLY",
            Freq::Monthly => "MONTHLY",
            Freq::Yearly => "YEARLY",
        };
        let mut s = format!("FREQ={freq};INTERVAL={}", self.interval);
        if !self.weekdays.is_empty() {
            let days: Vec<_> = self.weekdays.iter().map(|w| wd_code(*w)).collect();
            s.push_str(&format!(";BYDAY={}", days.join(",")));
        }
        match &self.monthly {
            // `BYMONTHDAY=31` alone leaves out the months without a 31st.
            Some(MonthlyBy::DayOfMonth(d)) if *d > 28 => {
                s.push_str(&format!(";BYMONTHDAY={};BYSETPOS=-1", days_up_to(*d)))
            }
            Some(MonthlyBy::DayOfMonth(d)) => s.push_str(&format!(";BYMONTHDAY={d}")),
            Some(MonthlyBy::NthWeekday { n, weekday }) => {
                s.push_str(&format!(";BYDAY={n}{}", wd_code(*weekday)))
            }
            None => {}
        }
        match &self.end {
            RepeatEnd::Never => {}
            RepeatEnd::On(d) => {
                let eod = d.and_time(NaiveTime::from_hms_opt(23, 59, 59).expect("valid time"));
                let until = tz
                    .from_local_datetime(&eod)
                    .latest()
                    .map_or(eod.and_utc(), |t| t.with_timezone(&Utc));
                s.push_str(&format!(";UNTIL={}", until.format("%Y%m%dT%H%M%SZ")));
            }
            RepeatEnd::After(n) => s.push_str(&format!(";COUNT={n}")),
        }
        s
    }

    /// The rule an `iter` value stands for, if Velvet can represent it: what
    /// `to_iter` writes, plus the older `UNTIL=YYYYMMDD` form. Shorthand such
    /// as `every monday`, or anything else `from_rrule` rejects, is `None`.
    pub fn from_iter(s: &str, tz: Tz) -> Option<RepeatRule> {
        let plain = without_leap_day(s);
        RepeatRule::from_rrule(plain.as_deref().unwrap_or(s), tz).ok()
    }

    /// Parses RRULE text, stored or foreign. `UNTIL` is exactly `YYYYMMDD`,
    /// `YYYYMMDDTHHMMSS` (both a local date) or `YYYYMMDDTHHMMSSZ`. A `Z` value
    /// is a UTC instant and becomes the local date in `tz`, except `T235959Z`,
    /// which older Velvet versions wrote as a local-date marker: that keeps its
    /// date. Parts must be unique.
    pub fn from_rrule(s: &str, tz: Tz) -> Result<RepeatRule> {
        let mut seen = HashSet::new();
        let mut freq = None;
        let mut interval = 1u32;
        let mut weekdays = vec![];
        let mut byday = None;
        let mut bymonthday = None;
        let mut bysetpos = None;
        let mut monthly = None;
        let mut end = RepeatEnd::Never;
        for part in s.split(';') {
            let (k, v) = part
                .split_once('=')
                .ok_or_else(|| bad(format!("malformed rrule part {part:?}")))?;
            if !seen.insert(k) {
                return Err(bad(format!("duplicate rrule part {k:?}")));
            }
            match k {
                "FREQ" => {
                    freq = Some(match v {
                        "DAILY" => Freq::Daily,
                        "WEEKLY" => Freq::Weekly,
                        "MONTHLY" => Freq::Monthly,
                        "YEARLY" => Freq::Yearly,
                        _ => return Err(bad(format!("unsupported FREQ {v:?}"))),
                    })
                }
                "INTERVAL" => interval = v.parse().map_err(|_| bad("bad INTERVAL"))?,
                "BYDAY" => byday = Some(v),
                "BYMONTHDAY" => bymonthday = Some(v),
                "BYSETPOS" => bysetpos = Some(v),
                "UNTIL" => end = RepeatEnd::On(parse_until(v, tz)?),
                "COUNT" => end = RepeatEnd::After(v.parse().map_err(|_| bad("bad COUNT"))?),
                "WKST" => {}
                _ => return Err(bad(format!("unsupported rrule key {k:?}"))),
            }
        }
        let freq = freq.ok_or_else(|| bad("missing FREQ"))?;
        if let Some(v) = byday {
            if freq == Freq::Monthly {
                // Single ordinal weekday, e.g. 2TU or -1FR.
                let split = v.len().saturating_sub(2);
                let (n, wd) = v
                    .get(..split)
                    .zip(v.get(split..))
                    .ok_or_else(|| bad("bad BYDAY"))?;
                let n: i8 = n.parse().map_err(|_| bad("bad BYDAY ordinal"))?;
                monthly = Some(MonthlyBy::NthWeekday {
                    n,
                    weekday: parse_wd(wd)?,
                });
            } else {
                weekdays = v.split(',').map(parse_wd).collect::<Result<_>>()?;
            }
        }
        match (bymonthday, bysetpos) {
            (None, None) => {}
            // Older Velvet versions wrote the 29th to the 31st like this too.
            (Some(v), None) => {
                monthly = Some(MonthlyBy::DayOfMonth(
                    v.parse().map_err(|_| bad("bad BYMONTHDAY"))?,
                ));
            }
            (v, _) => {
                let day = (29..=31).find(|d| v == Some(&days_up_to(*d)));
                let day = day.filter(|_| bysetpos == Some("-1") && byday.is_none());
                monthly = Some(MonthlyBy::DayOfMonth(
                    day.ok_or_else(|| bad("unsupported BYSETPOS"))?,
                ));
            }
        }
        let rule = RepeatRule {
            freq,
            interval,
            weekdays,
            monthly,
            end,
        };
        rule.validate()?;
        Ok(rule)
    }
}

/// `28,29,30,31` for 31. The last of these that a month has is the 31st, or the
/// month's last day.
fn days_up_to(day: u8) -> String {
    let days: Vec<_> = (28..=day).map(|d| d.to_string()).collect();
    days.join(",")
}

/// A rule for the 29th to the 31st as Velvet wrote it up to 0.19, which leaves
/// out the shorter months, as `to_iter` writes it now. `None` for any other
/// rule: one not written by Velvet may mean to leave them out.
pub(crate) fn with_last_day(iter: &str) -> Option<String> {
    let (start, rest) = iter.split_once(";BYMONTHDAY=")?;
    let interval = start.strip_prefix("FREQ=MONTHLY;INTERVAL=")?;
    let (day, end) = rest.split_at_checked(2)?;
    let day: u8 = day.parse().ok().filter(|d| (29..=31).contains(d))?;
    let by_velvet = interval.parse::<u32>().is_ok()
        && (end.is_empty() || end.starts_with(";UNTIL=") || end.starts_with(";COUNT="))
        && end.matches(';').count() <= 1;
    by_velvet.then(|| format!("{start};BYMONTHDAY={};BYSETPOS=-1{end}", days_up_to(day)))
}

/// What a yearly rule from 29 February has after its interval: the last day of
/// every February. Without it, the rule is for leap years only.
const LEAP_DAY: &str = ";BYMONTH=2;BYMONTHDAY=28,29;BYSETPOS=-1";

/// The interval and the end (`;UNTIL=`, `;COUNT=` or nothing) of a yearly rule
/// as Velvet writes it, and whether it has [`LEAP_DAY`].
fn yearly_parts(iter: &str) -> Option<(&str, &str, bool)> {
    let rest = iter.strip_prefix("FREQ=YEARLY;INTERVAL=")?;
    let (interval, rest) = rest.split_at(rest.find(';').unwrap_or(rest.len()));
    let end = rest.strip_prefix(LEAP_DAY);
    let (leap_day, end) = (end.is_some(), end.unwrap_or(rest));
    let by_velvet = interval.parse::<u32>().is_ok()
        && (end.is_empty() || end.starts_with(";UNTIL=") || end.starts_with(";COUNT="))
        && end.matches(';').count() <= 1;
    by_velvet.then_some((interval, end, leap_day))
}

fn without_leap_day(iter: &str) -> Option<String> {
    let (interval, end, leap_day) = yearly_parts(iter)?;
    leap_day.then(|| format!("FREQ=YEARLY;INTERVAL={interval}{end}"))
}

/// The yearly rule `iter` for a task on `day`, if it must change. From 29
/// February it has [`LEAP_DAY`], and keeps it (or takes it from `old`, the rule
/// it replaces) on 28 February of the other years. On any other day it has not.
pub(crate) fn fit_leap_day(iter: &str, old: Option<&str>, day: NaiveDate) -> Option<String> {
    let (interval, end, leap_day) = yearly_parts(iter)?;
    let had = leap_day || old.and_then(yearly_parts).is_some_and(|(.., l)| l);
    let last_of_february = day.month() == 2 && day.succ_opt().is_some_and(|d| d.month() == 3);
    let want = last_of_february && (day.day() == 29 || had);
    let part = if want { LEAP_DAY } else { "" };
    (want != leap_day).then(|| format!("FREQ=YEARLY;INTERVAL={interval}{part}{end}"))
}

/// See `RepeatRule::from_rrule`. Anything but the three exact shapes is rejected.
fn parse_until(v: &str, tz: Tz) -> Result<NaiveDate> {
    let err = || bad(format!("bad UNTIL {v:?}"));
    if v.len() == 8 {
        return NaiveDate::parse_from_str(v, "%Y%m%d").map_err(|_| err());
    }
    let (local, utc) = match v.strip_suffix('Z') {
        Some(rest) => (rest, true),
        None => (v, false),
    };
    if local.len() != 15 {
        return Err(err());
    }
    let dt = NaiveDateTime::parse_from_str(local, "%Y%m%dT%H%M%S").map_err(|_| err())?;
    // `T235959Z` is the legacy storage marker for "this local date".
    Ok(
        if utc && dt.time() != NaiveTime::from_hms_opt(23, 59, 59).expect("valid time") {
            dt.and_utc().with_timezone(&tz).date_naive()
        } else {
            dt.date()
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    const LA: Tz = chrono_tz::America::Los_Angeles;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    fn rule(freq: Freq) -> RepeatRule {
        RepeatRule {
            freq,
            interval: 1,
            weekdays: vec![],
            monthly: None,
            end: RepeatEnd::Never,
        }
    }

    fn weekly_mo_we() -> RepeatRule {
        RepeatRule {
            interval: 2,
            weekdays: vec![Weekday::Mon, Weekday::Wed],
            ..rule(Freq::Weekly)
        }
    }

    #[test]
    fn rrule_roundtrip_all_google_options() {
        let rules = vec![
            RepeatRule {
                interval: 3,
                ..rule(Freq::Daily)
            },
            weekly_mo_we(),
            RepeatRule {
                monthly: Some(MonthlyBy::DayOfMonth(28)),
                ..rule(Freq::Monthly)
            },
            RepeatRule {
                monthly: Some(MonthlyBy::DayOfMonth(29)),
                end: RepeatEnd::After(5),
                ..rule(Freq::Monthly)
            },
            RepeatRule {
                monthly: Some(MonthlyBy::DayOfMonth(31)),
                ..rule(Freq::Monthly)
            },
            RepeatRule {
                monthly: Some(MonthlyBy::NthWeekday {
                    n: 2,
                    weekday: Weekday::Tue,
                }),
                ..rule(Freq::Monthly)
            },
            RepeatRule {
                monthly: Some(MonthlyBy::NthWeekday {
                    n: -1,
                    weekday: Weekday::Fri,
                }),
                ..rule(Freq::Monthly)
            },
            rule(Freq::Yearly),
            RepeatRule {
                end: RepeatEnd::On(d(2026, 6, 30)),
                ..rule(Freq::Daily)
            },
            RepeatRule {
                end: RepeatEnd::After(5),
                ..rule(Freq::Daily)
            },
        ];
        for r in rules {
            let text = r.to_iter(LA);
            assert!(
                !text.contains("DTSTART") && !text.contains("WKST"),
                "{text}"
            );
            assert_eq!(RepeatRule::from_iter(&text, LA), Some(r), "{text}");
            // TaskChampion's own parser takes what Velvet writes.
            crate::iter::parse_iter(&text).unwrap_or_else(|e| panic!("{text}: {e:?}"));
        }
        assert_eq!(
            weekly_mo_we().to_iter(LA),
            "FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,WE"
        );
        assert_eq!(rule(Freq::Daily).to_iter(LA), "FREQ=DAILY;INTERVAL=1");
        let on_day = |n| RepeatRule {
            monthly: Some(MonthlyBy::DayOfMonth(n)),
            ..rule(Freq::Monthly)
        };
        assert_eq!(
            on_day(28).to_iter(LA),
            "FREQ=MONTHLY;INTERVAL=1;BYMONTHDAY=28"
        );
        assert_eq!(
            on_day(30).to_iter(LA),
            "FREQ=MONTHLY;INTERVAL=1;BYMONTHDAY=28,29,30;BYSETPOS=-1"
        );
        // As older versions wrote it.
        assert_eq!(
            RepeatRule::from_iter("FREQ=MONTHLY;INTERVAL=1;BYMONTHDAY=31", LA),
            Some(on_day(31))
        );
    }

    #[test]
    fn only_velvets_own_old_rules_get_the_last_day() {
        let new = |old: &str| with_last_day(old);
        for (day, end) in [
            (29, RepeatEnd::Never),
            (30, RepeatEnd::After(5)),
            (31, RepeatEnd::On(d(2027, 6, 30))),
        ] {
            let r = RepeatRule {
                interval: 2,
                monthly: Some(MonthlyBy::DayOfMonth(day)),
                end,
                ..rule(Freq::Monthly)
            };
            let now = r.to_iter(LA);
            let old = now.replace(
                &format!("{};BYSETPOS=-1", days_up_to(day)),
                &day.to_string(),
            );
            assert_ne!(old, now);
            assert_eq!(new(&old), Some(now.clone()), "{old}");
            assert_eq!(new(&now), None);
        }
        for other in [
            "FREQ=MONTHLY;INTERVAL=1;BYMONTHDAY=28",
            "FREQ=MONTHLY;INTERVAL=1;BYMONTHDAY=3",
            "FREQ=MONTHLY;INTERVAL=1;BYMONTHDAY=31,15",
            "FREQ=MONTHLY;INTERVAL=1;BYMONTHDAY=31;BYMONTH=1",
            "FREQ=MONTHLY;BYMONTHDAY=31",
            "FREQ=YEARLY;INTERVAL=1;BYMONTHDAY=31",
            "every 31st",
        ] {
            assert_eq!(new(other), None, "{other}");
        }
    }

    #[test]
    fn a_yearly_rule_fits_its_day() {
        for end in ["", ";COUNT=3", ";UNTIL=20400301T075959Z"] {
            let plain = format!("FREQ=YEARLY;INTERVAL=2{end}");
            let leap =
                format!("FREQ=YEARLY;INTERVAL=2;BYMONTH=2;BYMONTHDAY=28,29;BYSETPOS=-1{end}");
            let fit = |iter: &str, old, y, m, day| fit_leap_day(iter, old, d(y, m, day));
            assert_eq!(fit(&plain, None, 2028, 2, 29), Some(leap.clone()));
            assert_eq!(fit(&leap, None, 2028, 2, 29), None);
            // 28 February: only when the rule was for the 29th.
            assert_eq!(fit(&leap, None, 2029, 2, 28), None);
            assert_eq!(fit(&plain, None, 2029, 2, 28), None);
            assert_eq!(fit(&plain, Some(&leap), 2029, 2, 28), Some(leap.clone()));
            // In a leap year it is a day of its own.
            assert_eq!(fit(&leap, None, 2028, 2, 28), Some(plain.clone()));
            assert_eq!(fit(&leap, None, 2029, 6, 5), Some(plain.clone()));
            assert_eq!(fit(&plain, Some(&leap), 2029, 6, 5), None);
            // The apps see the same rule.
            assert!(RepeatRule::from_iter(&leap, LA).is_some());
            assert_eq!(
                RepeatRule::from_iter(&leap, LA),
                RepeatRule::from_iter(&plain, LA)
            );
        }
        for other in [
            "FREQ=YEARLY",
            "FREQ=YEARLY;INTERVAL=1;BYMONTH=2",
            "FREQ=YEARLY;INTERVAL=1;BYMONTH=2;BYMONTHDAY=28,29;BYSETPOS=-1;BYDAY=MO",
            "FREQ=YEARLY;INTERVAL=1;BYMONTH=2;BYMONTHDAY=-1",
            "FREQ=MONTHLY;INTERVAL=1",
            "yearly",
        ] {
            assert_eq!(fit_leap_day(other, None, d(2028, 2, 29)), None, "{other}");
        }
    }

    #[test]
    fn check_schedule_applies_the_save_rules() {
        let r = rule(Freq::Daily);
        let w = When::AllDay(d(2026, 3, 4));
        assert!(check_schedule(&r, Some(&w), None).is_ok());
        let msg = |res: Result<()>| match res {
            Err(VelvetError::InvalidInput(m)) => m,
            other => panic!("expected InvalidInput, got {other:?}"),
        };
        assert!(msg(check_schedule(&r, None, None)).contains("needs a date"));
        assert!(msg(check_schedule(&r, Some(&w), Some(d(2026, 3, 9)))).contains("deadline"));
        let bad_rule = RepeatRule {
            interval: 0,
            ..rule(Freq::Daily)
        };
        assert!(msg(check_schedule(&bad_rule, Some(&w), None)).contains("interval"));
    }

    #[test]
    fn validate_rejects() {
        let invalid = |r: RepeatRule| matches!(r.validate(), Err(VelvetError::InvalidInput(_)));
        assert!(invalid(RepeatRule {
            interval: 0,
            ..rule(Freq::Daily)
        }));
        assert!(invalid(RepeatRule {
            weekdays: vec![Weekday::Mon],
            ..rule(Freq::Daily)
        }));
        assert!(invalid(RepeatRule {
            monthly: Some(MonthlyBy::NthWeekday {
                n: 5,
                weekday: Weekday::Mon
            }),
            ..rule(Freq::Monthly)
        }));
        // Weekly with no weekdays is allowed (DTSTART weekday).
        assert!(rule(Freq::Weekly).validate().is_ok());
    }

    #[test]
    fn from_rrule_rejects_bad_input_and_ignores_order() {
        for text in [
            "FREQ=DAILY;BYMONTH=3",
            "FREQ=DAILY;INTERVAL",
            "INTERVAL=2",
            "FREQ=MONTHLY;BYDAY=5TU",
            "FREQ=MONTHLY;BYDAY=\u{e9}a",
            "FREQ=MONTHLY;BYDAY=\u{e9}",
            "BYDAY=\u{e9}a;FREQ=MONTHLY",
            "FREQ=MONTHLY;BYMONTHDAY=28,29,30,31",
            "FREQ=MONTHLY;BYMONTHDAY=28,29,30,31;BYSETPOS=1",
            "FREQ=MONTHLY;BYMONTHDAY=28;BYSETPOS=-1",
            "FREQ=MONTHLY;BYMONTHDAY=29,31;BYSETPOS=-1",
            "FREQ=MONTHLY;BYDAY=2TU;BYSETPOS=-1",
            "FREQ=MONTHLY;BYDAY=2TU;BYMONTHDAY=28,29;BYSETPOS=-1",
            "FREQ=MONTHLY;BYSETPOS=-1",
        ] {
            assert!(
                matches!(
                    RepeatRule::from_rrule(text, LA),
                    Err(VelvetError::InvalidInput(_))
                ),
                "{text}"
            );
        }
        let canonical = RepeatRule::from_rrule("FREQ=MONTHLY;BYDAY=2TU", LA).unwrap();
        assert_eq!(
            RepeatRule::from_rrule("BYDAY=2TU;FREQ=MONTHLY", LA).unwrap(),
            canonical
        );
        assert_eq!(
            RepeatRule::from_rrule("BYMONTHDAY=5;FREQ=MONTHLY", LA)
                .unwrap()
                .monthly,
            Some(MonthlyBy::DayOfMonth(5))
        );
        assert_eq!(
            RepeatRule::from_rrule("BYDAY=MO,WE;FREQ=WEEKLY", LA)
                .unwrap()
                .weekdays,
            vec![Weekday::Mon, Weekday::Wed]
        );
    }

    fn malformed(text: &str) -> bool {
        matches!(
            RepeatRule::from_rrule(text, LA),
            Err(VelvetError::InvalidInput(_))
        )
    }

    #[test]
    fn rrule_duplicate_part_rejected() {
        assert!(malformed("FREQ=DAILY;FREQ=WEEKLY"));
        assert!(malformed("FREQ=DAILY;INTERVAL=2;INTERVAL=3"));
        assert!(malformed("FREQ=DAILY;WKST=MO;WKST=SU"));
    }

    #[test]
    fn rrule_until_trailing_garbage_rejected() {
        assert!(malformed("FREQ=DAILY;UNTIL=20270101xyz"));
        assert!(malformed("FREQ=DAILY;UNTIL=20270101T"));
        assert!(malformed("FREQ=DAILY;UNTIL=20270101T235959ZZ"));
        assert!(malformed("FREQ=DAILY;UNTIL=20270101T2359"));
        for ok in [
            "FREQ=DAILY;UNTIL=20270101",
            "FREQ=DAILY;UNTIL=20270101T000000",
            "FREQ=DAILY;UNTIL=20270101T235959Z",
        ] {
            assert_eq!(
                RepeatRule::from_rrule(ok, LA).unwrap().end,
                RepeatEnd::On(d(2027, 1, 1)),
                "{ok}"
            );
        }
    }

    #[test]
    fn rrule_utc_until_converted_to_local() {
        let parse = |text: &str, tz: Tz| RepeatRule::from_rrule(text, tz).unwrap();
        let la = parse("FREQ=DAILY;UNTIL=20270102T050000Z", LA);
        assert_eq!(la.end, RepeatEnd::On(d(2027, 1, 1)));
        let nz = chrono_tz::Pacific::Auckland;
        let au = parse("FREQ=DAILY;UNTIL=20270101T120000Z", nz);
        assert_eq!(au.end, RepeatEnd::On(d(2027, 1, 2)));
        // Local (no Z) UNTIL values are taken as the date.
        let local = parse("FREQ=DAILY;UNTIL=20270101T230000", nz);
        assert_eq!(local.end, RepeatEnd::On(d(2027, 1, 1)));
    }

    #[test]
    fn to_iter_until_is_utc_end_of_day() {
        let ny = chrono_tz::America::New_York;
        let r = RepeatRule {
            end: RepeatEnd::On(d(2027, 1, 31)),
            ..rule(Freq::Daily)
        };
        assert_eq!(
            r.to_iter(ny),
            "FREQ=DAILY;INTERVAL=1;UNTIL=20270201T045959Z"
        );
        let nz = chrono_tz::Pacific::Auckland;
        for tz in [ny, LA, nz] {
            assert_eq!(RepeatRule::from_iter(&r.to_iter(tz), tz), Some(r.clone()));
            // The older plain-date form still reads.
            let plain = "FREQ=DAILY;INTERVAL=1;UNTIL=20270131";
            assert_eq!(RepeatRule::from_iter(plain, tz), Some(r.clone()));
        }
    }

    #[test]
    fn from_iter_is_none_for_shorthand() {
        assert_eq!(RepeatRule::from_iter("every monday", LA), None);
        assert_eq!(RepeatRule::from_iter("P1D", LA), None);
        assert_eq!(RepeatRule::from_iter("", LA), None);
    }
}
