//! Microsoft To Do: the answers of Microsoft Graph, as they came.
//!
//! `{"lists": [...]}`: each list is a `todoTaskList` with its `todoTask`s in
//! `tasks`, and each of those has its steps in `checklistItems`
//! (<https://learn.microsoft.com/en-us/graph/api/resources/todotask>).
//!
//! The data is untrusted. A wrong shape refuses the whole file; a value that
//! can't be read is left out and noted.

use crate::error::{Result, VelvetError};
use crate::import::{Import, ImportList, ImportNoteKind, ImportTask};
use crate::model::*;
use crate::views::local_instant;
use crate::windows_zones::windows_zone;
use chrono::{DateTime, Datelike, NaiveDate, NaiveDateTime, NaiveTime, Timelike, Utc, Weekday};
use chrono_tz::Tz;
use serde::Deserialize;
use serde_json::{Map, Value};
use std::collections::BTreeSet;

#[derive(Deserialize)]
struct File {
    lists: Vec<List>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct List {
    id: String,
    display_name: Option<String>,
    is_shared: Option<bool>,
    wellknown_list_name: Option<String>,
    tasks: Option<Vec<Task>>,
    #[serde(flatten)]
    rest: Map<String, Value>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Task {
    id: String,
    title: Option<String>,
    body: Option<Body>,
    importance: Option<String>,
    status: Option<String>,
    categories: Option<Vec<String>>,
    created_date_time: Option<String>,
    completed_date_time: Option<Moment>,
    start_date_time: Option<Moment>,
    due_date_time: Option<Moment>,
    is_reminder_on: Option<bool>,
    reminder_date_time: Option<Moment>,
    recurrence: Option<Recurrence>,
    checklist_items: Option<Vec<Step>>,
    has_attachments: Option<bool>,
    linked_resources: Option<Vec<Value>>,
    #[serde(flatten)]
    rest: Map<String, Value>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Step {
    id: String,
    display_name: Option<String>,
    is_checked: Option<bool>,
    checked_date_time: Option<String>,
    created_date_time: Option<String>,
    #[serde(flatten)]
    rest: Map<String, Value>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Body {
    content: Option<String>,
    content_type: Option<String>,
}

/// Graph's `dateTimeTimeZone`: a wall-clock time and the name of its zone.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Moment {
    date_time: String,
    time_zone: Option<String>,
}

#[derive(Deserialize)]
struct Recurrence {
    pattern: Pattern,
    range: Option<Range>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Pattern {
    #[serde(rename = "type")]
    kind: String,
    interval: Option<u32>,
    month: Option<u32>,
    day_of_month: Option<u8>,
    days_of_week: Option<Vec<String>>,
    first_day_of_week: Option<String>,
    index: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Range {
    #[serde(rename = "type")]
    kind: Option<String>,
    start_date: Option<String>,
    end_date: Option<String>,
    number_of_occurrences: Option<u32>,
}

pub(crate) fn convert(data: &str, tz: Tz) -> Result<Import> {
    let data = data.trim_start_matches('\u{feff}');
    let file: File = serde_json::from_str(data)
        .map_err(|e| VelvetError::InvalidInput(format!("not a Microsoft To Do file: {e}")))?;
    let mut unknown = BTreeSet::new();
    let mut lists = Vec::new();
    for list in file.lists {
        note_unknown(&list.rest, &mut unknown);
        let mut tasks = Vec::new();
        for t in list.tasks.unwrap_or_default() {
            note_unknown(&t.rest, &mut unknown);
            for step in t.checklist_items.iter().flatten() {
                note_unknown(&step.rest, &mut unknown);
            }
            tasks.push(task(t, tz));
        }
        let well_known = list.wellknown_list_name.as_deref();
        // Everyone has this one, used or not.
        if well_known == Some("flaggedEmails") && tasks.is_empty() {
            continue;
        }
        // Graph gives no order. New tasks go on top in To Do.
        tasks.sort_by_key(|t| std::cmp::Reverse(t.created));
        lists.push(ImportList {
            id: list.id,
            name: list.display_name.unwrap_or_default(),
            my_tasks: well_known == Some("defaultList"),
            shared: list.is_shared == Some(true),
            tasks,
        });
    }
    Ok(Import {
        lists,
        unknown_fields: unknown.into_iter().collect(),
    })
}

/// The names of the fields that hold something and aren't known here.
fn note_unknown(rest: &Map<String, Value>, unknown: &mut BTreeSet<String>) {
    for (name, value) in rest {
        let empty = match value {
            Value::Null => true,
            Value::Array(a) => a.is_empty(),
            _ => false,
        };
        let known = name.contains('@')
            || [
                "isOwner",
                "lastModifiedDateTime",
                "bodyLastModifiedDateTime",
            ]
            .contains(&name.as_str());
        if !empty && !known {
            unknown.insert(name.clone());
        }
    }
}

fn task(t: Task, tz: Tz) -> ImportTask {
    let mut notes = Vec::new();
    let completed = t.status.as_deref() == Some("completed");
    if !completed && !matches!(t.status.as_deref(), None | Some("notStarted")) {
        notes.push(ImportNoteKind::Status);
    }

    let due_day = |m: &Moment| day(m, tz);
    let mut due = t.due_date_time.as_ref().and_then(due_day);
    if t.due_date_time.is_some() && due.is_none() {
        notes.push(ImportNoteKind::Date);
    }
    let reminder = t
        .reminder_date_time
        .as_ref()
        .filter(|_| t.is_reminder_on == Some(true));
    let mut remind_at = reminder.and_then(instant);
    if reminder.is_some() && remind_at.is_none() {
        notes.push(ImportNoteKind::Reminder);
    }
    let remind_day = |at: DateTime<Utc>| at.with_timezone(&tz).date_naive();

    let mut repeat = None;
    // The next one of a completed task is a task of its own.
    if let Some(r) = t.recurrence.as_ref().filter(|_| !completed) {
        let start = r.range.as_ref().and_then(|r| r.start_date.as_deref());
        due = due
            .or(remind_at.map(remind_day))
            .or(start.and_then(plain_day));
        repeat = due.and_then(|due| repeat_rule(r, due));
        if repeat.is_none() {
            notes.push(ImportNoteKind::Repeat);
        } else if remind_at.map(remind_day).is_some_and(|d| Some(d) != due) {
            // The rule counts from the due date: "every Monday" isn't the
            // Sunday that it reminds on.
            remind_at = None;
            notes.push(ImportNoteKind::Reminder);
        }
    }
    let (when, deadline) = match remind_at {
        Some(at) => (Some(When::At(at)), due.filter(|due| *due != remind_day(at))),
        None => (due.map(When::AllDay), None),
    };
    if let Some(start) = t.start_date_time.as_ref().and_then(due_day)
        && Some(start) != due
    {
        notes.push(ImportNoteKind::StartDate);
    }
    if t.has_attachments == Some(true) {
        notes.push(ImportNoteKind::Attachments);
    }
    if t.linked_resources.is_some_and(|l| !l.is_empty()) {
        notes.push(ImportNoteKind::Links);
    }

    let steps = t.checklist_items.unwrap_or_default();
    let subtasks = steps.into_iter().map(|s| ImportTask {
        id: format!("{}/{}", t.id, s.id),
        title: s.display_name.unwrap_or_default(),
        completed: s.is_checked == Some(true),
        completed_at: s.checked_date_time.as_deref().and_then(utc),
        created: s.created_date_time.as_deref().and_then(utc),
        ..Default::default()
    });
    ImportTask {
        subtasks: subtasks.collect(),
        id: t.id,
        title: t.title.unwrap_or_default(),
        details: t.body.map(details).unwrap_or_default(),
        when,
        deadline,
        starred: t.importance.as_deref() == Some("high"),
        repeat,
        priority: (t.importance.as_deref() == Some("low")).then(|| "L".to_string()),
        tags: t.categories.unwrap_or_default(),
        completed,
        completed_at: t.completed_date_time.as_ref().and_then(|m| {
            // To Do keeps only the day.
            match wall_time(m)? {
                w if w.time() == NaiveTime::MIN => local_instant(w.date(), w.time(), tz),
                _ => instant(m),
            }
        }),
        created: t.created_date_time.as_deref().and_then(utc),
        notes,
    }
}

// ---- dates ----

/// Years that Velvet can store and show.
fn sane(d: NaiveDate) -> bool {
    (1970..=9999).contains(&d.year())
}

fn plain_day(s: &str) -> Option<NaiveDate> {
    s.parse().ok().filter(|d| sane(*d))
}

/// `2026-07-08T11:15:19.9359889Z`, to the second.
fn utc(s: &str) -> Option<DateTime<Utc>> {
    let t = DateTime::parse_from_rfc3339(s).ok()?;
    DateTime::from_timestamp(t.timestamp(), 0).filter(|t| sane(t.date_naive()))
}

fn wall_time(m: &Moment) -> Option<NaiveDateTime> {
    let s = m.date_time.trim_end_matches('Z');
    let t = NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S%.f").ok()?;
    t.with_nanosecond(0).filter(|t| sane(t.date()))
}

/// Graph uses Windows' names and IANA's.
fn zone(name: &str) -> Option<Tz> {
    if name.eq_ignore_ascii_case("utc") {
        return Some(Tz::UTC);
    }
    windows_zone(name).or_else(|| name.parse().ok())
}

fn instant(m: &Moment) -> Option<DateTime<Utc>> {
    let t = wall_time(m)?;
    local_instant(t.date(), t.time(), zone(m.time_zone.as_deref()?)?)
}

/// The day of a date without a time. It comes as midnight in a named zone, or
/// as that midnight in UTC: 22:00 the day before for Berlin.
fn day(m: &Moment, tz: Tz) -> Option<NaiveDate> {
    let t = wall_time(m)?;
    if t.time() == NaiveTime::MIN || m.time_zone.as_deref().and_then(zone) != Some(Tz::UTC) {
        return Some(t.date());
    }
    let here = t.and_utc().with_timezone(&tz);
    if here.time() == NaiveTime::MIN {
        return Some(here.date_naive());
    }
    // The account is in another zone than this device. Midnight west of UTC is
    // later that day in UTC (10:00 for Hawaii), and east of it the day before
    // (11:00 for New Zealand).
    if t.hour() < 11 {
        Some(t.date())
    } else {
        t.date().succ_opt()
    }
}

// ---- repeats ----

/// The rule, if Velvet has one that gives the same days from `due` on.
fn repeat_rule(r: &Recurrence, due: NaiveDate) -> Option<RepeatRule> {
    let p = &r.pattern;
    let names = p.days_of_week.as_deref().unwrap_or_default();
    let days: Vec<Weekday> = names
        .iter()
        .map(|d| d.parse().ok())
        .collect::<Option<_>>()?;
    let interval = p.interval.unwrap_or(1);
    let (freq, weekdays, monthly) = match p.kind.as_str() {
        "daily" => (Freq::Daily, vec![], None),
        "weekly" => {
            let first = p.first_day_of_week.as_deref().unwrap_or("sunday");
            if interval > 1 && !same_weeks(&days, first.parse().ok()?, due.weekday()) {
                return None;
            }
            (Freq::Weekly, days, None)
        }
        "absoluteMonthly" => {
            let day = MonthlyBy::DayOfMonth(p.day_of_month?);
            (Freq::Monthly, vec![], Some(day))
        }
        "relativeMonthly" => {
            let n = match p.index.as_deref().unwrap_or("first") {
                "first" => 1,
                "second" => 2,
                "third" => 3,
                "fourth" => 4,
                "last" => -1,
                _ => return None,
            };
            let [weekday] = days[..] else { return None };
            let nth = MonthlyBy::NthWeekday { n, weekday };
            (Freq::Monthly, vec![], Some(nth))
        }
        // Velvet's yearly repeats are on the day of the date itself.
        "absoluteYearly"
            if p.month == Some(due.month()) && p.day_of_month.map(u32::from) == Some(due.day()) =>
        {
            (Freq::Yearly, vec![], None)
        }
        _ => return None,
    };
    let range = r.range.as_ref();
    let end = match range.and_then(|r| r.kind.as_deref()) {
        None | Some("noEnd") => RepeatEnd::Never,
        Some("endDate") => {
            let end = plain_day(range?.end_date.as_deref()?)?;
            if end < due {
                return None;
            }
            RepeatEnd::On(end)
        }
        // How many are done isn't in the data, so only the first one counts.
        Some("numbered") if plain_day(range?.start_date.as_deref()?)? == due => {
            RepeatEnd::After(range?.number_of_occurrences?)
        }
        _ => return None,
    };
    let rule = RepeatRule {
        freq,
        interval,
        weekdays,
        monthly,
        end,
    };
    rule.validate().ok()?;
    Some(rule)
}

/// Velvet's weeks start on Monday. With "every 2 weeks on Sunday and Monday"
/// that decides which of them are in the same week as `from`.
fn same_weeks(days: &[Weekday], first: Weekday, from: Weekday) -> bool {
    let place = |d: Weekday, first| i64::from(d.days_since(first));
    let after = |d, first| place(d, first) - place(from, first);
    days.iter()
        .all(|d| after(*d, first) == after(*d, Weekday::Mon))
}

// ---- details ----

fn details(body: Body) -> String {
    let content = body.content.unwrap_or_default().replace("\r\n", "\n");
    let html = |t: String| t.eq_ignore_ascii_case("html");
    if body.content_type.is_some_and(html) {
        html_to_text(&content)
    } else {
        content.trim().to_string()
    }
}

/// The text of an HTML note: line breaks, and the addresses of links, stay.
fn html_to_text(html: &str) -> String {
    let mut out = String::new();
    let mut href: Option<(String, usize)> = None;
    let mut rest = html;
    while let Some(at) = rest.find('<') {
        push_text(&mut out, &rest[..at]);
        rest = &rest[at..];
        if let Some(comment) = rest.strip_prefix("<!--") {
            rest = comment.split_once("-->").map_or("", |(_, r)| r);
            continue;
        }
        // "a < b" is text.
        let is_tag =
            rest[1..].starts_with(|c: char| c.is_ascii_alphabetic() || c == '/' || c == '!');
        if !is_tag {
            out.push('<');
            rest = &rest[1..];
            continue;
        }
        // No tag after this one ends either.
        let Some(end) = rest.find('>') else {
            break;
        };
        let tag = &rest[1..end];
        rest = &rest[end + 1..];
        let name = tag
            .split(|c: char| c.is_whitespace())
            .next()
            .unwrap_or_default()
            .trim_end_matches('/')
            .to_ascii_lowercase();
        match name.as_str() {
            "br" => out.push('\n'),
            "p" | "div" | "li" | "ul" | "ol" | "tr" | "h1" | "h2" | "h3" | "/p" | "/div"
            | "/li" | "/ul" | "/ol" | "/tr" | "/h1" | "/h2" | "/h3" => {
                if !out.is_empty() && !out.ends_with('\n') {
                    out.push('\n');
                }
                if name == "li" {
                    out.push_str("- ");
                }
            }
            "head" | "style" | "script" | "title" => {
                let closes = |at: &usize| {
                    let tag = rest.get(at + 2..at + 2 + name.len());
                    tag.is_some_and(|tag| tag.eq_ignore_ascii_case(&name))
                };
                let mut ends = rest.match_indices("</").map(|(at, _)| at);
                rest = ends.find(closes).map_or("", |at| &rest[at..]);
            }
            "a" => href = link(tag).map(|link| (link, out.len())),
            "/a" => {
                if let Some((link, from)) = href.take()
                    && !out[from..].contains(link.trim_end_matches('/'))
                {
                    out.push_str(&format!(" ({link})"));
                }
            }
            _ => {}
        }
    }
    push_text(&mut out, rest);
    let lines: Vec<&str> = out.lines().map(str::trim).collect();
    let mut text = lines.join("\n");
    while text.contains("\n\n\n") {
        text = text.replace("\n\n\n", "\n\n");
    }
    text.trim().to_string()
}

/// The web address in an `<a>` tag.
fn link(tag: &str) -> Option<String> {
    let at = tag.to_ascii_lowercase().find("href=")? + "href=".len();
    let value = &tag[at..];
    let quote = value.chars().next().filter(|c| "\"'".contains(*c))?;
    let value = unescape(value[1..].split(quote).next()?);
    value.starts_with("http").then_some(value)
}

/// Text between tags: any run of white space is one space.
fn push_text(out: &mut String, text: &str) {
    for c in unescape(text).chars() {
        // A no-break space too: it is what editors put for a second space.
        if !c.is_whitespace() {
            out.push(c);
        } else if !out.is_empty() && !out.ends_with([' ', '\n']) {
            out.push(' ');
        }
    }
}

/// Replaces the entities that a note's text can need.
fn unescape(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        // The longest is "&#x10ffff;".
        let end = rest.bytes().take(10).position(|b| b == b';');
        let known = end.and_then(|end| {
            let c = match &rest[1..end] {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                "nbsp" => '\u{a0}',
                code => {
                    let code = code.strip_prefix('#')?;
                    let n = match code.strip_prefix(['x', 'X']) {
                        Some(hex) => u32::from_str_radix(hex, 16),
                        None => code.parse(),
                    };
                    char::from_u32(n.ok()?).filter(|c| *c != '\0')?
                }
            };
            Some((c, end))
        });
        match known {
            Some((c, end)) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out + rest
}

#[cfg(test)]
mod tests {
    use super::*;

    const LA: Tz = chrono_tz::America::Los_Angeles;
    const BERLIN: Tz = chrono_tz::Europe::Berlin;
    const TOKYO: Tz = chrono_tz::Asia::Tokyo;
    const AUCKLAND: Tz = chrono_tz::Pacific::Auckland;
    const HONOLULU: Tz = chrono_tz::Pacific::Honolulu;

    fn moment(date_time: &str, zone: &str) -> Moment {
        Moment {
            date_time: date_time.into(),
            time_zone: Some(zone.into()),
        }
    }

    fn d(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    #[test]
    fn a_due_day_stays_that_day_east_and_west_of_utc() {
        let ninth = Some(d("2026-07-09"));
        for (at, zone, here) in [
            // Midnight in a named zone, whatever this device's own is.
            ("2026-07-09T00:00:00.0000000", "UTC", LA),
            ("2026-07-09T00:00:00.0000000", "UTC", TOKYO),
            (
                "2026-07-09T00:00:00.0000000",
                "Pacific Standard Time",
                TOKYO,
            ),
            ("2026-07-09T00:00:00.0000000", "Tokyo Standard Time", LA),
            ("2026-07-09T00:00:00.0000000", "Made Up Time", LA),
            // The account's midnight in UTC, in the zone of this device.
            ("2026-07-09T07:00:00.0000000", "UTC", LA),
            ("2026-07-08T22:00:00.0000000", "UTC", BERLIN),
            ("2026-07-08T15:00:00.0000000", "UTC", TOKYO),
            ("2026-07-08T12:00:00.0000000", "UTC", AUCKLAND),
            ("2026-07-09T10:00:00.0000000", "UTC", HONOLULU),
            // And in another one.
            ("2026-07-09T07:00:00.0000000", "UTC", TOKYO),
            ("2026-07-08T22:00:00.0000000", "UTC", LA),
            ("2026-07-08T12:00:00.0000000", "UTC", LA),
            ("2026-07-09T10:00:00.0000000", "UTC", BERLIN),
        ] {
            assert_eq!(day(&moment(at, zone), here), ninth, "{at} {zone} {here}");
        }
        for bad in ["", "soon", "0001-01-01T00:00:00", "+99999-01-01T00:00:00"] {
            assert_eq!(day(&moment(bad, "UTC"), LA), None, "{bad}");
        }
    }

    #[test]
    fn reminders_are_instants_in_windows_and_iana_zones() {
        let want = "2026-07-09T16:30:00Z".parse().ok();
        for (at, zone) in [
            ("2026-07-09T16:30:00.0000000", "UTC"),
            ("2026-07-09T16:30:00Z", "utc"),
            ("2026-07-09T09:30:00.0000000", "Pacific Standard Time"),
            ("2026-07-09T09:30:00.0000000", "America/Los_Angeles"),
            ("2026-07-09T18:30:00.0000000", "W. Europe Standard Time"),
        ] {
            assert_eq!(instant(&moment(at, zone)), want, "{zone}");
        }
        let unknown = moment("2026-07-09T16:30:00", "Made Up Time");
        assert_eq!(instant(&unknown), None);
    }

    fn rule(pattern: &str, range: &str, due: &str) -> Option<String> {
        let json = format!(r#"{{"pattern":{pattern},"range":{range}}}"#);
        let r: Recurrence = serde_json::from_str(&json).unwrap();
        repeat_rule(&r, d(due)).map(|r| r.to_iter(Tz::UTC))
    }

    #[test]
    fn repeats_are_kept_only_when_velvet_gives_the_same_days() {
        const NO_END: &str = r#"{"type":"noEnd","startDate":"2026-07-06","endDate":"0001-01-01","numberOfOccurrences":0}"#;
        // 6 July 2026 is a Monday.
        for (pattern, want) in [
            (
                r#"{"type":"daily","interval":3,"month":0,"dayOfMonth":0,"daysOfWeek":[],"firstDayOfWeek":"sunday","index":"first"}"#,
                Some("FREQ=DAILY;INTERVAL=3"),
            ),
            (
                r#"{"type":"weekly","interval":1,"daysOfWeek":["monday","friday"],"firstDayOfWeek":"sunday"}"#,
                Some("FREQ=WEEKLY;INTERVAL=1;BYDAY=MO,FR"),
            ),
            (
                r#"{"type":"weekly","interval":2,"daysOfWeek":["monday","friday"],"firstDayOfWeek":"sunday"}"#,
                Some("FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,FR"),
            ),
            // Its Sunday is the day before that Monday; Velvet's is six days later.
            (
                r#"{"type":"weekly","interval":2,"daysOfWeek":["sunday","monday"],"firstDayOfWeek":"sunday"}"#,
                None,
            ),
            (
                r#"{"type":"weekly","interval":2,"daysOfWeek":["sunday","monday"],"firstDayOfWeek":"monday"}"#,
                Some("FREQ=WEEKLY;INTERVAL=2;BYDAY=SU,MO"),
            ),
            (
                r#"{"type":"weekly","interval":1,"daysOfWeek":["someday"]}"#,
                None,
            ),
            (
                r#"{"type":"absoluteMonthly","interval":2,"dayOfMonth":6}"#,
                Some("FREQ=MONTHLY;INTERVAL=2;BYMONTHDAY=6"),
            ),
            (r#"{"type":"absoluteMonthly","interval":1}"#, None),
            // To Do has it on the last day of a shorter month too.
            (
                r#"{"type":"absoluteMonthly","interval":1,"dayOfMonth":31}"#,
                Some("FREQ=MONTHLY;INTERVAL=1;BYMONTHDAY=28,29,30,31;BYSETPOS=-1"),
            ),
            (
                r#"{"type":"relativeMonthly","interval":1,"daysOfWeek":["monday"],"index":"first"}"#,
                Some("FREQ=MONTHLY;INTERVAL=1;BYDAY=1MO"),
            ),
            (
                r#"{"type":"relativeMonthly","interval":1,"daysOfWeek":["monday"],"index":"last"}"#,
                Some("FREQ=MONTHLY;INTERVAL=1;BYDAY=-1MO"),
            ),
            (
                r#"{"type":"relativeMonthly","interval":1,"daysOfWeek":["monday","tuesday"],"index":"first"}"#,
                None,
            ),
            (
                r#"{"type":"absoluteYearly","interval":1,"dayOfMonth":6,"month":7}"#,
                Some("FREQ=YEARLY;INTERVAL=1"),
            ),
            (
                r#"{"type":"absoluteYearly","interval":1,"dayOfMonth":7,"month":7}"#,
                None,
            ),
            (
                r#"{"type":"relativeYearly","interval":1,"daysOfWeek":["monday"],"index":"first","month":7}"#,
                None,
            ),
            (r#"{"type":"daily","interval":0}"#, None),
            (r#"{"type":"hourly","interval":1}"#, None),
        ] {
            assert_eq!(
                rule(pattern, NO_END, "2026-07-06").as_deref(),
                want,
                "{pattern}"
            );
        }

        let daily = r#"{"type":"daily","interval":1}"#;
        for (range, want) in [
            ("null", Some("FREQ=DAILY;INTERVAL=1")),
            (
                r#"{"type":"endDate","startDate":"2026-07-01","endDate":"2026-07-31"}"#,
                Some("FREQ=DAILY;INTERVAL=1;UNTIL=20260731T235959Z"),
            ),
            (
                r#"{"type":"endDate","startDate":"2026-07-01","endDate":"2026-07-05"}"#,
                None,
            ),
            (
                r#"{"type":"numbered","startDate":"2026-07-06","numberOfOccurrences":5}"#,
                Some("FREQ=DAILY;INTERVAL=1;COUNT=5"),
            ),
            // Some of the five are done.
            (
                r#"{"type":"numbered","startDate":"2026-07-01","numberOfOccurrences":5}"#,
                None,
            ),
        ] {
            assert_eq!(rule(daily, range, "2026-07-06").as_deref(), want, "{range}");
        }
    }

    #[test]
    fn html_becomes_plain_text() {
        for (html, text) in [
            ("plain", "plain"),
            ("one<br>two<br/>three", "one\ntwo\nthree"),
            (
                "<html><head><title>x</title><style>p{color:red}</style></head>\r\n<body>\r\n<p>One  two</p>\r\n<p>Three</p></body></html>",
                "One two\nThree",
            ),
            ("<div>a</div><div><br></div><div>b</div>", "a\n\nb"),
            ("<ul><li>Milk</li><li>Eggs</li></ul>", "- Milk\n- Eggs"),
            (
                "a &amp; b &lt;c&gt; &#39;d&#x27; &nbsp;e &unknown; &",
                "a & b <c> 'd' e &unknown; &",
            ),
            ("1 < 2 and <b>bold</b><!-- no -->", "1 < 2 and bold"),
            (
                r#"See <a href="https://example.com/a?b=1&amp;c=2">the page</a>"#,
                "See the page (https://example.com/a?b=1&c=2)",
            ),
            (
                r#"<a href="https://example.com/">https://example.com</a>"#,
                "https://example.com",
            ),
            (r#"<a href="javascript:alert(1)">x</a>"#, "x"),
            ("<style>never closed", ""),
            ("<STYLE>a</b></Style>text", "text"),
            ("a <b never closed & b", "a <b never closed & b"),
            ("&#x1F600; &#x10ffff1; &é;", "😀 &#x10ffff1; &é;"),
            ("Größe <i>É</i> <", "Größe É <"),
        ] {
            assert_eq!(html_to_text(html), text, "{html}");
        }
    }
}
