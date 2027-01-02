//! The occurrence a repeating task shows. A missed one moves on to its current
//! occurrence, the latest whose day has come. That is worked out wherever the
//! task is shown and never stored, so two devices can't conflict over it. The
//! next occurrence follows the one shown, and changing the rule stores it.

use crate::iter::{IterType, each_later_day, shift_days};
use crate::model::{TaskRecord, TaskStatus, When};
use crate::repeat::fit_leap_day;
use crate::views::local_instant;
use chrono::{Duration, NaiveDate, NaiveTime};
use chrono_tz::Tz;
use std::borrow::Cow;

/// Calls `f` with how many days after the stored date each later occurrence
/// is, up to the day `last`. Only `fixed+` repeats (Velvet's own kind) have
/// any; nor does a series on its last occurrence, or a rule that can't be read.
pub(crate) fn each_later(t: &TaskRecord, last: NaiveDate, tz: Tz, mut f: impl FnMut(i64)) {
    let Some(iter) = t.iter.as_deref().filter(|s| !s.is_empty()) else {
        return;
    };
    let moves = match t.iter_type.as_deref() {
        // As on completing: a merge can take the type.
        None => true,
        Some(kind) => IterType::parse(kind) == Some(IterType::FixedPlus),
    };
    if t.status != TaskStatus::Open || !moves {
        return;
    }
    // The date the rule counts from is the one `next_anchor` is given.
    let (day, anchor) = match (&t.deadline, &t.when) {
        (None, Some(When::At(at))) => (at.with_timezone(&tz).date_naive(), Some(*at)),
        (Some(d), _) | (None, Some(When::AllDay(d))) => {
            let d = *d;
            (d, local_instant(d, NaiveTime::MIN, tz))
        }
        (None, None) => return,
    };
    let Some(anchor) = anchor.filter(|_| day < last) else {
        return;
    };
    let _ = each_later_day(iter, anchor, t.iter_count, last, tz, |d| {
        f((d - day).num_days())
    });
}

/// The day the anchor of the rule is on: what the days of [`each_later`] count from.
fn anchor_day(t: &TaskRecord, tz: Tz) -> Option<NaiveDate> {
    match (&t.deadline, &t.when) {
        (Some(d), _) | (None, Some(When::AllDay(d))) => Some(*d),
        (None, Some(When::At(at))) => Some(at.with_timezone(&tz).date_naive()),
        (None, None) => None,
    }
}

/// Gives a yearly rule what it needs on the day of its task (see
/// [`fit_leap_day`]). `old` is the rule it replaces. Not for `chained` repeats:
/// they count from the day they are done.
pub(crate) fn fit_rule(rec: &mut TaskRecord, old: Option<&str>, tz: Tz) {
    let kind = rec.iter_type.as_deref().and_then(IterType::parse);
    if kind != Some(IterType::Chained)
        && let Some(day) = anchor_day(rec, tz)
        && let Some(iter) = rec.iter.as_deref()
        && let Some(new) = fit_leap_day(iter, old, day)
    {
        rec.iter = Some(new);
    }
}

/// The day on which the occurrence shown on `today` gives way to the next one.
/// `None` when it stays until done.
pub(crate) fn moves_on(t: &TaskRecord, today: NaiveDate, tz: Tz) -> Option<NaiveDate> {
    let day = anchor_day(t, tz)?;
    let shown = days_moved(t, today, tz);
    // A daily rule has one within days, 29 February within eight years: look
    // further only when nothing is near.
    [2, 40, 400, 3000].into_iter().find_map(|ahead| {
        let mut next = None;
        each_later(t, day.max(today) + Duration::days(ahead), tz, |n| {
            if n > shown && next.is_none() {
                next = Some(day + Duration::days(n));
            }
        });
        next
    })
}

/// How many days after its stored date the task shows; 0 when that is today,
/// still ahead, or the last one.
pub(crate) fn days_moved(t: &TaskRecord, today: NaiveDate, tz: Tz) -> i64 {
    let mut days = 0;
    each_later(t, today, tz, |n| days = n);
    days
}

/// The task with its dates `days` later.
pub(crate) fn moved_by(t: &TaskRecord, days: i64, tz: Tz) -> TaskRecord {
    let by = Duration::days(days);
    let mut t = t.clone();
    t.when = t.when.map(|when| match when {
        When::At(at) => When::At(shift_days(at, days, tz)),
        When::AllDay(d) => When::AllDay(d + by),
    });
    t.deadline = t.deadline.map(|d| d + by);
    t.wait = t.wait.map(|w| shift_days(w, days, tz));
    t
}

