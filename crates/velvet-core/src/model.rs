//! Shared vocabulary: domain types, view models and commands.

use chrono::{DateTime, NaiveDate, Utc, Weekday};
use serde::{Deserialize, Serialize};
use std::fmt;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct TaskId(pub Uuid);

impl fmt::Display for TaskId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0.hyphenated())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum ListKey {
    MyTasks,
    Named(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum SortMode {
    MyOrder,
    Date,
    Deadline,
    StarredRecently,
    Title,
    Priority,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum When {
    AllDay(NaiveDate),
    At(DateTime<Utc>),
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum Freq {
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum MonthlyBy {
    /// 1..=31; a shorter month has it on its last day.
    DayOfMonth(u8),
    /// `n` in 1..=4 or -1 (last).
    NthWeekday {
        n: i8,
        #[cfg_attr(feature = "ts", ts(as = "crate::ts::Weekday"))]
        weekday: Weekday,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum RepeatEnd {
    Never,
    On(NaiveDate),
    After(u32),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct RepeatRule {
    pub freq: Freq,
    pub interval: u32,
    #[cfg_attr(feature = "ts", ts(as = "Vec<crate::ts::Weekday>"))]
    pub weekdays: Vec<Weekday>,
    pub monthly: Option<MonthlyBy>,
    pub end: RepeatEnd,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum TaskStatus {
    Open,
    Completed,
    Deleted,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct TaskRecord {
    pub id: TaskId,
    pub title: String,
    pub details: String,
    pub list: ListKey,
    pub parent: Option<TaskId>,
    pub order: Option<String>,
    pub when: Option<When>,
    /// Date-only; never repeats and never reminds.
    pub deadline: Option<NaiveDate>,
    pub starred_at: Option<DateTime<Utc>>,
    pub status: TaskStatus,
    /// Derived from `iter` when Velvet can represent it.
    pub repeat: Option<RepeatRule>,
    /// Taskwarrior's `iter`: the RRULE (or shorthand) text, as stored. Empty
    /// when the status says that the task repeats but a merge took its rule.
    pub iter: Option<String>,
    /// Taskwarrior's `iter_type`: `fixed`, `fixed+` or `chained`, as stored.
    pub iter_type: Option<String>,
    /// Taskwarrior's `iter_count`, the 1-based index of this instance; 1 when absent.
    pub iter_count: u32,
    /// Taskwarrior's `wait`: the task is hidden until then.
    pub wait: Option<DateTime<Utc>>,
    pub entry: Option<DateTime<Utc>>,
    pub completed_at: Option<DateTime<Utc>>,
    pub completed_with: Option<TaskId>,
    /// When the series was deleted at this occurrence ([`crate::keys::SERIES_END`]).
    pub series_end: Option<DateTime<Utc>>,
    pub google_id: Option<String>,
    /// "Keep reminding": every this many minutes until done, from the date on.
    pub nag: Option<u32>,
    /// Taskwarrior's `priority`, as stored: `H`, `M`, `L` or a value of the user's own.
    pub priority: Option<String>,
    /// Its tags (Taskwarrior's `tag_<name>` keys) in alphabetical order,
    /// without `starred`, which is the star.
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ListRecord {
    pub uuid: Uuid,
    pub name: String,
    pub order: Option<String>,
    pub sort: SortMode,
    pub deleted: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct MetaRecord {
    pub schema: u32,
    pub my_tasks_name: Option<String>,
    pub my_tasks_order: Option<String>,
    pub my_tasks_sort: SortMode,
    /// Starred's sort; never `MyOrder`, as there is no order across lists.
    pub starred_sort: SortMode,
}

impl Default for MetaRecord {
    fn default() -> Self {
        MetaRecord {
            schema: crate::keys::SCHEMA_VERSION,
            my_tasks_name: None,
            my_tasks_order: None,
            my_tasks_sort: SortMode::MyOrder,
            starred_sort: SortMode::StarredRecently,
        }
    }
}

// ---- view models ----

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ListSummary {
    pub key: ListKey,
    pub name: String,
    pub sort: SortMode,
    pub open_count: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct TagSummary {
    pub name: String,
    /// The open tasks with it, hidden (waiting) ones too.
    pub open_count: usize,
    /// The open and completed tasks with it.
    pub total_count: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct TaskItem {
    pub id: TaskId,
    pub title: String,
    pub details: String,
    pub list: ListKey,
    pub parent: Option<TaskId>,
    pub when: Option<When>,
    /// An open task whose date has passed: a timed one from its time on, an
    /// all-day one from the next day.
    pub overdue: bool,
    pub deadline: Option<NaiveDate>,
    pub starred: bool,
    pub completed: bool,
    pub completed_at: Option<DateTime<Utc>>,
    pub repeat: Option<RepeatRule>,
    /// The raw `iter` text of an open repeating task whose rule Velvet can't
    /// represent (a Taskwarrior shorthand such as `every monday`); `repeat` is
    /// `None` then.
    pub repeat_text: Option<String>,
    /// On a completed repeating task: the date of its successor while that is open.
    pub next: Option<When>,
    /// Keeps reminding every this many minutes until done; `None` without a date.
    pub nag: Option<u32>,
    /// Taskwarrior's `priority`, as stored: `H`, `M`, `L` or a value of the user's own.
    pub priority: Option<String>,
    /// In alphabetical order, without `starred`, which is the star.
    pub tags: Vec<String>,
    pub created: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct TaskNode {
    pub task: TaskItem,
    pub subtasks: Vec<TaskItem>,
    /// The task's open subtasks, which completing it completes too: those in
    /// `subtasks`, and also waiting ones and ones in other lists.
    pub open_subtasks: u32,
    /// The task has a subtask that isn't deleted (open or completed, in any
    /// list), so it can't repeat.
    pub has_subtasks: bool,
    /// Set on the first node of each group, when the list is sorted by date,
    /// deadline or priority; `None` otherwise.
    pub heading: Option<Heading>,
}

/// A group of a list sorted by date, deadline or priority.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum Heading {
    Past,
    Today,
    Tomorrow,
    On(NaiveDate),
    NoDate,
    NoDeadline,
    /// The priority as stored (`H`, `M`, `L` or a value of the user's own);
    /// `None` is No priority.
    Priority(Option<String>),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ListView {
    pub list: ListSummary,
    pub open: Vec<TaskNode>,
    pub completed: Vec<TaskItem>,
}

/// The open starred tasks of every list, in Starred's sort. Flat: a starred
/// subtask is a node of its own, so `subtasks` is always empty.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct StarredView {
    pub sort: SortMode,
    pub open: Vec<TaskNode>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Reminder {
    pub task: TaskId,
    pub title: String,
    pub fire_at: DateTime<Utc>,
    pub all_day: bool,
    /// The task keeps reminding every this many minutes from `fire_at` on.
    #[serde(default)]
    pub nag: Option<u32>,
}

/// A task that keeps reminding until it is done.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Nag {
    pub task: TaskId,
    pub title: String,
    /// The time of the occurrence it is for.
    pub fire_at: DateTime<Utc>,
    /// The first reminder: `fire_at`, or later if the task was waiting then.
    pub start: DateTime<Utc>,
    /// Minutes from one reminder to the next, counted from `start`.
    pub every: u32,
    /// When the repeat moves on to its next occurrence; `None` until done.
    pub until: Option<DateTime<Utc>>,
    pub all_day: bool,
}

/// What a device that can keep reminding arms: see [`crate::views::reminder_set`].
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ReminderSet {
    /// The reminders to show once.
    pub once: Vec<Reminder>,
    pub nags: Vec<Nag>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ImportReport {
    pub lists_created: usize,
    pub tasks_created: usize,
    pub tasks_updated: usize,
    pub skipped: usize,
    /// Distinct titles of imported tasks that were repeating in Google, sorted.
    pub repeats: Vec<String>,
}

// ---- commands ----

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct NewTask {
    pub list: ListKey,
    pub parent: Option<TaskId>,
    pub title: String,
    pub details: String,
    pub when: Option<When>,
    pub deadline: Option<NaiveDate>,
    pub starred: bool,
    pub repeat: Option<RepeatRule>,
    /// Keep reminding every this many minutes; needs `when`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub nag: Option<u32>,
    /// `H`, `M` or `L`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub priority: Option<String>,
    /// See [`crate::tags::check_tag`] for the names it takes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(optional, as = "Option<Vec<String>>"))]
    pub tags: Vec<String>,
}

/// Tri-state over JSON: absent = unchanged (`None`), `null` = clear
/// (`Some(None)`), a value = set (`Some(Some(v))`).
fn double_option<'de, T, D>(d: D) -> std::result::Result<Option<Option<T>>, D::Error>
where
    T: Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    Option::<T>::deserialize(d).map(Some)
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct TaskPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub details: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "double_option"
    )]
    #[cfg_attr(feature = "ts", ts(optional = nullable, as = "Option<When>"))]
    pub when: Option<Option<When>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "double_option"
    )]
    #[cfg_attr(feature = "ts", ts(optional = nullable, as = "Option<NaiveDate>"))]
    pub deadline: Option<Option<NaiveDate>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub starred: Option<bool>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "double_option"
    )]
    #[cfg_attr(feature = "ts", ts(optional = nullable, as = "Option<RepeatRule>"))]
    pub repeat: Option<Option<RepeatRule>>,
    /// Keep reminding every this many minutes; needs a date.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "double_option"
    )]
    #[cfg_attr(feature = "ts", ts(optional = nullable, as = "Option<u32>"))]
    pub nag: Option<Option<u32>>,
    /// `H`, `M` or `L`.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "double_option"
    )]
    #[cfg_attr(feature = "ts", ts(optional = nullable, as = "Option<String>"))]
    pub priority: Option<Option<String>>,
    /// Tags to add; one the task has already is left alone. Only the tags named
    /// here and in `remove_tags` change, so another device's changes stay.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(optional, as = "Option<Vec<String>>"))]
    pub add_tags: Vec<String>,
    /// Tags to remove, as the task has them; others are left alone.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(optional, as = "Option<Vec<String>>"))]
    pub remove_tags: Vec<String>,
}

/// `after == None` means first position.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct MoveTo {
    pub list: ListKey,
    pub parent: Option<TaskId>,
    pub after: Option<TaskId>,
}

#[cfg(test)]
mod patch_tests {
    use super::*;

    #[test]
    fn patch_is_tri_state_over_json() {
        let absent: TaskPatch = serde_json::from_str("{}").unwrap();
        assert_eq!(absent.when, None);
        let clear: TaskPatch = serde_json::from_str(r#"{"when":null}"#).unwrap();
        assert_eq!(clear.when, Some(None));
        let d = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let set: TaskPatch = serde_json::from_str(r#"{"when":{"AllDay":"2026-12-03"}}"#).unwrap();
        assert_eq!(set.when, Some(Some(When::AllDay(d))));
        for p in [absent, clear, set] {
            let back: TaskPatch =
                serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
            assert_eq!(back, p);
        }
        let only_title: TaskPatch = serde_json::from_str(r#"{"title":"x"}"#).unwrap();
        assert_eq!(
            serde_json::to_string(&only_title).unwrap(),
            r#"{"title":"x"}"#
        );
    }
}
