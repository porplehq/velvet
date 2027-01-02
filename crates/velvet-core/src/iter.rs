//! Repeats for iterative tasks: parse an `iter` value and find the next
//! occurrence, in a caller-supplied time zone.
//!
//! Ported from TaskChampion 3.2.0 (https://github.com/GothenburgBitFactory/taskchampion,
//! MIT license, (c) Dustin J. Mitchell and contributors): `src/task/iter.rs`
//! (`str2rrule`, here `parse_iter`, the Taskwarrior shorthand and ISO-8601 parsing,
//! `selects_within_period`, `without_count`) and the
//! `fixed` / `fixed+` / `chained` next-date logic of `Task::set_iterative_completed`
//! and `spawn_successor` in `src/task/task.rs`. TaskChampion computes in
//! `local_tz()` (UTC on wasm, the process's zone elsewhere); here the zone is a
//! parameter, so every platform gives the same answer. Behaviour is otherwise
//! the same, but for a bug in `without_count`; `tests/iter_parity.rs` checks that against TaskChampion itself.

use crate::error::{Result, VelvetError as Error};
use chrono::{DateTime, Datelike, Duration, NaiveDate, NaiveDateTime, TimeZone, Utc};
use rrule::{Frequency, NWeekday, RRule, RRuleSet, Tz, Unvalidated, Weekday};
use std::str::FromStr;

/// The iteration type of a task.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum IterType {
    Fixed,
    FixedPlus,
    Chained,
}

impl IterType {
    /// Accepts `fixed|fx|fixed+|f+|fp|chained|ch`.
    pub fn parse(s: &str) -> Option<IterType> {
        match s {
            "fixed" | "fx" => Some(IterType::Fixed),
            "fixed+" | "f+" | "fp" => Some(IterType::FixedPlus),
            "chained" | "ch" => Some(IterType::Chained),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            IterType::Fixed => "fixed",
            IterType::FixedPlus => "fixed+",
            IterType::Chained => "chained",
        }
    }
}

/// The value of the rule's `BYDAY`.
fn by_day(rule: &RRule<Unvalidated>) -> String {
    let days = rule.get_by_weekday().iter().map(|day| match day {
        NWeekday::Nth(n, d) => format!("{n}{}", NWeekday::Every(*d)),
        every => every.to_string(),
    });
    days.collect::<Vec<_>>().join(",")
}

enum DayKind {
    Weekday,
    Weekend,
}

/// Whether a rule carries a BY* part to select inside its own period
pub fn selects_within_period(rule: &RRule<Unvalidated>) -> bool {
    !rule.get_by_set_pos().is_empty()
        || !rule.get_by_month().is_empty()
        || !rule.get_by_month_day().is_empty()
        || !rule.get_by_year_day().is_empty()
        || !rule.get_by_week_no().is_empty()
        || !rule.get_by_weekday().is_empty()
        || !rule.get_by_hour().is_empty()
        || !rule.get_by_minute().is_empty()
        || !rule.get_by_second().is_empty()
}

/// A copy of `rule` with any `COUNT` removed. Unlike TaskChampion's, it keeps
/// "the first Thursday": rrule writes `1TH` as `TH`, every Thursday.
pub fn without_count(rule: &RRule<Unvalidated>) -> Result<RRule<Unvalidated>> {
    if rule.get_count().is_none() {
        return Ok(rule.clone());
    }
    let stripped = rule
        .to_string()
        .split(';')
        .filter(|part| !part.starts_with("COUNT="))
        .map(|part| match part.starts_with("BYDAY=") {
            true => format!("BYDAY={}", by_day(rule)),
            false => part.to_string(),
        })
        .collect::<Vec<_>>()
        .join(";");
    RRule::<Unvalidated>::from_str(&stripped).map_err(|e| {
        Error::InvalidInput(format!(
            "Could not rebuild rule {stripped:?} without its COUNT: {e}"
        ))
    })
}

/// Converts an iteration description string to a RRule.
///
/// String format check order:
/// 1. Direct RRULE
/// 2. TaskWarrior-style shorthand
/// 3. ISO-8601 duration
/// 4. Natural language via `text2rrule`.
pub fn parse_iter(value: &str) -> Result<RRule<Unvalidated>> {
    if let Ok(rule) = RRule::<Unvalidated>::from_str(value) {
        return Ok(rule);
    }
    if let Ok(rule) = tw_shorthand_to_rrule(value) {
        return Ok(rule);
    }
    if let Ok(rule) = iso8601_to_rrule(value) {
        return Ok(rule);
    }
    if let Ok(rule) = text2rrule::text2rrule(value)
        && let Ok(rule) = RRule::<Unvalidated>::from_str(&rule)
    {
        return Ok(rule);
    }
    Err(Error::InvalidInput(format!(
        "Could not parse iteration value {value:?}"
    )))
}