/// The task as it shows on the day `today`.
pub(crate) fn shown(t: &TaskRecord, today: NaiveDate, tz: Tz) -> Cow<'_, TaskRecord> {
    match days_moved(t, today, tz) {
        0 => Cow::Borrowed(t),
        days => Cow::Owned(moved_by(t, days, tz)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ListKey, TaskId};
    use chrono::{DateTime, TimeZone, Utc};
    use chrono_tz::America::New_York;
    use uuid::Uuid;

    fn date(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    fn at(s: &str) -> DateTime<Utc> {
        let naive = chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M").unwrap();
        New_York.from_local_datetime(&naive).unwrap().to_utc()
    }

    fn repeat(iter: &str, when: When) -> TaskRecord {
        TaskRecord {
            id: TaskId(Uuid::from_u128(1)),
            title: "r".into(),
            details: String::new(),
            list: ListKey::MyTasks,
            parent: None,
            order: None,
            when: Some(when),
            deadline: None,
            starred_at: None,
            status: TaskStatus::Open,
            repeat: None,
            iter: Some(iter.into()),
            iter_type: Some("fixed+".into()),
            iter_count: 1,
            wait: None,
            entry: None,
            completed_at: None,
            completed_with: None,
            series_end: None,
            google_id: None,
            nag: None,
            priority: None,
            tags: vec![],
        }
    }

    /// The all-day date shown on `today` for one stored as `stored`.
    fn day(iter: &str, stored: &str, today: &str) -> String {
        day_in(New_York, iter, stored, today)
    }

    fn day_in(tz: Tz, iter: &str, stored: &str, today: &str) -> String {
        let t = repeat(iter, When::AllDay(date(stored)));
        match &shown(&t, date(today), tz).when {
            Some(When::AllDay(d)) => d.to_string(),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_missed_repeat_shows_the_latest_day_that_has_come() {
        // (rule, stored, today, shown)
        let cases = [
            ("FREQ=DAILY", "2026-12-16", "2026-12-16", "2026-12-16"),
            ("FREQ=DAILY", "2026-12-16", "2026-12-15", "2026-12-16"),
            ("FREQ=DAILY", "2026-12-16", "2026-12-19", "2026-12-19"),
            (
                "FREQ=DAILY;INTERVAL=3",
                "2026-12-10",
                "2026-12-18",
                "2026-12-16",
            ),
            // Mondays: until the next one's day, the missed one stays.
            (
                "FREQ=WEEKLY;BYDAY=MO",
                "2026-12-07",
                "2026-12-13",
                "2026-12-07",
            ),
            (
                "FREQ=WEEKLY;BYDAY=MO",
                "2026-12-07",
                "2026-12-14",
                "2026-12-14",
            ),
            ("FREQ=WEEKLY", "2026-12-02", "2026-12-19", "2026-12-16"),
            (
                "FREQ=WEEKLY;BYDAY=MO,WE,FR",
                "2026-12-07",
                "2026-12-17",
                "2026-12-16",
            ),
            (
                "FREQ=WEEKLY;INTERVAL=2;BYDAY=MO",
                "2026-12-07",
                "2026-12-20",
                "2026-12-07",
            ),
            // Moved to a Thursday by hand: the rule goes on from the Monday after.
            (
                "FREQ=WEEKLY;BYDAY=MO",
                "2026-12-10",
                "2026-12-15",
                "2026-12-14",
            ),
            // The 31st, or the month's last day.
            (
                "FREQ=MONTHLY;BYMONTHDAY=28,29,30,31;BYSETPOS=-1",
                "2027-01-31",
                "2027-03-30",
                "2027-02-28",
            ),
            (
                "FREQ=MONTHLY;BYMONTHDAY=28,29,30,31;BYSETPOS=-1",
                "2027-02-28",
                "2027-03-31",
                "2027-03-31",
            ),
            // As older versions wrote it: months without one are left out.
            (
                "FREQ=MONTHLY;BYMONTHDAY=31",
                "2026-08-31",
                "2026-10-30",
                "2026-08-31",
            ),
            (
                "FREQ=MONTHLY;BYMONTHDAY=31",
                "2026-08-31",
                "2026-11-30",
                "2026-10-31",
            ),
            (
                "FREQ=MONTHLY;BYDAY=2TU",
                "2026-10-13",
                "2026-12-19",
                "2026-12-08",
            ),
            ("FREQ=YEARLY", "2024-02-29", "2027-12-19", "2024-02-29"),
            ("FREQ=YEARLY", "2024-02-29", "2028-02-29", "2028-02-29"),
            ("FREQ=DAILY", "2016-12-19", "2026-12-19", "2026-12-19"),
            // Across both changes of the clocks.
            ("FREQ=DAILY", "2026-03-07", "2026-03-09", "2026-03-09"),
            ("FREQ=DAILY", "2026-10-31", "2026-11-02", "2026-11-02"),
        ];
        for (iter, stored, today, want) in cases {
            assert_eq!(day(iter, stored, today), want, "{iter} {stored} {today}");
        }
    }

    /// Days with no midnight (Cairo, spring) or with two (Havana, autumn).
    #[test]
    fn a_missed_repeat_shows_on_a_day_the_clocks_change_at_midnight() {
        use chrono_tz::{Africa::Cairo, America::Havana};
        // (zone, rule, stored, today: also the day shown)
        let cases = [
            (Cairo, "FREQ=DAILY", "2026-04-22", "2026-04-24"),
            (Cairo, "FREQ=DAILY", "2026-04-24", "2026-04-25"),
            (Cairo, "FREQ=WEEKLY", "2026-04-17", "2026-04-24"),
            (Cairo, "FREQ=MONTHLY", "2026-03-24", "2026-04-24"),
            (Havana, "FREQ=DAILY", "2026-10-30", "2026-11-01"),
            (Havana, "FREQ=WEEKLY", "2026-10-25", "2026-11-01"),
        ];
        for (tz, iter, stored, today) in cases {
            assert_eq!(day_in(tz, iter, stored, today), today, "{tz} {iter}");
        }
    }

    #[test]
    fn a_series_that_ended_stays_on_its_last_day() {
        // The last second of December 10 in New York.
        let until = "FREQ=DAILY;UNTIL=20261211T045959Z";
        assert_eq!(day(until, "2026-12-07", "2026-12-09"), "2026-12-09");
        assert_eq!(day(until, "2026-12-07", "2026-12-19"), "2026-12-10");

        // Missing some doesn't use up the count; the last one stays.
        let mut t = repeat("FREQ=DAILY;COUNT=3", When::AllDay(date("2026-12-07")));
        t.iter_count = 2;
        assert_eq!(days_moved(&t, date("2026-12-19"), New_York), 12);
        t.iter_count = 3;
        assert_eq!(days_moved(&t, date("2026-12-19"), New_York), 0);
    }

    #[test]
    fn a_timed_one_keeps_its_local_time() {
        let shown_at = |stored: &str, today: &str| {
            let t = repeat("FREQ=DAILY", When::At(at(stored)));
            shown(&t, date(today), New_York).when.clone()
        };
        let is = |s: &str| Some(When::At(at(s)));
        // From the start of the day, though its time is still to come.
        assert_eq!(
            shown_at("2026-12-16 20:00", "2026-12-19"),
            is("2026-12-19 20:00")
        );
        assert_eq!(
            shown_at("2026-03-07 09:00", "2026-03-08"),
            is("2026-03-08 09:00")
        );
        assert_eq!(
            shown_at("2026-10-31 09:00", "2026-11-01"),
            is("2026-11-01 09:00")
        );
        // 23:30 in New York is the next day in UTC.
        assert_eq!(
            shown_at("2026-12-16 23:30", "2026-12-17"),
            is("2026-12-17 23:30")
        );
    }

    #[test]
    fn the_other_dates_move_along() {
        let mut t = repeat("FREQ=WEEKLY", When::At(at("2026-12-01 09:00")));
        t.deadline = Some(date("2026-12-03"));
        t.wait = Some(at("2026-11-30 08:00"));
        let s = shown(&t, date("2026-12-12"), New_York).into_owned();
        assert_eq!(s.deadline, Some(date("2026-12-10")));
        assert_eq!(s.when, Some(When::At(at("2026-12-08 09:00"))));
        assert_eq!(s.wait, Some(at("2026-12-07 08:00")));
    }

    #[test]
    fn only_open_fixed_plus_repeats_move() {
        let stored = When::AllDay(date("2026-12-07"));
        let moved = |t: &TaskRecord| days_moved(t, date("2026-12-19"), New_York);
        let daily = repeat("FREQ=DAILY", stored.clone());
        assert_eq!(moved(&daily), 12);
        for kind in ["fixed", "chained", "nonsense"] {
            let mut t = daily.clone();
            t.iter_type = Some(kind.into());
            assert_eq!(moved(&t), 0, "{kind}");
        }
        let mut t = daily.clone();
        t.iter_type = None;
        assert_eq!(moved(&t), 12);
        for status in [TaskStatus::Completed, TaskStatus::Deleted] {
            let mut t = daily.clone();
            t.status = status;
            assert_eq!(moved(&t), 0);
        }
        assert_eq!(moved(&repeat("nonsense", stored.clone())), 0);
        assert_eq!(moved(&repeat("", stored.clone())), 0);
        // Several a day are left alone: Velvet doesn't make them.
        assert_eq!(moved(&repeat("FREQ=HOURLY", stored)), 0);
        let mut t = daily;
        t.when = None;
        assert_eq!(moved(&t), 0);
    }
}