/// Parse a TaskWarrior-style shorthand iteration string into a RRule.
fn tw_shorthand_to_rrule(value: &str) -> Result<RRule<Unvalidated>> {
    // Most TW iteration strings are of the form:
    // nPP where n is the interval number and PP is the period.
    // e.g. 3wks -> every three weeks.
    // If n is missing, it is assumed to be 1.
    // Steps:
    // 1) Normalize string (2 WeEKs -> 2weeks)
    // 2) Look for interval number (2week -> (2, week), mo -> (1, mo))
    // 3) Parse the period into a frequency and an interval multiplier
    //    (wk -> (Weekly, 1), qtr -> (Monthly, 3))
    // 4) Generate RRule ( (2, week) -> FREQ=WEEKLY;INTERVAL=2)

    // Normalize. Internal whitespace is dropped so "3 wks" and "3wks" are equivalent.
    let value: String = value
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| c.to_ascii_lowercase())
        .collect();

    // Split into interval and period.
    let num_str: String = value.chars().take_while(|c| c.is_ascii_digit()).collect();
    // An empty number means "1" (e.g. "week" -> every 1 week). A non-empty number
    // that doesn't fit in a u16 is an error.
    let interval = if num_str.is_empty() {
        1
    } else {
        num_str.parse::<u16>().map_err(|e| {
            Error::InvalidInput(format!("Could not parse interval {num_str:?}: {e}"))
        })?
    };
    let period = &value[num_str.len()..];

    // Parse the period into a frequency plus a multiplier on the interval, since
    // some periods are a multiple of their frequency - a fortnight is two weeks,
    // a quarter is three months, and so on.
    let mut day_kind: Option<DayKind> = None;
    let (freq, multiplier) = match period {
        "s" | "se" | "sec" | "secs" | "second" | "seconds" | "secondly" => (Frequency::Secondly, 1),
        "mi" | "min" | "mins" | "minute" | "minutes" | "minutely" => (Frequency::Minutely, 1),
        "h" | "hr" | "hrs" | "hour" | "hours" | "hourly" => (Frequency::Hourly, 1),
        "d" | "day" | "days" | "daily" => (Frequency::Daily, 1),
        "w" | "wk" | "wks" | "week" | "weeks" | "weekly" | "wkly" => (Frequency::Weekly, 1),
        "wkd" | "weekday" | "weekdays" | "weekdaily" => {
            day_kind = Some(DayKind::Weekday);
            (Frequency::Weekly, 1)
        }
        "wknd" | "weekend" | "weekends" | "weekendly" => {
            day_kind = Some(DayKind::Weekend);
            (Frequency::Weekly, 1)
        }
        "fortnight" | "fortnightly" | "sennight" | "biweekly" => (Frequency::Weekly, 2),
        "m" | "mo" | "mth" | "mths" | "mnths" | "month" | "months" | "monthly" => {
            (Frequency::Monthly, 1)
        }
        "bimonthly" => (Frequency::Monthly, 2),
        "q" | "qtr" | "qtrs" | "qrtr" | "qrtrs" | "quarter" | "quarters" | "quarterly" => {
            (Frequency::Monthly, 3)
        }
        "semiannual" => (Frequency::Monthly, 6),
        "y" | "yr" | "yrs" | "year" | "years" | "yearly" | "annual" => (Frequency::Yearly, 1),
        "biannual" | "biannually" | "biyearly" | "biyear" => (Frequency::Yearly, 2),
        _ => {
            return Err(Error::InvalidInput(format!(
                "Could not parse period {}.",
                period
            )));
        }
    };

    let interval = interval
        .checked_mul(multiplier)
        .ok_or_else(|| Error::InvalidInput(format!("Interval {interval} {period} is too large")))?;

    // Generate the RRule.
    let rule = RRule::new(freq).interval(interval);
    let rule = match day_kind {
        None => rule,
        Some(DayKind::Weekday) => rule.by_weekday(vec![
            NWeekday::Every(Weekday::Mon),
            NWeekday::Every(Weekday::Tue),
            NWeekday::Every(Weekday::Wed),
            NWeekday::Every(Weekday::Thu),
            NWeekday::Every(Weekday::Fri),
        ]),
        Some(DayKind::Weekend) => rule.by_weekday(vec![
            NWeekday::Every(Weekday::Sat),
            NWeekday::Every(Weekday::Sun),
        ]),
    };
    Ok(rule)
}

fn iso8601_components(part: &str, designators: [char; 3]) -> Result<[u32; 3]> {
    let mut values = [0; 3];
    let mut next = 0;
    let mut digits = String::new();
    for c in part.chars() {
        if c.is_ascii_digit() {
            digits.push(c);
            continue;
        }
        let offset = designators[next..]
            .iter()
            .position(|d| *d == c)
            .ok_or_else(|| {
                Error::InvalidInput(format!("Unexpected {c:?} in ISO-8601 duration."))
            })?;
        values[next + offset] = digits
            .parse::<u32>()
            .map_err(|e| Error::InvalidInput(format!("Could not parse value before {c:?}: {e}")))?;
        next += offset + 1;
        digits.clear();
    }
    if !digits.is_empty() {
        return Err(Error::InvalidInput(format!(
            "Value {digits:?} in ISO-8601 duration has no unit."
        )));
    }
    Ok(values)
}

/// Parse an ISO-8601 duration (`PnW` or `P[nY][nM][nD][T[nH][nM][nS]]`) into a
/// RRule.
fn iso8601_to_rrule(value: &str) -> Result<RRule<Unvalidated>> {
    let value = value.trim().to_ascii_uppercase();
    let body = value
        .strip_prefix('P')
        .ok_or_else(|| Error::InvalidInput(format!("{value:?} is not an ISO-8601 duration.")))?;

    let (freq, interval) = if let Some(weeks) = body.strip_suffix('W') {
        // ISO-8601 doesn't allow weeks be combined with anything else, so if
        // there is left over here the parse fails.
        let weeks: u64 = weeks
            .parse()
            .map_err(|e| Error::InvalidInput(format!("Could not parse weeks in {value:?}: {e}")))?;
        if weeks == 0 {
            return Err(Error::InvalidInput(format!("Duration {value:?} is zero.")));
        }
        (Frequency::Weekly, weeks)
    } else {
        let (date, time) = body.split_once('T').unwrap_or((body, ""));
        let [years, months, days] = iso8601_components(date, ['Y', 'M', 'D'])?;
        let [hours, minutes, seconds] = iso8601_components(time, ['H', 'M', 'S'])?;

        // Reduce each kind to its smallest unit
        let months = u64::from(years) * 12 + u64::from(months);
        let seconds = u64::from(days) * 86400
            + u64::from(hours) * 3600
            + u64::from(minutes) * 60
            + u64::from(seconds);

        // Use the largest unit that divides the duration evenly
        match (months, seconds) {
            (0, 0) => return Err(Error::InvalidInput(format!("Duration {value:?} is zero."))),
            (_, 0) if months % 12 == 0 => (Frequency::Yearly, months / 12),
            (_, 0) => (Frequency::Monthly, months),
            (0, _) if seconds % 86400 == 0 => (Frequency::Daily, seconds / 86400),
            (0, _) if seconds % 3600 == 0 => (Frequency::Hourly, seconds / 3600),
            (0, _) if seconds % 60 == 0 => (Frequency::Minutely, seconds / 60),
            (0, _) => (Frequency::Secondly, seconds),
            _ => {
                return Err(Error::InvalidInput(format!(
                    "Duration {value:?} mixes months or years with smaller units, \
                     which has no repetition equivalent."
                )));
            }
        }
    };

    let interval = u16::try_from(interval)
        .map_err(|_| Error::InvalidInput(format!("Duration {value:?} is too large.")))?;
    Ok(RRule::new(freq).interval(interval))
}

/// The first occurrence of `schedule` (a rule with no COUNT) strictly after
/// `cutoff`, with the set anchored at `anchor`. `None` when `UNTIL` is before
/// the anchor (an exhausted series, not an error) or nothing follows.
fn first_after(
    schedule: &RRule<Unvalidated>,
    anchor: DateTime<Tz>,
    cutoff: DateTime<Tz>,
) -> Result<Option<DateTime<Utc>>> {
    Ok(find_occurrence(schedule, anchor, |d| *d > cutoff)?.map(|d| d.to_utc()))
}

/// Whether the rule counts in days or more.
fn counts_days(rule: &RRule<Unvalidated>) -> bool {
    matches!(
        rule.get_freq(),
        Frequency::Daily | Frequency::Weekly | Frequency::Monthly | Frequency::Yearly
    )
}

/// The first occurrence of `schedule` (a rule with no COUNT) that `pick`
/// takes, with the set anchored at `anchor`.
///
/// rrule leaves out a day whose midnight does not exist, or exists twice: the
/// clocks change at midnight in some zones. So the days are worked out on the
/// wall clock, as if it were UTC. Not for a rule with times of its own
/// (`BYHOUR`), which Velvet doesn't make: there can be several a day.
fn find_occurrence(
    schedule: &RRule<Unvalidated>,
    anchor: DateTime<Tz>,
    mut pick: impl FnMut(&DateTime<Tz>) -> bool,
) -> Result<Option<DateTime<Tz>>> {
    let Some(set) = anchored_set(schedule, anchor)? else {
        return Ok(None);
    };
    let own_times = !schedule.get_by_hour().is_empty()
        || !schedule.get_by_minute().is_empty()
        || !schedule.get_by_second().is_empty();
    if own_times || !counts_days(schedule) {
        // Filter the iterator directly: rrule's `after()` is inclusive despite its
        // docs, and `limit()` keeps rrule's iteration guard armed.
        let set = set.limit();
        return Ok((&set).into_iter().find(|d| pick(d)));
    }
    let tz = anchor.timezone();
    let wall = |t: DateTime<Tz>| Tz::UTC.from_utc_datetime(&t.with_timezone(&tz).naive_local());
    let until = schedule.get_until().copied();
    let mut rule = schedule.clone();
    if let Some(until) = until {
        // Only so that it ends: `UNTIL` itself is an instant, compared below.
        rule = rule.until(wall(until) + Duration::days(1));
    }
    let Some(set) = anchored_set(&rule, wall(anchor))? else {
        return Ok(None);
    };
    let set = set.limit();
    Ok((&set)
        .into_iter()
        .filter_map(|d| instant(d.naive_utc(), tz))
        .take_while(|d| until.is_none_or(|until| *d <= until))
        .find(|d| pick(d)))
}

/// The instant of a wall-clock time, the earlier one of two. One that does not
/// exist is a day after the same time the day before: 02:30 becomes 03:30, as
/// rrule has it.
fn instant(wall: NaiveDateTime, tz: Tz) -> Option<DateTime<Tz>> {
    let day = Duration::days(1);
    let at = |wall: NaiveDateTime| tz.from_local_datetime(&wall).earliest();
    at(wall).or_else(|| Some(at(wall - day)? + day))
}

fn anchored_set(schedule: &RRule<Unvalidated>, anchor: DateTime<Tz>) -> Result<Option<RRuleSet>> {
    match schedule.clone().validate(anchor) {
        Ok(rule) => Ok(Some(RRuleSet::new(anchor).rrule(rule))),
        Err(rrule::RRuleError::ValidationError(rrule::ValidationError::UntilBeforeStart {
            ..
        })) => Ok(None),
        Err(e) => Err(Error::InvalidInput(format!(
            "stored iter is not valid for this task's dates ({e})"
        ))),
    }
}

/// The next occurrence of a repeating task's anchor date (its first of `due`,
/// `scheduled`, `wait`), computed in `tz`.
///
/// - `Fixed`: the first occurrence strictly after `anchor`.
/// - `FixedPlus`: strictly after `max(now, anchor)`; skips missed occurrences
///   but still advances when completed early.
/// - `Chained`: after `now`; with a rule that has no BY* part, the next
///   period (day, ISO week, month, year) rather than a later time today.
///
/// `iter_count` is the completed instance's 1-based position in the series.
/// Returns `None` when the series has ended: `COUNT` reached, `UNTIL` passed,
/// or the rule has no later occurrence.
pub fn next_anchor(
    iter: &str,
    iter_type: IterType,
    anchor: DateTime<Utc>,
    now: DateTime<Utc>,
    iter_count: u32,
    tz: chrono_tz::Tz,
) -> Result<Option<DateTime<Utc>>> {
    let tz = Tz::Tz(tz);
    let unvalidated = parse_iter(iter)?;
    let schedule = without_count(&unvalidated)?;
    let anchor_old = anchor.with_timezone(&tz);
    let now_local = now.with_timezone(&tz);
    let next = match iter_type {
        IterType::Fixed => first_after(&schedule, anchor_old, anchor_old)?,
        IterType::FixedPlus => {
            let cutoff = std::cmp::max(now_local, anchor_old);
            first_after(&schedule, anchor_old, cutoff)?
        }
        IterType::Chained => {
            // Chained schedules the next occurrence after the completion
            // time. Anchoring at "now" makes now itself the first
            // occurrence, so it has to be skipped.
            let freq = unvalidated.get_freq();
            let period = |dt: &DateTime<Tz>| -> Option<(i32, u32)> {
                match freq {
                    Frequency::Daily => Some((dt.year(), dt.ordinal())),
                    Frequency::Weekly => {
                        let w = dt.iso_week();
                        Some((w.year(), w.week()))
                    }
                    Frequency::Monthly => Some((dt.year(), dt.month())),
                    Frequency::Yearly => Some((dt.year(), 0)),
                    _ => None,
                }
            };
            let now_period = if selects_within_period(&unvalidated) {
                None
            } else {
                period(&now_local)
            };
            find_occurrence(&schedule, now_local, |d| match now_period {
                Some(np) => period(d) != Some(np),
                None => *d > now_local,
            })?
            .map(|d| d.to_utc())
        }
    };
    // Spawn only if the series has not reached its COUNT length.
    let within_count = unvalidated
        .get_count()
        .is_none_or(|c| iter_count.saturating_add(1) <= c);
    Ok(if within_count { next } else { None })
}

/// Calls `f` with the local day of every occurrence after `anchor`'s own day,
/// in order, up to the day `last`. None when the series is at its `COUNT`
/// (`iter_count` is the 1-based position of the one at `anchor`), and none for
/// a rule that repeats within a day.
pub fn each_later_day(
    iter: &str,
    anchor: DateTime<Utc>,
    iter_count: u32,
    last: NaiveDate,
    tz: chrono_tz::Tz,
    mut f: impl FnMut(NaiveDate),
) -> Result<()> {
    let rule = parse_iter(iter)?;
    if !counts_days(&rule) || rule.get_count().is_some_and(|c| iter_count >= c) {
        return Ok(());
    }
    let anchor = anchor.with_timezone(&Tz::Tz(tz));
    find_occurrence(&without_count(&rule)?, anchor, |d| {
        let day = d.date_naive();
        if day > anchor.date_naive() && day <= last {
            f(day);
        }
        day > last
    })?;
    Ok(())
}

/// `date` moved by whole days in `tz`, keeping its local time of day.
pub fn shift_days(date: DateTime<Utc>, days: i64, tz: chrono_tz::Tz) -> DateTime<Utc> {
    let by = chrono::Duration::days(days);
    match tz.from_local_datetime(&(date.with_timezone(&tz).naive_local() + by)) {
        chrono::LocalResult::Single(t) => t.with_timezone(&Utc),
        chrono::LocalResult::Ambiguous(earliest, _) => earliest.with_timezone(&Utc),
        chrono::LocalResult::None => date + by,
    }
}

/// Move `date` by the same wall-clock delta as the anchor moved
/// (`anchor_old` to `next_anchor`), in `tz`, keeping its local time of day
/// across DST changes. A local time that does not exist (spring forward) falls
/// back to the raw UTC delta; an ambiguous one takes the earlier instant.
pub fn shift_date(
    date: DateTime<Utc>,
    anchor_old: DateTime<Utc>,
    next_anchor: DateTime<Utc>,
    tz: chrono_tz::Tz,
) -> DateTime<Utc> {
    let naive_delta =
        next_anchor.with_timezone(&tz).naive_local() - anchor_old.with_timezone(&tz).naive_local();
    let raw_delta = next_anchor - anchor_old;
    let naive = date.with_timezone(&tz).naive_local() + naive_delta;
    match tz.from_local_datetime(&naive) {
        chrono::LocalResult::Single(t) => t.with_timezone(&Utc),
        chrono::LocalResult::Ambiguous(earliest, _) => earliest.with_timezone(&Utc),
        chrono::LocalResult::None => date + raw_delta,
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use rrule::Validated;

    /// rrule writes `1TH` as `TH`, which is every Thursday.
    #[test]
    fn first_weekday_of_the_month_with_a_count() {
        let tz = chrono_tz::UTC;
        let day = |y, m, d| Utc.with_ymd_and_hms(y, m, d, 0, 0, 0).unwrap();
        for (iter, next) in [
            ("FREQ=MONTHLY;BYDAY=1TH;COUNT=3", day(2027, 1, 7)),
            ("FREQ=MONTHLY;BYDAY=1TH,3TH;COUNT=3", day(2026, 12, 17)),
            ("FREQ=MONTHLY;BYDAY=-1TH;COUNT=3", day(2026, 12, 31)),
            ("FREQ=WEEKLY;BYDAY=TH;COUNT=3", day(2026, 12, 10)),
        ] {
            let anchor = day(2026, 12, 3);
            let got = next_anchor(iter, IterType::FixedPlus, anchor, anchor, 1, tz).unwrap();
            assert_eq!(got, Some(next), "{iter}");
            let mut first = None;
            let last = day(2027, 3, 1).date_naive();
            each_later_day(iter, anchor, 1, last, tz, |d| {
                first.get_or_insert(d);
            })
            .unwrap();
            assert_eq!(first, Some(next.date_naive()), "{iter}");
        }
    }

    /// `UNTIL` is an instant: 01:30 comes twice on 1 November in New York, and
    /// 01:15 the second time is after the first 01:30. A time that is skipped
    /// moves by as much as the clocks do, half an hour on Lord Howe.
    #[test]
    fn until_and_skipped_times_at_a_clock_change() {
        use chrono_tz::{America::New_York, Australia::Lord_Howe};
        for (tz, iter, anchor, next) in [
            (
                New_York,
                "FREQ=DAILY;UNTIL=20261101T061500Z",
                "2026-10-31T05:30:00Z",
                "2026-11-01T05:30:00Z",
            ),
            (
                Lord_Howe,
                "FREQ=DAILY",
                "2026-10-02T15:45:00Z",
                "2026-10-03T15:45:00Z",
            ),
        ] {
            let at = |s: &str| s.parse::<DateTime<Utc>>().unwrap();
            let got = next_anchor(iter, IterType::Fixed, at(anchor), at(anchor), 1, tz);
            assert_eq!(got.unwrap(), Some(at(next)), "{tz}");
        }
    }

    /// Validate an rrule string input and return its validated form.
    fn validate_rrule(input: &str) -> RRule<Validated> {
        let dt_start = chrono::Utc::now().with_timezone(&Tz::UTC);
        let rule = parse_iter(input).unwrap();
        rule.validate(dt_start).unwrap()
    }

    #[test]
    fn basic_daily() {
        let rule = validate_rrule("daily");
        assert_eq!(rule.get_freq(), Frequency::Daily);
        assert_eq!(rule.get_interval(), 1);
    }

    #[test]
    fn basic_weekly() {
        let rule = validate_rrule("weekly");
        assert_eq!(rule.get_freq(), Frequency::Weekly);
        assert_eq!(rule.get_interval(), 1);
    }

    #[test]
    fn basic_monthly() {
        let rule = validate_rrule("month");
        assert_eq!(rule.get_freq(), Frequency::Monthly);
        assert_eq!(rule.get_interval(), 1);
    }

    #[test]
    fn basic_yearly() {
        let rule = validate_rrule("year");
        assert_eq!(rule.get_freq(), Frequency::Yearly);
        assert_eq!(rule.get_interval(), 1);
    }

    #[test]
    fn interval_prefix() {
        let rule = validate_rrule("3wk");
        assert_eq!(rule.get_freq(), Frequency::Weekly);
        assert_eq!(rule.get_interval(), 3);
    }

    #[test]
    fn special_fortnight() {
        let rule = validate_rrule("fortnight");
        assert_eq!(rule.get_freq(), Frequency::Weekly);
        assert_eq!(rule.get_interval(), 2);
    }

    #[test]
    fn special_biweekly() {
        let rule = validate_rrule("biweekly");
        assert_eq!(rule.get_freq(), Frequency::Weekly);
        assert_eq!(rule.get_interval(), 2);
    }

    #[test]
    fn special_semiannual() {
        let rule = validate_rrule("semiannual");
        assert_eq!(rule.get_freq(), Frequency::Monthly);
        assert_eq!(rule.get_interval(), 6);
    }

    #[test]
    fn special_biannual() {
        let rule = validate_rrule("biannual");
        assert_eq!(rule.get_freq(), Frequency::Yearly);
        assert_eq!(rule.get_interval(), 2);
    }

    #[test]
    fn quarter_single() {
        let rule = validate_rrule("qtr");
        assert_eq!(rule.get_freq(), Frequency::Monthly);
        assert_eq!(rule.get_interval(), 3);
    }

    #[test]
    fn quarter_interval() {
        let rule = validate_rrule("3qtrs");
        assert_eq!(rule.get_freq(), Frequency::Monthly);
        assert_eq!(rule.get_interval(), 9);
    }

    #[test]
    fn weekday() {
        let rule = validate_rrule("weekdays");
        assert_eq!(rule.get_freq(), Frequency::Weekly);
        assert_eq!(rule.get_interval(), 1);
        let days = rule.get_by_weekday();
        assert!(days.contains(&NWeekday::Every(Weekday::Mon)));
        assert!(days.contains(&NWeekday::Every(Weekday::Tue)));
        assert!(days.contains(&NWeekday::Every(Weekday::Wed)));
        assert!(days.contains(&NWeekday::Every(Weekday::Thu)));
        assert!(days.contains(&NWeekday::Every(Weekday::Fri)));
        assert!(!days.contains(&NWeekday::Every(Weekday::Sat)));
        assert!(!days.contains(&NWeekday::Every(Weekday::Sun)));
    }

    #[test]
    fn weekday_interval_counts_weeks() {
        // An interval on "weekdays" counts weeks, so "2weekdays" is every other
        // week's weekdays.
        let rule = parse_iter("2weekdays").unwrap();
        assert_eq!(
            rule.to_string(),
            "FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,TU,WE,TH,FR"
        );
    }

    #[test]
    fn weekend() {
        let rule = validate_rrule("weekend");
        assert_eq!(rule.get_freq(), Frequency::Weekly);
        assert_eq!(rule.get_interval(), 1);
        let days = rule.get_by_weekday();
        assert!(!days.contains(&NWeekday::Every(Weekday::Mon)));
        assert!(!days.contains(&NWeekday::Every(Weekday::Tue)));
        assert!(!days.contains(&NWeekday::Every(Weekday::Wed)));
        assert!(!days.contains(&NWeekday::Every(Weekday::Thu)));
        assert!(!days.contains(&NWeekday::Every(Weekday::Fri)));
        assert!(days.contains(&NWeekday::Every(Weekday::Sat)));
        assert!(days.contains(&NWeekday::Every(Weekday::Sun)));
    }

    #[test]
    fn case_insensitive() {
        let rule = validate_rrule("DAily");
        assert_eq!(rule.get_freq(), Frequency::Daily);
        assert_eq!(rule.get_interval(), 1);
        let rule = validate_rrule("3wK");
        assert_eq!(rule.get_freq(), Frequency::Weekly);
        assert_eq!(rule.get_interval(), 3);
    }

    #[test]
    fn trim_whitespace() {
        let rule = validate_rrule("  daily  ");
        assert_eq!(rule.get_freq(), Frequency::Daily);
        assert_eq!(rule.get_interval(), 1);
    }

    #[test]
    fn invalid_period() {
        let result = parse_iter("3blarg");
        assert!(matches!(result, Err(Error::InvalidInput(_))));
    }

    #[test]
    fn empty_period() {
        let result = parse_iter("");
        assert!(matches!(result, Err(Error::InvalidInput(_))));
    }

    #[test]
    fn interval_overflow() {
        // An interval that doesn't fit in a u16 must be an error, not a silent
        // fall back to interval 1.
        let result = parse_iter("100000week");
        assert!(matches!(result, Err(Error::InvalidInput(_))));
    }

    #[test]
    fn quarter_interval_overflow() {
        let result = parse_iter("60000qtr");
        assert!(matches!(result, Err(Error::InvalidInput(_))));
    }

    #[test]
    fn raw_rrule() {
        let rule = parse_iter("FREQ=WEEKLY;INTERVAL=2;BYDAY=FR").unwrap();
        assert_eq!(rule.get_freq(), Frequency::Weekly);
        assert_eq!(rule.get_interval(), 2);
        assert!(
            rule.get_by_weekday()
                .contains(&NWeekday::Every(Weekday::Fri))
        );
    }

    #[test]
    fn text2rrule_every_other_friday() {
        // "every two weeks on friday" is handled by the text2rrule fallback,
        // not the TW shorthand parser.
        let rule = validate_rrule("every two weeks on friday");
        assert_eq!(rule.get_freq(), Frequency::Weekly);
        assert_eq!(rule.get_interval(), 2);
        assert!(
            rule.get_by_weekday()
                .contains(&NWeekday::Every(Weekday::Fri))
        );
    }

    #[test]
    fn text2rrule_every_mon_wed_thur() {
        let rule = validate_rrule("every mon, wed, and thur");
        assert_eq!(rule.get_freq(), Frequency::Weekly);
        assert!(
            rule.get_by_weekday()
                .contains(&NWeekday::Every(Weekday::Mon))
        );
        assert!(
            rule.get_by_weekday()
                .contains(&NWeekday::Every(Weekday::Wed))
        );
        assert!(
            rule.get_by_weekday()
                .contains(&NWeekday::Every(Weekday::Thu))
        );
    }

    #[test]
    fn iter_type_from_str() {
        assert_eq!(IterType::parse("fixed").unwrap(), IterType::Fixed);
        assert_eq!(IterType::parse("fx").unwrap(), IterType::Fixed);
        assert_eq!(IterType::parse("fixed+").unwrap(), IterType::FixedPlus);
        assert_eq!(IterType::parse("f+").unwrap(), IterType::FixedPlus);
        assert_eq!(IterType::parse("fp").unwrap(), IterType::FixedPlus);
        assert_eq!(IterType::parse("chained").unwrap(), IterType::Chained);
        assert_eq!(IterType::parse("ch").unwrap(), IterType::Chained);
    }

    /// Assert that every string in `cases` parses correctly.
    fn assert_all(cases: &[&str], freq: Frequency, interval: u16) {
        for case in cases {
            let rule = validate_rrule(case);
            assert_eq!(rule.get_freq(), freq, "wrong frequency for {case:?}");
            assert_eq!(rule.get_interval(), interval, "wrong interval for {case:?}");
        }
    }

    /// Assert that every string in `cases` is rejected.
    fn assert_all_rejected(cases: &[&str]) {
        for case in cases {
            assert!(
                matches!(parse_iter(case), Err(Error::InvalidInput(_))),
                "expected {case:?} to be rejected"
            );
        }
    }

    /// Every example from https://taskwarrior.org/docs/durations/
    mod duration_examples {
        use super::*;

        mod seconds {
            use super::*;

            #[test]
            fn five_seconds() {
                assert_all(
                    &[
                        "5 seconds",
                        "5 second",
                        "5 secs",
                        "5 sec",
                        "5 s",
                        "5seconds",
                        "5second",
                        "5secs",
                        "5sec",
                        "5s",
                    ],
                    Frequency::Secondly,
                    5,
                );
            }

            #[test]
            fn one_second() {
                assert_all(&["second", "sec"], Frequency::Secondly, 1);
            }
        }

        mod minutes {
            use super::*;

            #[test]
            fn five_minutes() {
                assert_all(
                    &[
                        "5 minutes",
                        "5 minute",
                        "5 mins",
                        "5 min",
                        "5minutes",
                        "5minute",
                        "5mins",
                        "5min",
                    ],
                    Frequency::Minutely,
                    5,
                );
            }

            #[test]
            fn one_minute() {
                assert_all(&["minute", "min"], Frequency::Minutely, 1);
            }
        }

        mod hours {
            use super::*;

            #[test]
            fn three_hours() {
                assert_all(
                    &[
                        "3 hours", "3 hour", "3 hrs", "3 hr", "3 h", "3hours", "3hour", "3hrs",
                        "3hr", "3h",
                    ],
                    Frequency::Hourly,
                    3,
                );
            }

            #[test]
            fn one_hour() {
                assert_all(&["hour", "hr"], Frequency::Hourly, 1);
            }
        }

        mod days {
            use super::*;

            #[test]
            fn two_days() {
                assert_all(
                    &["2 days", "2 day", "2 d", "2days", "2day", "2d"],
                    Frequency::Daily,
                    2,
                );
            }

            #[test]
            fn one_day() {
                assert_all(&["daily", "day"], Frequency::Daily, 1);
            }
        }

        mod weeks {
            use super::*;

            #[test]
            fn three_weeks() {
                assert_all(
                    &[
                        "3 weeks", "3 week", "3 wks", "3 wk", "3 w", "3weeks", "3week", "3wks",
                        "3wk", "3w",
                    ],
                    Frequency::Weekly,
                    3,
                );
            }

            #[test]
            fn one_week() {
                assert_all(&["weekly", "week", "wk"], Frequency::Weekly, 1);
            }

            #[test]
            fn weekdays() {
                let rule = validate_rrule("weekdays");
                assert_eq!(rule.get_freq(), Frequency::Weekly);
                assert_eq!(rule.get_interval(), 1);
                assert_eq!(
                    rule.get_by_weekday(),
                    &[
                        NWeekday::Every(Weekday::Mon),
                        NWeekday::Every(Weekday::Tue),
                        NWeekday::Every(Weekday::Wed),
                        NWeekday::Every(Weekday::Thu),
                        NWeekday::Every(Weekday::Fri),
                    ]
                );
            }
        }

        mod fortnights {
            use super::*;

            /// Twenty eight days
            #[test]
            fn two_fortnights() {
                assert_all(
                    &["2 fortnight", "2 sennight", "2fortnight", "2sennight"],
                    Frequency::Weekly,
                    4,
                );
            }

            /// Fourteen days.
            #[test]
            fn one_fortnight() {
                assert_all(&["biweekly", "fortnight", "sennight"], Frequency::Weekly, 2);
            }
        }

        mod months {
            use super::*;

            #[test]
            fn five_months() {
                assert_all(
                    &[
                        "5 months", "5 month", "5 mnths", "5 mths", "5 mth", "5 mo", "5 m",
                        "5months", "5month", "5mnths", "5mths", "5mth", "5mo", "5m",
                    ],
                    Frequency::Monthly,
                    5,
                );
            }

            #[test]
            fn one_month() {
                assert_all(&["monthly", "month", "mth", "mo"], Frequency::Monthly, 1);
            }

            #[test]
            fn bimonthly() {
                assert_all(&["bimonthly"], Frequency::Monthly, 2);
            }
        }

        mod quarters {
            use super::*;

            #[test]
            fn one_quarter_with_ordinal() {
                assert_all(
                    &[
                        "1 quarterly",
                        "1 quarters",
                        "1 quarter",
                        "1 qrtrs",
                        "1 qrtr",
                        "1 qtr",
                        "1 q",
                        "1quarterly",
                        "1quarters",
                        "1quarter",
                        "1qrtrs",
                        "1qrtr",
                        "1qtr",
                        "1q",
                    ],
                    Frequency::Monthly,
                    3,
                );
            }

            #[test]
            fn one_quarter() {
                assert_all(
                    &["quarterly", "quarter", "qrtr", "qtr"],
                    Frequency::Monthly,
                    3,
                );
            }
        }

        mod semiannual {
            use super::*;

            #[test]
            fn semiannual() {
                assert_all(&["semiannual"], Frequency::Monthly, 6);
            }
        }

        mod years {
            use super::*;

            #[test]
            fn one_year_with_ordinal() {
                assert_all(
                    &[
                        "1 years", "1 year", "1 yrs", "1 yr", "1 y", "1years", "1year", "1yrs",
                        "1yr", "1y",
                    ],
                    Frequency::Yearly,
                    1,
                );
            }

            #[test]
            fn one_year() {
                assert_all(&["annual", "yearly", "year", "yr"], Frequency::Yearly, 1);
            }

            #[test]
            fn two_years() {
                assert_all(&["biannual", "biyearly"], Frequency::Yearly, 2);
            }
        }

        mod iso8601 {
            use super::*;

            #[test]
            fn date_durations() {
                assert_all(&["P3D"], Frequency::Daily, 3);
                assert_all(&["P1000D"], Frequency::Daily, 1000);
                assert_all(&["P2M"], Frequency::Monthly, 2);
                assert_all(&["P1Y"], Frequency::Yearly, 1);
                assert_all(&["P1Y2M"], Frequency::Monthly, 14);
            }

            #[test]
            fn week_durations() {
                assert_all(&["P1W"], Frequency::Weekly, 1);
                assert_all(&["P2W"], Frequency::Weekly, 2);
                assert_all(&["P52W"], Frequency::Weekly, 52);
            }

            #[test]
            fn weeks_not_combinable() {
                assert_all_rejected(&[
                    "P1Y2W",
                    "P2W3D",
                    "P2WT1H",
                    "PT2W",
                    "PW",
                    "P0W",
                    "P2W2W",
                    "P70000W",
                    "P2Wgarbage",
                ]);
            }

            #[test]
            fn time_durations() {
                assert_all(&["PT50S"], Frequency::Secondly, 50);
                assert_all(&["PT40M"], Frequency::Minutely, 40);
                assert_all(&["PT40M50S"], Frequency::Secondly, 2450);
                assert_all(&["PT12H"], Frequency::Hourly, 12);
                assert_all(&["PT12H50S"], Frequency::Secondly, 43250);
                assert_all(&["PT12H40M"], Frequency::Minutely, 760);
                assert_all(&["PT12H40M50S"], Frequency::Secondly, 45650);
            }

            /// Days, hours, minutes and seconds are all exact, so they combine.
            #[test]
            fn combined_exact_units() {
                assert_all(&["P3DT12H"], Frequency::Hourly, 84);
            }

            /// The length of a month varies, so a duration mixing months or years
            /// with smaller units cannot be reduced to one frequency and interval.
            #[test]
            fn mixed_units_rejected() {
                assert_all_rejected(&["P2M3D", "P1Y3D", "P1Y2M3D", "P1Y2M3DT12H40M50S"]);
            }

            #[test]
            fn malformed_rejected() {
                assert_all_rejected(&[
                    "P",       // no components
                    "PT",      // no components
                    "P0D",     // zero duration
                    "T50S",    // no leading P
                    "P3",      // value with no unit
                    "PD",      // unit with no value
                    "PT3D",    // date unit in the time half
                    "P3H",     // time unit in the date half
                    "P3D2Y",   // units out of order
                    "P3D2D",   // repeated unit
                    "P70000D", // interval too large for a rule
                    "P3Dgarbage",
                ]);
            }
        }

        /// Time doesn't run backwards, so negative durations are rejected.
        mod negative {
            use super::*;

            #[test]
            fn negative_durations() {
                assert_all_rejected(&[
                    "-PT30S",
                    "-PT40M",
                    "-PT12H",
                    "-P3D",
                    "-P2W",
                    "-P2M",
                    "-P1Y",
                    "-P1Y2M3DT12H40M50S",
                ]);
            }
        }
    }
}

#[cfg(test)]
mod next_anchor_test {
    use super::*;
    use chrono::TimeZone;
    use chrono_tz::America::New_York;
    use chrono_tz::Tz;

    fn utc(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(y, mo, d, h, mi, 0).unwrap()
    }
    fn ny(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> DateTime<Utc> {
        New_York
            .with_ymd_and_hms(y, mo, d, h, mi, 0)
            .unwrap()
            .to_utc()
    }
    fn next(
        iter: &str,
        t: IterType,
        anchor: DateTime<Utc>,
        now: DateTime<Utc>,
        count: u32,
        tz: Tz,
    ) -> Option<DateTime<Utc>> {
        next_anchor(iter, t, anchor, now, count, tz).unwrap()
    }

    #[test]
    fn iter_type_round_trip() {
        for (s, t) in [
            ("fixed", IterType::Fixed),
            ("fx", IterType::Fixed),
            ("fixed+", IterType::FixedPlus),
            ("f+", IterType::FixedPlus),
            ("fp", IterType::FixedPlus),
            ("chained", IterType::Chained),
            ("ch", IterType::Chained),
        ] {
            assert_eq!(IterType::parse(s), Some(t));
        }
        assert_eq!(IterType::parse("Fixed"), None);
        assert_eq!(IterType::parse(""), None);
        assert_eq!(IterType::FixedPlus.as_str(), "fixed+");
        assert_eq!(IterType::Fixed.as_str(), "fixed");
        assert_eq!(IterType::Chained.as_str(), "chained");
    }

    #[test]
    fn fixed_plus_skips_missed() {
        // Mon 2026-12-07; now Mon 2026-12-14 18:00 (after that Monday's 00:00).
        let got = next(
            "FREQ=WEEKLY;BYDAY=MO,WE",
            IterType::FixedPlus,
            ny(2026, 12, 7, 0, 0),
            ny(2026, 12, 14, 18, 0),
            1,
            New_York,
        );
        assert_eq!(got, Some(ny(2026, 12, 16, 0, 0)));
    }

    #[test]
    fn fixed_plus_completed_early_advances() {
        let got = next(
            "FREQ=DAILY",
            IterType::FixedPlus,
            ny(2026, 12, 14, 9, 0),
            ny(2026, 12, 14, 8, 30),
            1,
            New_York,
        );
        assert_eq!(got, Some(ny(2026, 12, 15, 9, 0)));
    }

    #[test]
    fn fixed_plus_same_day_later_time() {
        // Mon 2026-12-14 09:00 anchor, completed Wed 08:30: Wed 09:00.
        let got = next(
            "FREQ=DAILY",
            IterType::FixedPlus,
            ny(2026, 12, 14, 9, 0),
            ny(2026, 12, 16, 8, 30),
            1,
            New_York,
        );
        assert_eq!(got, Some(ny(2026, 12, 16, 9, 0)));
    }

    #[test]
    fn dst_keeps_wall_clock() {
        let got = next(
            "FREQ=DAILY",
            IterType::FixedPlus,
            ny(2026, 3, 7, 9, 0),
            ny(2026, 3, 8, 10, 0),
            1,
            New_York,
        );
        assert_eq!(got, Some(ny(2026, 3, 9, 9, 0)));
        assert_eq!(got, Some(utc(2026, 3, 9, 13, 0))); // EDT
    }

    #[test]
    fn nth_weekday() {
        let got = next(
            "FREQ=MONTHLY;BYDAY=2TU",
            IterType::Fixed,
            ny(2026, 12, 8, 9, 0),
            ny(2026, 12, 8, 10, 0),
            1,
            New_York,
        );
        assert_eq!(got, Some(ny(2027, 1, 12, 9, 0)));
    }

    #[test]
    fn the_31st_or_the_last_day() {
        let on = |rest: &str, from: DateTime<Utc>, count| {
            let iter = format!("FREQ=MONTHLY;BYMONTHDAY=28,29,30,31;BYSETPOS=-1{rest}");
            next(&iter, IterType::FixedPlus, from, from, count, New_York)
        };
        // At 9:00 on the clock, before and after it changes, and in a leap year.
        for (from, want) in [
            (ny(2027, 1, 31, 9, 0), ny(2027, 2, 28, 9, 0)),
            (ny(2027, 2, 28, 9, 0), ny(2027, 3, 31, 9, 0)),
            (ny(2027, 3, 31, 9, 0), ny(2027, 4, 30, 9, 0)),
            (ny(2028, 1, 31, 9, 0), ny(2028, 2, 29, 9, 0)),
        ] {
            assert_eq!(on("", from, 1), Some(want), "{from}");
        }
        for (days, day, feb, leap_feb) in [("28,29", 29, 28, 29), ("28,29,30", 30, 28, 29)] {
            let iter = format!("FREQ=MONTHLY;BYMONTHDAY={days};BYSETPOS=-1");
            let after = |from| next(&iter, IterType::FixedPlus, from, from, 1, New_York);
            for (from, want) in [
                (ny(2027, 1, day, 9, 0), ny(2027, 2, feb, 9, 0)),
                (ny(2027, 2, feb, 9, 0), ny(2027, 3, day, 9, 0)),
                (ny(2027, 3, day, 9, 0), ny(2027, 4, day, 9, 0)),
                (ny(2028, 1, day, 9, 0), ny(2028, 2, leap_feb, 9, 0)),
            ] {
                assert_eq!(after(from), Some(want), "{iter} {from}");
            }
        }
        assert_eq!(
            on(";INTERVAL=2", ny(2026, 12, 31, 9, 0), 1),
            Some(ny(2027, 2, 28, 9, 0))
        );
        let jan = ny(2027, 1, 31, 9, 0);
        assert!(on(";COUNT=3", jan, 2).is_some());
        assert_eq!(on(";COUNT=3", jan, 3), None);
        assert!(on(";UNTIL=20270301T045959Z", jan, 1).is_some());
        assert_eq!(on(";UNTIL=20270228T045959Z", jan, 1), None);
    }

    #[test]
    fn the_29th_or_28th_of_february() {
        let on = |rest: &str, from, count| {
            let iter =
                format!("FREQ=YEARLY;INTERVAL=1;BYMONTH=2;BYMONTHDAY=28,29;BYSETPOS=-1{rest}");
            next(&iter, IterType::FixedPlus, from, from, count, New_York)
        };
        let (leap, after) = (ny(2028, 2, 29, 9, 0), ny(2029, 2, 28, 9, 0));
        assert_eq!(on("", leap, 1), Some(after));
        assert_eq!(
            on("", ny(2031, 2, 28, 9, 0), 1),
            Some(ny(2032, 2, 29, 9, 0))
        );
        assert_eq!(on(";COUNT=3", leap, 2), Some(after));
        assert_eq!(on(";COUNT=3", leap, 3), None);
        assert_eq!(on(";UNTIL=20290301T045959Z", leap, 1), Some(after));
        assert_eq!(on(";UNTIL=20290228T045959Z", leap, 1), None);
    }

    #[test]
    fn count_ends() {
        let t = |c| {
            next(
                "FREQ=DAILY;COUNT=3",
                IterType::Fixed,
                utc(2026, 1, 1, 0, 0),
                utc(2026, 1, 1, 0, 0),
                c,
                Tz::UTC,
            )
        };
        assert!(t(2).is_some());
        assert_eq!(t(3), None);
    }

    #[test]
    fn until_passed_ends() {
        let got = next(
            "FREQ=DAILY;UNTIL=20260101T000000Z",
            IterType::Fixed,
            utc(2026, 1, 1, 0, 0),
            utc(2026, 1, 1, 0, 0),
            1,
            Tz::UTC,
        );
        assert_eq!(got, None);
        let got = next(
            "FREQ=DAILY;UNTIL=20250101T000000Z",
            IterType::Fixed,
            utc(2026, 1, 1, 0, 0),
            utc(2026, 1, 1, 0, 0),
            1,
            Tz::UTC,
        );
        assert_eq!(got, None);
    }

    #[test]
    fn shorthand_and_phrase() {
        for s in ["daily", "P2W", "every monday"] {
            assert!(parse_iter(s).is_ok(), "{s}");
            assert!(
                next(
                    s,
                    IterType::Fixed,
                    utc(2026, 1, 1, 0, 0),
                    utc(2026, 1, 1, 0, 0),
                    1,
                    Tz::UTC
                )
                .is_some(),
                "{s}"
            );
        }
        assert!(
            next_anchor(
                "nonsense words",
                IterType::Fixed,
                utc(2026, 1, 1, 0, 0),
                utc(2026, 1, 1, 0, 0),
                1,
                Tz::UTC
            )
            .is_err()
        );
    }

    // Ported from TaskChampion's test_setup_iterative_task (tz = UTC).
    fn start() -> DateTime<Utc> {
        utc(2026, 1, 1, 0, 0)
    }
    fn later() -> DateTime<Utc> {
        utc(2026, 1, 25, 0, 0)
    }
    fn weeks(n: i64) -> chrono::Duration {
        chrono::Duration::weeks(n)
    }

    #[test]
    fn tc_fixed_advances_from_schedule() {
        let got = next("weekly", IterType::Fixed, start(), later(), 1, Tz::UTC);
        assert_eq!(got, Some(start() + weeks(1)));
    }

    #[test]
    fn tc_fixed_plus_advances_from_now() {
        let got = next("weekly", IterType::FixedPlus, start(), later(), 1, Tz::UTC);
        assert_eq!(got, Some(start() + weeks(4)));
    }

    #[test]
    fn tc_fixed_plus_advances_when_completed_early() {
        let now = start() - chrono::Duration::days(1);
        let got = next("weekly", IterType::FixedPlus, start(), now, 1, Tz::UTC);
        assert_eq!(got, Some(start() + weeks(1)));
    }

    #[test]
    fn tc_chained_advances_period_from_now() {
        let got = next("weekly", IterType::Chained, start(), later(), 1, Tz::UTC);
        assert_eq!(got, Some(later() + weeks(1)));
    }

    #[test]
    fn tc_chained_byday_advances_within_the_period() {
        let monday = utc(2026, 1, 5, 0, 0);
        let got = next(
            "FREQ=WEEKLY;BYDAY=MO,WE,FR",
            IterType::Chained,
            monday,
            monday,
            1,
            Tz::UTC,
        );
        assert_eq!(got, Some(utc(2026, 1, 7, 0, 0)));
    }

    #[test]
    fn tc_chained_weekdays_advances_a_day_not_a_week() {
        for (from, to) in [((2026, 1, 5), (2026, 1, 6)), ((2026, 1, 9), (2026, 1, 12))] {
            let now = utc(from.0, from.1, from.2, 0, 0);
            let got = next("weekdays", IterType::Chained, now, now, 1, Tz::UTC);
            assert_eq!(got, Some(utc(to.0, to.1, to.2, 0, 0)), "{from:?}");
        }
    }

    #[test]
    fn tc_exhausted_rrule_has_no_successor() {
        let got = next(
            "FREQ=DAILY;COUNT=1",
            IterType::Fixed,
            start(),
            start(),
            1,
            Tz::UTC,
        );
        assert_eq!(got, None);
    }

    #[test]
    fn tc_count_limits_series_length() {
        let t = |c| {
            next(
                "FREQ=DAILY;COUNT=2",
                IterType::Fixed,
                start(),
                start(),
                c,
                Tz::UTC,
            )
        };
        assert!(t(1).is_some());
        assert_eq!(t(2), None);
    }

    #[test]
    fn tc_daily_keeps_local_wall_clock_across_dst() {
        // 2026-03-07 08:00 EST anchor; next is 08:00 EDT = 12:00 UTC on 03-08.
        let anchor = utc(2026, 3, 7, 13, 0);
        let got = next("daily", IterType::Fixed, anchor, anchor, 1, New_York);
        assert_eq!(got, Some(utc(2026, 3, 8, 12, 0)));
    }

    #[test]
    fn tc_scheduled_wait_keep_wall_clock_across_dst() {
        let due = utc(2026, 3, 6, 17, 0); // Fri 12:00 EST
        let next_due = next("weekly", IterType::Fixed, due, due, 1, New_York).unwrap();
        let scheduled = due - chrono::Duration::days(3);
        let wait = due - chrono::Duration::days(10);
        let ns = shift_date(scheduled, due, next_due, New_York).with_timezone(&New_York);
        let nw = shift_date(wait, due, next_due, New_York).with_timezone(&New_York);
        let nd = next_due.with_timezone(&New_York);
        use chrono::Timelike;
        assert_eq!((nd.hour(), nd.day(), nd.month()), (12, 13, 3));
        assert_eq!((ns.hour(), ns.day(), ns.month()), (12, 10, 3));
        assert_eq!((nw.hour(), nw.day(), nw.month()), (12, 3, 3));
    }

    #[test]
    fn shift_date_nonexistent_local_time_uses_raw_delta() {
        // Anchor moves 1 day; date 02:30 local on 03-07 lands on a nonexistent
        // 02:30 on 03-08 (spring forward), so the raw UTC delta applies.
        let a0 = ny(2026, 3, 7, 12, 0);
        let a1 = ny(2026, 3, 8, 12, 0);
        let date = ny(2026, 3, 7, 2, 30);
        assert_eq!(shift_date(date, a0, a1, New_York), date + (a1 - a0));
    }
}
