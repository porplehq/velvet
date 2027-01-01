//! Plain data types crossing the Dart boundary. Dates are `YYYY-MM-DD`
//! strings, instants are milliseconds since the epoch (UTC), ids are uuid
//! strings. Conversions into core types are fallible (`invalid_input`).

use chrono::{DateTime, NaiveDate, Utc};
use std::str::FromStr;
use velvet_core as core;
use velvet_core::VelvetError;
use velvet_core::engine::{Command, CommandOutput};
use velvet_core::import::ImportOptions;

/// The error every fallible bridge function returns. `kind` is
/// `VelvetError::kind()`. `code` tells refusals apart (as the web's error
/// body does): the server's code on an `account` error (`wrong_password`,
/// `account_disabled`, `http_404`, ...), and `other_tasks` or
/// `choose_join` for the core's rejoin and join refusals.
#[derive(Debug, Clone, PartialEq)]
pub struct BridgeError {
    pub kind: String,
    pub message: String,
    pub code: Option<String>,
}

impl std::fmt::Display for BridgeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.kind, self.message)
    }
}

impl std::error::Error for BridgeError {}

impl From<VelvetError> for BridgeError {
    fn from(e: VelvetError) -> Self {
        BridgeError {
            kind: e.kind().to_string(),
            message: e.to_string(),
            code: e.code().map(str::to_string),
        }
    }
}

/// The core's `SyncProblem`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncProblemDto {
    Offline,
    SignedOut,
    Rejected,
    HistoryMismatch,
    EmailUnconfirmed,
    RotationInProgress,
    RotationUnfinished,
    SubscriptionRequired,
    SubscriptionLapsed,
    Disabled,
    UpdateRequired,
    Error,
}

impl From<core::problem::SyncProblem> for SyncProblemDto {
    fn from(p: core::problem::SyncProblem) -> Self {
        use core::problem::SyncProblem as P;
        match p {
            P::Offline => SyncProblemDto::Offline,
            P::SignedOut => SyncProblemDto::SignedOut,
            P::Rejected => SyncProblemDto::Rejected,
            P::HistoryMismatch => SyncProblemDto::HistoryMismatch,
            P::EmailUnconfirmed => SyncProblemDto::EmailUnconfirmed,
            P::RotationInProgress => SyncProblemDto::RotationInProgress,
            P::RotationUnfinished => SyncProblemDto::RotationUnfinished,
            P::SubscriptionRequired => SyncProblemDto::SubscriptionRequired,
            P::SubscriptionLapsed => SyncProblemDto::SubscriptionLapsed,
            P::Disabled => SyncProblemDto::Disabled,
            P::UpdateRequired => SyncProblemDto::UpdateRequired,
            P::Error => SyncProblemDto::Error,
        }
    }
}

/// The core's `SyncFailure`. `restored`: with `SignedOut`, the server was
/// restored to before this device's key. `account_now`: the account's client
/// id, when the server said it isn't this device's. `message`: what to show
/// instead of the app's own words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncFailureDto {
    pub problem: SyncProblemDto,
    pub restored: bool,
    pub account_now: Option<String>,
    pub message: Option<String>,
}

impl From<core::problem::SyncFailure> for SyncFailureDto {
    fn from(f: core::problem::SyncFailure) -> Self {
        SyncFailureDto {
            problem: f.problem.into(),
            restored: f.restored,
            account_now: f.account_now.map(|id| id.to_string()),
            message: f.message,
        }
    }
}

pub type BridgeResult<T> = Result<T, BridgeError>;

pub(crate) fn invalid(msg: impl std::fmt::Display) -> BridgeError {
    VelvetError::InvalidInput(msg.to_string()).into()
}

pub(crate) fn parse_date(s: &str) -> BridgeResult<NaiveDate> {
    NaiveDate::from_str(s).map_err(|e| invalid(format!("bad date {s:?}: {e}")))
}

pub(crate) fn parse_uuid(s: &str) -> BridgeResult<uuid::Uuid> {
    uuid::Uuid::parse_str(s).map_err(|e| invalid(format!("bad id {s:?}: {e}")))
}

pub(crate) fn parse_task_id(s: &str) -> BridgeResult<core::TaskId> {
    parse_uuid(s).map(core::TaskId)
}

pub(crate) fn parse_tz(s: &str) -> BridgeResult<chrono_tz::Tz> {
    s.parse::<chrono_tz::Tz>()
        .map_err(|_| invalid(format!("unknown time zone {s:?}")))
}

pub(crate) fn instant(ms: i64) -> BridgeResult<DateTime<Utc>> {
    DateTime::from_timestamp_millis(ms).ok_or_else(|| invalid("timestamp out of range"))
}

fn opt<T, U>(v: Option<T>, f: impl FnOnce(T) -> BridgeResult<U>) -> BridgeResult<Option<U>> {
    v.map(f).transpose()
}

// ---- small enums ----

#[derive(Debug, Clone, PartialEq)]
pub enum ListKeyDto {
    MyTasks,
    Named(String),
}

impl From<ListKeyDto> for core::ListKey {
    fn from(k: ListKeyDto) -> Self {
        match k {
            ListKeyDto::MyTasks => core::ListKey::MyTasks,
            ListKeyDto::Named(n) => core::ListKey::Named(n),
        }
    }
}

impl From<core::ListKey> for ListKeyDto {
    fn from(k: core::ListKey) -> Self {
        match k {
            core::ListKey::MyTasks => ListKeyDto::MyTasks,
            core::ListKey::Named(n) => ListKeyDto::Named(n),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SortModeDto {
    MyOrder,
    Date,
    Deadline,
    StarredRecently,
    Title,
    Priority,
}

impl From<SortModeDto> for core::SortMode {
    fn from(s: SortModeDto) -> Self {
        match s {
            SortModeDto::MyOrder => core::SortMode::MyOrder,
            SortModeDto::Date => core::SortMode::Date,
            SortModeDto::Deadline => core::SortMode::Deadline,
            SortModeDto::StarredRecently => core::SortMode::StarredRecently,
            SortModeDto::Title => core::SortMode::Title,
            SortModeDto::Priority => core::SortMode::Priority,
        }
    }
}

impl From<core::SortMode> for SortModeDto {
    fn from(s: core::SortMode) -> Self {
        match s {
            core::SortMode::MyOrder => SortModeDto::MyOrder,
            core::SortMode::Date => SortModeDto::Date,
            core::SortMode::Deadline => SortModeDto::Deadline,
            core::SortMode::StarredRecently => SortModeDto::StarredRecently,
            core::SortMode::Title => SortModeDto::Title,
            core::SortMode::Priority => SortModeDto::Priority,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum WhenDto {
    /// `YYYY-MM-DD`.
    AllDay(String),
    /// Milliseconds since the epoch, UTC.
    At(i64),
}

impl TryFrom<WhenDto> for core::When {
    type Error = BridgeError;
    fn try_from(w: WhenDto) -> BridgeResult<Self> {
        Ok(match w {
            WhenDto::AllDay(d) => core::When::AllDay(parse_date(&d)?),
            WhenDto::At(ms) => core::When::At(instant(ms)?),
        })
    }
}

impl From<core::When> for WhenDto {
    fn from(w: core::When) -> Self {
        match w {
            core::When::AllDay(d) => WhenDto::AllDay(d.to_string()),
            core::When::At(t) => WhenDto::At(t.timestamp_millis()),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FreqDto {
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

impl From<FreqDto> for core::Freq {
    fn from(f: FreqDto) -> Self {
        match f {
            FreqDto::Daily => core::Freq::Daily,
            FreqDto::Weekly => core::Freq::Weekly,
            FreqDto::Monthly => core::Freq::Monthly,
            FreqDto::Yearly => core::Freq::Yearly,
        }
    }
}

impl From<core::Freq> for FreqDto {
    fn from(f: core::Freq) -> Self {
        match f {
            core::Freq::Daily => FreqDto::Daily,
            core::Freq::Weekly => FreqDto::Weekly,
            core::Freq::Monthly => FreqDto::Monthly,
            core::Freq::Yearly => FreqDto::Yearly,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WeekdayDto {
    Mon,
    Tue,
    Wed,
    Thu,
    Fri,
    Sat,
    Sun,
}

impl From<WeekdayDto> for chrono::Weekday {
    fn from(w: WeekdayDto) -> Self {
        match w {
            WeekdayDto::Mon => chrono::Weekday::Mon,
            WeekdayDto::Tue => chrono::Weekday::Tue,
            WeekdayDto::Wed => chrono::Weekday::Wed,
            WeekdayDto::Thu => chrono::Weekday::Thu,
            WeekdayDto::Fri => chrono::Weekday::Fri,
            WeekdayDto::Sat => chrono::Weekday::Sat,
            WeekdayDto::Sun => chrono::Weekday::Sun,
        }
    }
}

impl From<chrono::Weekday> for WeekdayDto {
    fn from(w: chrono::Weekday) -> Self {
        match w {
            chrono::Weekday::Mon => WeekdayDto::Mon,
            chrono::Weekday::Tue => WeekdayDto::Tue,
            chrono::Weekday::Wed => WeekdayDto::Wed,
            chrono::Weekday::Thu => WeekdayDto::Thu,
            chrono::Weekday::Fri => WeekdayDto::Fri,
            chrono::Weekday::Sat => WeekdayDto::Sat,
            chrono::Weekday::Sun => WeekdayDto::Sun,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum MonthlyByDto {
    DayOfMonth(u8),
    /// `n` in 1..=4 or -1 (last).
    NthWeekday {
        n: i8,
        weekday: WeekdayDto,
    },
}

impl From<MonthlyByDto> for core::MonthlyBy {
    fn from(m: MonthlyByDto) -> Self {
        match m {
            MonthlyByDto::DayOfMonth(d) => core::MonthlyBy::DayOfMonth(d),
            MonthlyByDto::NthWeekday { n, weekday } => core::MonthlyBy::NthWeekday {
                n,
                weekday: weekday.into(),
            },
        }
    }
}

impl From<core::MonthlyBy> for MonthlyByDto {
    fn from(m: core::MonthlyBy) -> Self {
        match m {
            core::MonthlyBy::DayOfMonth(d) => MonthlyByDto::DayOfMonth(d),
            core::MonthlyBy::NthWeekday { n, weekday } => MonthlyByDto::NthWeekday {
                n,
                weekday: weekday.into(),
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum RepeatEndDto {
    Never,
    /// `YYYY-MM-DD`.
    On(String),
    After(u32),
}

impl TryFrom<RepeatEndDto> for core::RepeatEnd {
    type Error = BridgeError;
    fn try_from(e: RepeatEndDto) -> BridgeResult<Self> {
        Ok(match e {
            RepeatEndDto::Never => core::RepeatEnd::Never,
            RepeatEndDto::On(d) => core::RepeatEnd::On(parse_date(&d)?),
            RepeatEndDto::After(n) => core::RepeatEnd::After(n),
        })
    }
}

impl From<core::RepeatEnd> for RepeatEndDto {
    fn from(e: core::RepeatEnd) -> Self {
        match e {
            core::RepeatEnd::Never => RepeatEndDto::Never,
            core::RepeatEnd::On(d) => RepeatEndDto::On(d.to_string()),
            core::RepeatEnd::After(n) => RepeatEndDto::After(n),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct RepeatRuleDto {
    pub freq: FreqDto,
    pub interval: u32,
    pub weekdays: Vec<WeekdayDto>,
    pub monthly: Option<MonthlyByDto>,
    pub end: RepeatEndDto,
}

impl TryFrom<RepeatRuleDto> for core::RepeatRule {
    type Error = BridgeError;
    fn try_from(r: RepeatRuleDto) -> BridgeResult<Self> {
        Ok(core::RepeatRule {
            freq: r.freq.into(),
            interval: r.interval,
            weekdays: r.weekdays.into_iter().map(Into::into).collect(),
            monthly: r.monthly.map(Into::into),
            end: r.end.try_into()?,
        })
    }
}

impl From<core::RepeatRule> for RepeatRuleDto {
    fn from(r: core::RepeatRule) -> Self {
        RepeatRuleDto {
            freq: r.freq.into(),
            interval: r.interval,
            weekdays: r.weekdays.into_iter().map(Into::into).collect(),
            monthly: r.monthly.map(Into::into),
            end: r.end.into(),
        }
    }
}

// ---- views ----

#[derive(Debug, Clone, PartialEq)]
pub struct ListSummaryDto {
    pub key: ListKeyDto,
    pub name: String,
    pub sort: SortModeDto,
    pub open_count: u32,
}

impl From<core::ListSummary> for ListSummaryDto {
    fn from(s: core::ListSummary) -> Self {
        ListSummaryDto {
            key: s.key.into(),
            name: s.name,
            sort: s.sort.into(),
            open_count: s.open_count as u32,
        }
    }
}

/// A tag and how many tasks have it: the open ones (hidden ones too), and the
/// open and completed ones together.
#[derive(Debug, Clone, PartialEq)]
pub struct TagSummaryDto {
    pub name: String,
    pub open_count: u32,
    pub total_count: u32,
}

impl From<core::TagSummary> for TagSummaryDto {
    fn from(t: core::TagSummary) -> Self {
        TagSummaryDto {
            name: t.name,
            open_count: t.open_count as u32,
            total_count: t.total_count as u32,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct TaskItemDto {
    pub id: String,
    pub title: String,
    pub details: String,
    pub list: ListKeyDto,
    pub parent: Option<String>,
    pub when: Option<WhenDto>,
    /// Open, and its date (or time) has passed.
    pub overdue: bool,
    pub deadline: Option<String>,
    pub starred: bool,
    pub completed: bool,
    pub completed_at: Option<i64>,
    pub repeat: Option<RepeatRuleDto>,
    /// The raw repeat text of a task whose rule Velvet can't represent
    /// (Taskwarrior shorthand such as `every monday`); `repeat` is `None` then.
    pub repeat_text: Option<String>,
    pub next: Option<WhenDto>,
    /// Keeps reminding every this many minutes until done.
    pub nag: Option<u32>,
    /// Taskwarrior's priority, as stored.
    pub priority: Option<String>,
    /// In alphabetical order, without `starred`, which is the star.
    pub tags: Vec<String>,
    pub created: Option<i64>,
}

impl From<core::TaskItem> for TaskItemDto {
    fn from(t: core::TaskItem) -> Self {
        TaskItemDto {
            id: t.id.to_string(),
            title: t.title,
            details: t.details,
            list: t.list.into(),
            parent: t.parent.map(|p| p.to_string()),
            when: t.when.map(Into::into),
            overdue: t.overdue,
            deadline: t.deadline.map(|d| d.to_string()),
            starred: t.starred,
            completed: t.completed,
            completed_at: t.completed_at.map(|c| c.timestamp_millis()),
            repeat: t.repeat.map(Into::into),
            repeat_text: t.repeat_text,
            next: t.next.map(Into::into),
            nag: t.nag,
            priority: t.priority,
            tags: t.tags,
            created: t.created.map(|c| c.timestamp_millis()),
        }
    }
}

#[cfg(test)]
impl TryFrom<TaskItemDto> for core::TaskItem {
    type Error = BridgeError;
    fn try_from(t: TaskItemDto) -> BridgeResult<Self> {
        Ok(core::TaskItem {
            id: parse_task_id(&t.id)?,
            title: t.title,
            details: t.details,
            list: t.list.into(),
            parent: opt(t.parent, |p| parse_task_id(&p))?,
            when: opt(t.when, core::When::try_from)?,
            overdue: t.overdue,
            deadline: opt(t.deadline, |d| parse_date(&d))?,
            starred: t.starred,
            completed: t.completed,
            completed_at: opt(t.completed_at, instant)?,
            repeat: opt(t.repeat, core::RepeatRule::try_from)?,
            repeat_text: t.repeat_text,
            next: opt(t.next, core::When::try_from)?,
            nag: t.nag,
            priority: t.priority,
            tags: t.tags,
            created: opt(t.created, instant)?,
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct TaskNodeDto {
    pub task: TaskItemDto,
    pub subtasks: Vec<TaskItemDto>,
    /// The open subtasks completing it completes too: those in `subtasks`,
    /// and also waiting ones and ones in other lists.
    pub open_subtasks: u32,
    /// It has a subtask that isn't deleted (open or completed, in any list),
    /// so it can't repeat.
    pub has_subtasks: bool,
    /// Set on the first node of each group (Date, Deadline and Priority sorts).
    pub heading: Option<HeadingDto>,
}

/// A group's heading.
#[derive(Debug, Clone, PartialEq)]
pub enum HeadingDto {
    Past,
    Today,
    Tomorrow,
    /// `YYYY-MM-DD`.
    On(String),
    NoDate,
    NoDeadline,
    /// The priority as stored; null is No priority.
    Priority(Option<String>),
}

impl From<core::Heading> for HeadingDto {
    fn from(h: core::Heading) -> Self {
        match h {
            core::Heading::Past => HeadingDto::Past,
            core::Heading::Today => HeadingDto::Today,
            core::Heading::Tomorrow => HeadingDto::Tomorrow,
            core::Heading::On(d) => HeadingDto::On(d.to_string()),
            core::Heading::NoDate => HeadingDto::NoDate,
            core::Heading::NoDeadline => HeadingDto::NoDeadline,
            core::Heading::Priority(p) => HeadingDto::Priority(p),
        }
    }
}

impl From<core::TaskNode> for TaskNodeDto {
    fn from(n: core::TaskNode) -> Self {
        TaskNodeDto {
            task: n.task.into(),
            subtasks: n.subtasks.into_iter().map(Into::into).collect(),
            open_subtasks: n.open_subtasks,
            has_subtasks: n.has_subtasks,
            heading: n.heading.map(Into::into),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ListViewDto {
    pub list: ListSummaryDto,
    pub open: Vec<TaskNodeDto>,
    pub completed: Vec<TaskItemDto>,
}

impl From<core::ListView> for ListViewDto {
    fn from(v: core::ListView) -> Self {
        ListViewDto {
            list: v.list.into(),
            open: v.open.into_iter().map(Into::into).collect(),
            completed: v.completed.into_iter().map(Into::into).collect(),
        }
    }
}

/// Starred in its sort (never My order); Date, Deadline and Priority set
/// headings.
#[derive(Debug, Clone, PartialEq)]
pub struct StarredViewDto {
    pub sort: SortModeDto,
    /// Flat: `subtasks` is always empty.
    pub open: Vec<TaskNodeDto>,
}

impl From<core::StarredView> for StarredViewDto {
    fn from(v: core::StarredView) -> Self {
        StarredViewDto {
            sort: v.sort.into(),
            open: v.open.into_iter().map(Into::into).collect(),
        }
    }
}

// ---- search ----

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SearchStatusDto {
    Open,
    Completed,
    Both,
}

impl From<SearchStatusDto> for core::search::SearchStatus {
    fn from(s: SearchStatusDto) -> Self {
        match s {
            SearchStatusDto::Open => core::search::SearchStatus::Open,
            SearchStatusDto::Completed => core::search::SearchStatus::Completed,
            SearchStatusDto::Both => core::search::SearchStatus::Both,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SearchInDto {
    Title,
    TitleAndDetails,
}

impl From<SearchInDto> for core::search::SearchIn {
    fn from(s: SearchInDto) -> Self {
        match s {
            SearchInDto::Title => core::search::SearchIn::Title,
            SearchInDto::TitleAndDetails => core::search::SearchIn::TitleAndDetails,
        }
    }
}

/// What to search for. `lists` null is every list. `priorities` finds tasks
/// with any of them (as stored; null among them is no priority), `tags` tasks
/// with any of those; null is every task.
#[derive(Debug, Clone, PartialEq)]
pub struct SearchQueryDto {
    pub text: String,
    pub status: SearchStatusDto,
    pub fields: SearchInDto,
    pub lists: Option<Vec<ListKeyDto>>,
    pub priorities: Option<Vec<Option<String>>>,
    pub tags: Option<Vec<String>>,
}

impl From<SearchQueryDto> for core::search::SearchQuery {
    fn from(q: SearchQueryDto) -> Self {
        core::search::SearchQuery {
            text: q.text,
            status: q.status.into(),
            fields: q.fields.into(),
            lists: q.lists.map(|ls| ls.into_iter().map(Into::into).collect()),
            priorities: q.priorities,
            tags: q.tags,
        }
    }
}

/// A matching task; `parent_title` on a subtask. `has_subtasks`: it has
/// subtasks (open or completed, in any list), so it can't repeat;
/// `open_subtasks`: the open ones, which completing it completes too.
#[derive(Debug, Clone, PartialEq)]
pub struct SearchHitDto {
    pub task: TaskItemDto,
    pub parent_title: Option<String>,
    pub has_subtasks: bool,
    pub open_subtasks: u32,
}

impl From<core::search::SearchHit> for SearchHitDto {
    fn from(h: core::search::SearchHit) -> Self {
        SearchHitDto {
            task: h.task.into(),
            parent_title: h.parent_title,
            has_subtasks: h.has_subtasks,
            open_subtasks: h.open_subtasks,
        }
    }
}

/// The matches in one list: `count` is open and completed together.
#[derive(Debug, Clone, PartialEq)]
pub struct SearchGroupDto {
    pub list: ListSummaryDto,
    pub count: u32,
    pub open: Vec<SearchHitDto>,
    pub completed: Vec<SearchHitDto>,
}

impl From<core::search::SearchGroup> for SearchGroupDto {
    fn from(g: core::search::SearchGroup) -> Self {
        SearchGroupDto {
            list: g.list.into(),
            count: u32::try_from(g.count).unwrap_or(u32::MAX),
            open: g.open.into_iter().map(Into::into).collect(),
            completed: g.completed.into_iter().map(Into::into).collect(),
        }
    }
}

/// The groups in the lists' order, and whether widening the status or the
/// fields would find more.
#[derive(Debug, Clone, PartialEq)]
pub struct SearchResultDto {
    pub groups: Vec<SearchGroupDto>,
    pub more_in_completed: bool,
    pub more_in_details: bool,
}

impl From<core::search::SearchResult> for SearchResultDto {
    fn from(r: core::search::SearchResult) -> Self {
        SearchResultDto {
            groups: r.groups.into_iter().map(Into::into).collect(),
            more_in_completed: r.more_in_completed,
            more_in_details: r.more_in_details,
        }
    }
}

// ---- agenda ----

/// What puts a row on its day: the task's date, or its deadline (on a day
/// other than its date's).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AgendaKindDto {
    Date,
    Deadline,
}

impl From<core::agenda::AgendaKind> for AgendaKindDto {
    fn from(k: core::agenda::AgendaKind) -> Self {
        match k {
            core::agenda::AgendaKind::Date => AgendaKindDto::Date,
            core::agenda::AgendaKind::Deadline => AgendaKindDto::Deadline,
        }
    }
}

/// One task on one day. `day` is `YYYY-MM-DD` (rows under Past keep theirs).
/// `has_subtasks` and `open_subtasks` as on [`SearchHitDto`].
#[derive(Debug, Clone, PartialEq)]
pub struct AgendaRowDto {
    pub kind: AgendaKindDto,
    pub day: String,
    pub task: TaskItemDto,
    pub list: ListKeyDto,
    pub list_name: String,
    pub parent_title: Option<String>,
    pub has_subtasks: bool,
    pub open_subtasks: u32,
}

impl From<core::agenda::AgendaRow> for AgendaRowDto {
    fn from(r: core::agenda::AgendaRow) -> Self {
        AgendaRowDto {
            kind: r.kind.into(),
            day: r.day.to_string(),
            task: r.task.into(),
            list: r.list.into(),
            list_name: r.list_name,
            parent_title: r.parent_title,
            has_subtasks: r.has_subtasks,
            open_subtasks: r.open_subtasks,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct AgendaDayDto {
    pub heading: HeadingDto,
    pub rows: Vec<AgendaRowDto>,
}

impl From<core::agenda::AgendaDay> for AgendaDayDto {
    fn from(d: core::agenda::AgendaDay) -> Self {
        AgendaDayDto {
            heading: d.heading.into(),
            rows: d.rows.into_iter().map(Into::into).collect(),
        }
    }
}

/// Past (if anything has passed), Today (always) and each later day with rows.
#[derive(Debug, Clone, PartialEq)]
pub struct AgendaViewDto {
    pub days: Vec<AgendaDayDto>,
}

impl From<core::agenda::AgendaView> for AgendaViewDto {
    fn from(v: core::agenda::AgendaView) -> Self {
        AgendaViewDto {
            days: v.days.into_iter().map(Into::into).collect(),
        }
    }
}

/// Open tasks only: every list's `completed` is empty.
#[derive(Debug, Clone, PartialEq)]
pub struct WidgetViewsDto {
    pub starred: StarredViewDto,
    pub lists: Vec<ListViewDto>,
    pub agenda: AgendaViewDto,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ReminderDto {
    pub task: String,
    pub title: String,
    /// Milliseconds since the epoch, UTC.
    pub fire_at: i64,
    pub all_day: bool,
    /// The task keeps reminding every this many minutes.
    pub nag: Option<u32>,
}

/// A task that keeps reminding until it is done. Times in milliseconds, UTC.
#[derive(Debug, Clone, PartialEq)]
pub struct NagDto {
    pub task: String,
    pub title: String,
    /// The time of the occurrence it is for.
    pub fire_at: i64,
    /// The first reminder; the others count from it.
    pub start: i64,
    /// Minutes between reminders.
    pub every: u32,
    /// When the repeat moves on to its next occurrence.
    pub until: Option<i64>,
    pub all_day: bool,
}

impl From<core::Nag> for NagDto {
    fn from(n: core::Nag) -> Self {
        NagDto {
            task: n.task.to_string(),
            title: n.title,
            fire_at: n.fire_at.timestamp_millis(),
            start: n.start.timestamp_millis(),
            every: n.every,
            until: n.until.map(|u| u.timestamp_millis()),
            all_day: n.all_day,
        }
    }
}

/// What to arm: `once` leaves out the reminders that a nag stands for.
#[derive(Debug, Clone, PartialEq)]
pub struct ReminderSetDto {
    pub once: Vec<ReminderDto>,
    pub nags: Vec<NagDto>,
}

impl From<core::ReminderSet> for ReminderSetDto {
    fn from(s: core::ReminderSet) -> Self {
        ReminderSetDto {
            once: s.once.into_iter().map(Into::into).collect(),
            nags: s.nags.into_iter().map(Into::into).collect(),
        }
    }
}

impl From<core::Reminder> for ReminderDto {
    fn from(r: core::Reminder) -> Self {
        ReminderDto {
            task: r.task.to_string(),
            title: r.title,
            fire_at: r.fire_at.timestamp_millis(),
            all_day: r.all_day,
            nag: r.nag,
        }
    }
}

impl TryFrom<ReminderDto> for core::Reminder {
    type Error = BridgeError;
    fn try_from(r: ReminderDto) -> BridgeResult<Self> {
        Ok(core::Reminder {
            task: parse_task_id(&r.task)?,
            title: r.title,
            fire_at: instant(r.fire_at)?,
            all_day: r.all_day,
            nag: r.nag,
        })
    }
}

// ---- commands ----

#[derive(Debug, Clone, PartialEq)]
pub struct NewTaskDto {
    pub list: ListKeyDto,
    pub parent: Option<String>,
    pub title: String,
    pub details: String,
    pub when: Option<WhenDto>,
    pub deadline: Option<String>,
    pub starred: bool,
    pub repeat: Option<RepeatRuleDto>,
    pub nag: Option<u32>,
    /// `H`, `M` or `L`.
    pub priority: Option<String>,
    pub tags: Vec<String>,
}

impl TryFrom<NewTaskDto> for core::model::NewTask {
    type Error = BridgeError;
    fn try_from(n: NewTaskDto) -> BridgeResult<Self> {
        Ok(core::model::NewTask {
            list: n.list.into(),
            parent: opt(n.parent, |p| parse_task_id(&p))?,
            title: n.title,
            details: n.details,
            when: opt(n.when, core::When::try_from)?,
            deadline: opt(n.deadline, |d| parse_date(&d))?,
            starred: n.starred,
            repeat: opt(n.repeat, core::RepeatRule::try_from)?,
            nag: n.nag,
            priority: n.priority,
            tags: n.tags,
        })
    }
}

#[cfg(test)]
impl From<core::model::NewTask> for NewTaskDto {
    fn from(n: core::model::NewTask) -> Self {
        NewTaskDto {
            list: n.list.into(),
            parent: n.parent.map(|p| p.to_string()),
            title: n.title,
            details: n.details,
            when: n.when.map(Into::into),
            deadline: n.deadline.map(|d| d.to_string()),
            starred: n.starred,
            repeat: n.repeat.map(Into::into),
            nag: n.nag,
            priority: n.priority,
            tags: n.tags,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub enum PatchWhen {
    #[default]
    Keep,
    Clear,
    Set(WhenDto),
}

#[derive(Debug, Clone, PartialEq, Default)]
pub enum PatchDate {
    #[default]
    Keep,
    Clear,
    /// `YYYY-MM-DD`.
    Set(String),
}

#[derive(Debug, Clone, PartialEq, Default)]
pub enum PatchRepeat {
    #[default]
    Keep,
    Clear,
    Set(RepeatRuleDto),
}

#[derive(Debug, Clone, PartialEq, Default)]
pub enum PatchNag {
    #[default]
    Keep,
    Clear,
    /// Minutes between reminders.
    Set(u32),
}

#[derive(Debug, Clone, PartialEq, Default)]
pub enum PatchPriority {
    #[default]
    Keep,
    Clear,
    /// `H`, `M` or `L`.
    Set(String),
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct TaskPatchDto {
    pub title: Option<String>,
    pub details: Option<String>,
    pub when: PatchWhen,
    pub deadline: PatchDate,
    pub starred: Option<bool>,
    pub repeat: PatchRepeat,
    pub nag: PatchNag,
    pub priority: PatchPriority,
    /// Tags to add; one the task has already is left alone.
    pub add_tags: Vec<String>,
    /// Tags to remove, as the task has them; others are left alone.
    pub remove_tags: Vec<String>,
}

impl TryFrom<TaskPatchDto> for core::TaskPatch {
    type Error = BridgeError;
    fn try_from(p: TaskPatchDto) -> BridgeResult<Self> {
        Ok(core::TaskPatch {
            title: p.title,
            details: p.details,
            when: match p.when {
                PatchWhen::Keep => None,
                PatchWhen::Clear => Some(None),
                PatchWhen::Set(w) => Some(Some(w.try_into()?)),
            },
            deadline: match p.deadline {
                PatchDate::Keep => None,
                PatchDate::Clear => Some(None),
                PatchDate::Set(d) => Some(Some(parse_date(&d)?)),
            },
            starred: p.starred,
            repeat: match p.repeat {
                PatchRepeat::Keep => None,
                PatchRepeat::Clear => Some(None),
                PatchRepeat::Set(r) => Some(Some(r.try_into()?)),
            },
            nag: match p.nag {
                PatchNag::Keep => None,
                PatchNag::Clear => Some(None),
                PatchNag::Set(m) => Some(Some(m)),
            },
            priority: match p.priority {
                PatchPriority::Keep => None,
                PatchPriority::Clear => Some(None),
                PatchPriority::Set(v) => Some(Some(v)),
            },
            add_tags: p.add_tags,
            remove_tags: p.remove_tags,
        })
    }
}

#[cfg(test)]
impl From<core::TaskPatch> for TaskPatchDto {
    fn from(p: core::TaskPatch) -> Self {
        TaskPatchDto {
            title: p.title,
            details: p.details,
            when: match p.when {
                None => PatchWhen::Keep,
                Some(None) => PatchWhen::Clear,
                Some(Some(w)) => PatchWhen::Set(w.into()),
            },
            deadline: match p.deadline {
                None => PatchDate::Keep,
                Some(None) => PatchDate::Clear,
                Some(Some(d)) => PatchDate::Set(d.to_string()),
            },
            starred: p.starred,
            repeat: match p.repeat {
                None => PatchRepeat::Keep,
                Some(None) => PatchRepeat::Clear,
                Some(Some(r)) => PatchRepeat::Set(r.into()),
            },
            nag: match p.nag {
                None => PatchNag::Keep,
                Some(None) => PatchNag::Clear,
                Some(Some(m)) => PatchNag::Set(m),
            },
            priority: match p.priority {
                None => PatchPriority::Keep,
                Some(None) => PatchPriority::Clear,
                Some(Some(v)) => PatchPriority::Set(v),
            },
            add_tags: p.add_tags,
            remove_tags: p.remove_tags,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct MoveToDto {
    pub list: ListKeyDto,
    pub parent: Option<String>,
    /// `None` means first position.
    pub after: Option<String>,
}

impl TryFrom<MoveToDto> for core::MoveTo {
    type Error = BridgeError;
    fn try_from(m: MoveToDto) -> BridgeResult<Self> {
        Ok(core::MoveTo {
            list: m.list.into(),
            parent: opt(m.parent, |p| parse_task_id(&p))?,
            after: opt(m.after, |p| parse_task_id(&p))?,
        })
    }
}

#[cfg(test)]
impl From<core::MoveTo> for MoveToDto {
    fn from(m: core::MoveTo) -> Self {
        MoveToDto {
            list: m.list.into(),
            parent: m.parent.map(|p| p.to_string()),
            after: m.after.map(|p| p.to_string()),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum CommandDto {
    CreateList {
        name: String,
    },
    RenameList {
        list: ListKeyDto,
        name: String,
    },
    DeleteList {
        list: ListKeyDto,
    },
    MoveList {
        list: ListKeyDto,
        to_index: u32,
    },
    SetListSort {
        list: ListKeyDto,
        sort: SortModeDto,
    },
    /// Renames a tag on every open and completed task: `Count` says how many.
    /// If the new name is a tag already, this fails with `duplicate_tag_name`
    /// unless `merge` is set.
    RenameTag {
        tag: String,
        name: String,
        merge: bool,
    },
    /// Removes a tag from every open and completed task: `Count` says how many.
    DeleteTag {
        tag: String,
    },
    /// Not `MyOrder`: there is no order across lists.
    SetStarredSort {
        sort: SortModeDto,
    },
    AddTask(NewTaskDto),
    UpdateTask {
        id: String,
        patch: TaskPatchDto,
    },
    MoveTask {
        id: String,
        to: MoveToDto,
    },
    Complete {
        id: String,
    },
    /// From a reminder that was for `fire_at` (epoch ms): does nothing once the
    /// task has moved on from that day.
    CompleteReminded {
        id: String,
        fire_at: i64,
    },
    Uncomplete {
        id: String,
    },
    DeleteTask {
        id: String,
    },
    DeleteCompleted {
        list: ListKeyDto,
    },
    Undo,
    ImportGoogle {
        json: String,
    },
    ExportJson,
    ExportTaskwarrior,
    PreviewTaskwarriorImport {
        json: String,
    },
    ImportTaskwarrior {
        json: String,
    },
    PreviewImport {
        source: ImportSourceDto,
        data: String,
        completed: bool,
    },
    ImportTasks {
        source: ImportSourceDto,
        data: String,
        completed: bool,
    },
}

impl TryFrom<CommandDto> for Command {
    type Error = BridgeError;
    fn try_from(c: CommandDto) -> BridgeResult<Self> {
        Ok(match c {
            CommandDto::CreateList { name } => Command::CreateList { name },
            CommandDto::RenameList { list, name } => Command::RenameList {
                list: list.into(),
                name,
            },
            CommandDto::DeleteList { list } => Command::DeleteList { list: list.into() },
            CommandDto::MoveList { list, to_index } => Command::MoveList {
                list: list.into(),
                to_index: to_index as usize,
            },
            CommandDto::SetListSort { list, sort } => Command::SetListSort {
                list: list.into(),
                sort: sort.into(),
            },
            CommandDto::SetStarredSort { sort } => Command::SetStarredSort { sort: sort.into() },
            CommandDto::RenameTag { tag, name, merge } => Command::RenameTag { tag, name, merge },
            CommandDto::DeleteTag { tag } => Command::DeleteTag { tag },
            CommandDto::AddTask(n) => Command::AddTask(n.try_into()?),
            CommandDto::UpdateTask { id, patch } => Command::UpdateTask {
                id: parse_task_id(&id)?,
                patch: patch.try_into()?,
            },
            CommandDto::MoveTask { id, to } => Command::MoveTask {
                id: parse_task_id(&id)?,
                to: to.try_into()?,
            },
            CommandDto::Complete { id } => Command::Complete {
                id: parse_task_id(&id)?,
            },
            CommandDto::CompleteReminded { id, fire_at } => Command::CompleteReminded {
                id: parse_task_id(&id)?,
                fire_at: instant(fire_at)?,
            },
            CommandDto::Uncomplete { id } => Command::Uncomplete {
                id: parse_task_id(&id)?,
            },
            CommandDto::DeleteTask { id } => Command::DeleteTask {
                id: parse_task_id(&id)?,
            },
            CommandDto::DeleteCompleted { list } => Command::DeleteCompleted { list: list.into() },
            CommandDto::Undo => Command::Undo,
            CommandDto::ImportGoogle { json } => Command::ImportGoogle { json },
            CommandDto::ExportJson => Command::ExportJson,
            CommandDto::ExportTaskwarrior => Command::ExportTaskwarrior,
            CommandDto::PreviewTaskwarriorImport { json } => {
                Command::PreviewTaskwarriorImport { json }
            }
            CommandDto::ImportTaskwarrior { json } => Command::ImportTaskwarrior { json },
            CommandDto::PreviewImport {
                source,
                data,
                completed,
            } => Command::PreviewImport {
                source: source.into(),
                data,
                options: ImportOptions { completed },
            },
            CommandDto::ImportTasks {
                source,
                data,
                completed,
            } => Command::ImportTasks {
                source: source.into(),
                data,
                options: ImportOptions { completed },
            },
        })
    }
}

#[cfg(test)]
impl From<Command> for CommandDto {
    fn from(c: Command) -> Self {
        match c {
            Command::CreateList { name } => CommandDto::CreateList { name },
            Command::RenameList { list, name } => CommandDto::RenameList {
                list: list.into(),
                name,
            },
            Command::DeleteList { list } => CommandDto::DeleteList { list: list.into() },
            Command::MoveList { list, to_index } => CommandDto::MoveList {
                list: list.into(),
                to_index: to_index as u32,
            },
            Command::SetListSort { list, sort } => CommandDto::SetListSort {
                list: list.into(),
                sort: sort.into(),
            },
            Command::SetStarredSort { sort } => CommandDto::SetStarredSort { sort: sort.into() },
            Command::RenameTag { tag, name, merge } => CommandDto::RenameTag { tag, name, merge },
            Command::DeleteTag { tag } => CommandDto::DeleteTag { tag },
            Command::AddTask(n) => CommandDto::AddTask(n.into()),
            Command::UpdateTask { id, patch } => CommandDto::UpdateTask {
                id: id.to_string(),
                patch: patch.into(),
            },
            Command::MoveTask { id, to } => CommandDto::MoveTask {
                id: id.to_string(),
                to: to.into(),
            },
            Command::Complete { id } => CommandDto::Complete { id: id.to_string() },
            Command::CompleteReminded { id, fire_at } => CommandDto::CompleteReminded {
                id: id.to_string(),
                fire_at: fire_at.timestamp_millis(),
            },
            Command::Uncomplete { id } => CommandDto::Uncomplete { id: id.to_string() },
            Command::DeleteTask { id } => CommandDto::DeleteTask { id: id.to_string() },
            Command::DeleteCompleted { list } => CommandDto::DeleteCompleted { list: list.into() },
            Command::Undo => CommandDto::Undo,
            Command::ImportGoogle { json } => CommandDto::ImportGoogle { json },
            Command::ExportJson => CommandDto::ExportJson,
            Command::ExportTaskwarrior => CommandDto::ExportTaskwarrior,
            Command::PreviewTaskwarriorImport { json } => {
                CommandDto::PreviewTaskwarriorImport { json }
            }
            Command::ImportTaskwarrior { json } => CommandDto::ImportTaskwarrior { json },
            Command::PreviewImport {
                source,
                data,
                options,
            } => CommandDto::PreviewImport {
                source: source.into(),
                data,
                completed: options.completed,
            },
            Command::ImportTasks {
                source,
                data,
                options,
            } => CommandDto::ImportTasks {
                source: source.into(),
                data,
                completed: options.completed,
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ImportReportDto {
    pub lists_created: u32,
    pub tasks_created: u32,
    pub tasks_updated: u32,
    pub skipped: u32,
    pub repeats: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TwImportPreviewDto {
    pub new_tasks: u32,
    pub already_present: u32,
    pub unreadable: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ImportSourceDto {
    MicrosoftToDo,
}

impl From<ImportSourceDto> for core::import::ImportSource {
    fn from(k: ImportSourceDto) -> Self {
        match k {
            ImportSourceDto::MicrosoftToDo => core::import::ImportSource::MicrosoftToDo,
        }
    }
}

impl From<core::import::ImportSource> for ImportSourceDto {
    fn from(k: core::import::ImportSource) -> Self {
        match k {
            core::import::ImportSource::MicrosoftToDo => ImportSourceDto::MicrosoftToDo,
        }
    }
}

/// See `ImportNoteKind` in the core.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ImportNoteKindDto {
    Repeat,
    Deadline,
    Date,
    Reminder,
    StartDate,
    Status,
    SubtasksInDetails,
    NewSubtasks,
    Attachments,
    Links,
    Tags,
    SharedLists,
    UnknownFields,
}

impl From<core::import::ImportNoteKind> for ImportNoteKindDto {
    fn from(k: core::import::ImportNoteKind) -> Self {
        match k {
            core::import::ImportNoteKind::Repeat => ImportNoteKindDto::Repeat,
            core::import::ImportNoteKind::Deadline => ImportNoteKindDto::Deadline,
            core::import::ImportNoteKind::Date => ImportNoteKindDto::Date,
            core::import::ImportNoteKind::Reminder => ImportNoteKindDto::Reminder,
            core::import::ImportNoteKind::StartDate => ImportNoteKindDto::StartDate,
            core::import::ImportNoteKind::Status => ImportNoteKindDto::Status,
            core::import::ImportNoteKind::SubtasksInDetails => ImportNoteKindDto::SubtasksInDetails,
            core::import::ImportNoteKind::NewSubtasks => ImportNoteKindDto::NewSubtasks,
            core::import::ImportNoteKind::Attachments => ImportNoteKindDto::Attachments,
            core::import::ImportNoteKind::Links => ImportNoteKindDto::Links,
            core::import::ImportNoteKind::Tags => ImportNoteKindDto::Tags,
            core::import::ImportNoteKind::SharedLists => ImportNoteKindDto::SharedLists,
            core::import::ImportNoteKind::UnknownFields => ImportNoteKindDto::UnknownFields,
        }
    }
}

#[cfg(test)]
impl From<ImportNoteKindDto> for core::import::ImportNoteKind {
    fn from(k: ImportNoteKindDto) -> Self {
        match k {
            ImportNoteKindDto::Repeat => core::import::ImportNoteKind::Repeat,
            ImportNoteKindDto::Deadline => core::import::ImportNoteKind::Deadline,
            ImportNoteKindDto::Date => core::import::ImportNoteKind::Date,
            ImportNoteKindDto::Reminder => core::import::ImportNoteKind::Reminder,
            ImportNoteKindDto::StartDate => core::import::ImportNoteKind::StartDate,
            ImportNoteKindDto::Status => core::import::ImportNoteKind::Status,
            ImportNoteKindDto::SubtasksInDetails => core::import::ImportNoteKind::SubtasksInDetails,
            ImportNoteKindDto::NewSubtasks => core::import::ImportNoteKind::NewSubtasks,
            ImportNoteKindDto::Attachments => core::import::ImportNoteKind::Attachments,
            ImportNoteKindDto::Links => core::import::ImportNoteKind::Links,
            ImportNoteKindDto::Tags => core::import::ImportNoteKind::Tags,
            ImportNoteKindDto::SharedLists => core::import::ImportNoteKind::SharedLists,
            ImportNoteKindDto::UnknownFields => core::import::ImportNoteKind::UnknownFields,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ImportNoteDto {
    pub kind: ImportNoteKindDto,
    pub items: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ImportSummaryDto {
    pub tasks: u32,
    pub lists: u32,
    pub lists_created: u32,
    pub already_present: u32,
    pub completed_left_out: u32,
    pub notes: Vec<ImportNoteDto>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum CommandOutputDto {
    Done,
    List(ListKeyDto),
    Task(String),
    Successor(Option<String>),
    Count(u32),
    Undone(bool),
    Import(ImportReportDto),
    Export(String),
    TwPreview(TwImportPreviewDto),
    Imported(ImportSummaryDto),
}

impl From<CommandOutput> for CommandOutputDto {
    fn from(o: CommandOutput) -> Self {
        match o {
            CommandOutput::Done => CommandOutputDto::Done,
            CommandOutput::List(k) => CommandOutputDto::List(k.into()),
            CommandOutput::Task(id) => CommandOutputDto::Task(id.to_string()),
            CommandOutput::Successor(id) => CommandOutputDto::Successor(id.map(|i| i.to_string())),
            CommandOutput::Count(n) => CommandOutputDto::Count(n as u32),
            CommandOutput::Undone(b) => CommandOutputDto::Undone(b),
            CommandOutput::Import(r) => CommandOutputDto::Import(ImportReportDto {
                lists_created: r.lists_created as u32,
                tasks_created: r.tasks_created as u32,
                tasks_updated: r.tasks_updated as u32,
                skipped: r.skipped as u32,
                repeats: r.repeats,
            }),
            CommandOutput::Export(s) => CommandOutputDto::Export(s),
            CommandOutput::TwPreview(p) => CommandOutputDto::TwPreview(TwImportPreviewDto {
                new_tasks: p.new_tasks as u32,
                already_present: p.already_present as u32,
                unreadable: p.unreadable,
            }),
            CommandOutput::Imported(s) => CommandOutputDto::Imported(ImportSummaryDto {
                tasks: s.tasks as u32,
                lists: s.lists as u32,
                lists_created: s.lists_created as u32,
                already_present: s.already_present as u32,
                completed_left_out: s.completed_left_out as u32,
                notes: s
                    .notes
                    .into_iter()
                    .map(|n| ImportNoteDto {
                        kind: n.kind.into(),
                        items: n.items,
                    })
                    .collect(),
            }),
        }
    }
}

// The reverse direction exists for round-trip tests only.
#[cfg(test)]
impl TryFrom<CommandOutputDto> for CommandOutput {
    type Error = BridgeError;
    fn try_from(o: CommandOutputDto) -> BridgeResult<Self> {
        Ok(match o {
            CommandOutputDto::Done => CommandOutput::Done,
            CommandOutputDto::List(k) => CommandOutput::List(k.into()),
            CommandOutputDto::Task(id) => CommandOutput::Task(parse_task_id(&id)?),
            CommandOutputDto::Successor(id) => {
                CommandOutput::Successor(opt(id, |i| parse_task_id(&i))?)
            }
            CommandOutputDto::Count(n) => CommandOutput::Count(n as usize),
            CommandOutputDto::Undone(b) => CommandOutput::Undone(b),
            CommandOutputDto::Import(r) => CommandOutput::Import(core::ImportReport {
                lists_created: r.lists_created as usize,
                tasks_created: r.tasks_created as usize,
                tasks_updated: r.tasks_updated as usize,
                skipped: r.skipped as usize,
                repeats: r.repeats,
            }),
            CommandOutputDto::Export(s) => CommandOutput::Export(s),
            CommandOutputDto::TwPreview(p) => {
                CommandOutput::TwPreview(core::tw_json::TwImportPreview {
                    new_tasks: p.new_tasks as usize,
                    already_present: p.already_present as usize,
                    unreadable: p.unreadable,
                })
            }
            CommandOutputDto::Imported(s) => CommandOutput::Imported(core::import::ImportSummary {
                tasks: s.tasks as usize,
                lists: s.lists as usize,
                lists_created: s.lists_created as usize,
                already_present: s.already_present as usize,
                completed_left_out: s.completed_left_out as usize,
                notes: s
                    .notes
                    .into_iter()
                    .map(|n| core::import::ImportNote {
                        kind: n.kind.into(),
                        items: n.items,
                    })
                    .collect(),
            }),
        })
    }
}

// ---- sync ----

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum JoinModeDto {
    Merge,
    KeepRemote,
    /// Same tasks, new history (after a key rotation): see `JoinMode::Rejoin`.
    Rejoin,
}

impl From<JoinModeDto> for core::join::JoinMode {
    fn from(m: JoinModeDto) -> Self {
        match m {
            JoinModeDto::Merge => core::join::JoinMode::Merge,
            JoinModeDto::KeepRemote => core::join::JoinMode::KeepRemote,
            JoinModeDto::Rejoin => core::join::JoinMode::Rejoin,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct JoinCheckDto {
    pub ask: bool,
    pub same_account: bool,
    pub remote_tasks: u32,
    pub local_tasks: u32,
}

impl From<core::join::JoinCheck> for JoinCheckDto {
    fn from(c: core::join::JoinCheck) -> Self {
        JoinCheckDto {
            ask: c.ask,
            same_account: c.same_account,
            remote_tasks: c.remote_tasks as u32,
            local_tasks: c.local_tasks as u32,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SyncResultDto {
    pub changed: bool,
    /// How many changes the server had lost and this device put back.
    pub put_back: u32,
    /// How many of this device's changes weren't added, as the account has
    /// newer ones.
    pub left_out: u32,
}

impl From<velvet_core::sync::SyncOutcome> for SyncResultDto {
    fn from(o: velvet_core::sync::SyncOutcome) -> Self {
        SyncResultDto {
            changed: o.changed,
            put_back: u32::try_from(o.put_back).unwrap_or(u32::MAX),
            left_out: u32::try_from(o.left_out).unwrap_or(u32::MAX),
        }
    }
}

/// What a server holds for an account ([`velvet_core::sync::probe`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ServerProbeDto {
    HasData,
    NoData,
    Refused,
    NotASyncServer,
    Unreachable,
}

impl From<velvet_core::sync::ServerProbe> for ServerProbeDto {
    fn from(p: velvet_core::sync::ServerProbe) -> Self {
        use velvet_core::sync::ServerProbe as P;
        match p {
            P::HasData => ServerProbeDto::HasData,
            P::NoData => ServerProbeDto::NoData,
            P::Refused => ServerProbeDto::Refused,
            P::NotASyncServer => ServerProbeDto::NotASyncServer,
            P::Unreachable => ServerProbeDto::Unreachable,
        }
    }
}

// ---- reminder plan ----

#[derive(Debug, Clone, PartialEq)]
pub struct FireNowDto {
    pub reminder: ReminderDto,
    pub key: String,
    pub late: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TimerDto {
    pub reminder: ReminderDto,
    pub in_ms: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ReminderPlanDto {
    pub fire_now: Vec<FireNowDto>,
    pub timers: Vec<TimerDto>,
}

impl From<core::reminders::ReminderPlan> for ReminderPlanDto {
    fn from(p: core::reminders::ReminderPlan) -> Self {
        ReminderPlanDto {
            fire_now: p
                .fire_now
                .into_iter()
                .map(|f| FireNowDto {
                    reminder: f.reminder.into(),
                    key: f.key,
                    late: f.late,
                })
                .collect(),
            timers: p
                .timers
                .into_iter()
                .map(|t| TimerDto {
                    reminder: t.reminder.into(),
                    in_ms: t.in_ms,
                })
                .collect(),
        }
    }
}

// ---- accounts ----

/// A device session and the key it syncs with: what every session op takes.
/// `key` is the 43-character raw form; `key_format` is 2. `Debug`
/// hides the token and the key.
#[derive(Clone, PartialEq)]
pub struct SessionConfigDto {
    pub server: String,
    pub token: String,
    pub client_id: String,
    pub key: String,
    pub key_format: u8,
}

impl std::fmt::Debug for SessionConfigDto {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SessionConfigDto")
            .field("server", &self.server)
            .field("token", &"<redacted>")
            .field("client_id", &self.client_id)
            .field("key", &"<redacted>")
            .field("key_format", &self.key_format)
            .finish()
    }
}

/// A new device session (`signup`, `login`). `Debug` hides the token.
#[derive(Clone, PartialEq)]
pub struct SignedInDto {
    pub token: String,
    /// The account's stable id; null from a server older than 0.6.
    pub uid: Option<String>,
    pub client_id: String,
    pub key_format: u8,
}

impl std::fmt::Debug for SignedInDto {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SignedInDto")
            .field("token", &"<redacted>")
            .field("uid", &self.uid)
            .field("client_id", &self.client_id)
            .field("key_format", &self.key_format)
            .finish()
    }
}

impl From<core::account::SignedIn> for SignedInDto {
    fn from(s: core::account::SignedIn) -> Self {
        SignedInDto {
            token: s.session.as_str().to_string(),
            uid: s.uid.map(|u| u.to_string()),
            client_id: s.client_id.to_string(),
            key_format: s.key_format as u8,
        }
    }
}

/// `GET info`. `signup` is `closed`, `invite` or `open`.
#[flutter_rust_bridge::frb]
#[derive(Debug, Clone, PartialEq)]
pub struct ServerInfoDto {
    pub signup: String,
    pub smtp: bool,
    pub email_confirmation: bool,
    pub version: String,
    pub push: bool,
    pub vapid_public_key: Option<String>,
    /// Whether it sells sync.
    #[frb(default = false)]
    pub billing: bool,
}

impl From<core::account::ServerInfo> for ServerInfoDto {
    fn from(i: core::account::ServerInfo) -> Self {
        ServerInfoDto {
            signup: i.signup,
            smtp: i.smtp,
            email_confirmation: i.email_confirmation,
            version: i.version,
            push: i.push,
            vapid_public_key: i.vapid_public_key,
            billing: i.billing,
        }
    }
}

/// The core's `AppCheck`; `known` is for the next check (opaque).
#[derive(Debug, Clone, PartialEq)]
pub struct AppCheckDto {
    pub known: Option<String>,
    pub too_old: bool,
}

/// `GET me`.
#[derive(Debug, Clone, PartialEq)]
pub struct MeDto {
    pub email: String,
    pub email_verified: bool,
    /// The account's stable id; null from a server older than 0.6.
    pub uid: Option<String>,
    pub client_id: String,
    pub key_format: u8,
    /// Null on a server without subscriptions.
    pub subscription: Option<SubscriptionDto>,
}

/// The account's subscription, in words.
#[derive(Debug, Clone, PartialEq)]
pub struct SubscriptionDto {
    pub text: String,
    /// The words on the button that opens `page`; both null when there is
    /// nothing to do there.
    pub button: Option<String>,
    pub page: Option<String>,
    /// What to say before the account is deleted.
    pub delete_warning: Option<String>,
}

impl MeDto {
    pub(crate) fn new(m: core::account::Me, tz: chrono_tz::Tz) -> Self {
        let subscription = m.billing.map(|b| {
            let s = core::subscription::summary(&b, chrono::Utc::now(), tz);
            let (button, page) = s.open.map(|(b, p)| (b.to_string(), p)).unzip();
            SubscriptionDto {
                text: s.text,
                button,
                page,
                delete_warning: b.delete_warning,
            }
        });
        MeDto {
            subscription,
            email: m.email,
            email_verified: m.email_verified,
            uid: m.uid.map(|u| u.to_string()),
            client_id: m.client_id.to_string(),
            key_format: m.key_format,
        }
    }
}

/// Taskwarrior's three sync settings for one agent token. `Debug` hides the
/// token (in `server_url`) and the secret.
#[derive(Clone, PartialEq)]
pub struct TaskwarriorSettingsDto {
    pub server_url: String,
    pub client_id: String,
    pub encryption_secret: String,
}

impl std::fmt::Debug for TaskwarriorSettingsDto {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TaskwarriorSettingsDto")
            .field("server_url", &core::sync::redact(&self.server_url))
            .field("client_id", &self.client_id)
            .field("encryption_secret", &"<redacted>")
            .finish()
    }
}

impl From<core::taskwarrior::TaskwarriorSettings> for TaskwarriorSettingsDto {
    fn from(s: core::taskwarrior::TaskwarriorSettings) -> Self {
        TaskwarriorSettingsDto {
            server_url: s.server_url,
            client_id: s.client_id,
            encryption_secret: s.encryption_secret,
        }
    }
}

/// One entry of `GET sessions`. `kind` is `device` or `token`; times are ms.
#[derive(Debug, Clone, PartialEq)]
pub struct SessionInfoDto {
    pub id: i64,
    pub kind: String,
    pub name: String,
    pub scopes: Vec<String>,
    pub created_ms: i64,
    pub last_used_ms: i64,
    pub expires_ms: Option<i64>,
    /// Whether this is the calling session.
    pub current: bool,
}

impl From<core::account::SessionInfo> for SessionInfoDto {
    fn from(s: core::account::SessionInfo) -> Self {
        SessionInfoDto {
            id: s.id,
            kind: s.kind,
            name: s.name,
            scopes: s.scopes,
            created_ms: s.created_ms,
            last_used_ms: s.last_used_ms,
            expires_ms: s.expires_ms,
            current: s.current,
        }
    }
}

/// A new agent token, shown once, and its session id. `Debug` hides the token.
#[derive(Clone, PartialEq)]
pub struct NewTokenDto {
    pub token: String,
    pub id: i64,
}

impl std::fmt::Debug for NewTokenDto {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NewTokenDto")
            .field("token", &"<redacted>")
            .field("id", &self.id)
            .finish()
    }
}

/// How far linking another device got (`link_device::LinkState`).
#[derive(Debug, Clone, PartialEq)]
pub enum LinkStateDto {
    /// The code: no device has used it yet.
    Open,
    /// A device has: its name, in its own words, and the numbers to choose from.
    Asks {
        device_name: String,
        numbers: Vec<u8>,
    },
    Linking,
    Linked,
}

impl From<core::link_device::LinkState> for LinkStateDto {
    fn from(s: core::link_device::LinkState) -> Self {
        use core::link_device::LinkState as S;
        match s {
            S::Open => LinkStateDto::Open,
            S::Asks {
                device_name,
                numbers,
            } => LinkStateDto::Asks {
                device_name,
                numbers: numbers.to_vec(),
            },
            S::Linking => LinkStateDto::Linking,
            S::Linked => LinkStateDto::Linked,
        }
    }
}

/// This device being linked: `number` is chosen on the other one.
#[derive(Debug, Clone, PartialEq)]
pub struct JoiningDto {
    pub server: String,
    pub number: u8,
}

/// What the other device handed over. `Debug` hides the key.
#[derive(Clone, PartialEq)]
pub struct LinkedDto {
    pub signed: SignedInDto,
    pub key: String,
    pub email: String,
}

impl std::fmt::Debug for LinkedDto {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LinkedDto")
            .field("signed", &self.signed)
            .field("key", &"<redacted>")
            .finish()
    }
}

/// How guessable a password is: `score` 0 to 4.
#[derive(Debug, Clone, PartialEq)]
pub struct StrengthDto {
    pub score: u8,
    pub warning: Option<String>,
    pub suggestions: Vec<String>,
}

impl From<core::strength::Strength> for StrengthDto {
    fn from(s: core::strength::Strength) -> Self {
        StrengthDto {
            score: s.score,
            warning: s.warning,
            suggestions: s.suggestions,
        }
    }
}

/// A key rotation's new key (`rotation::PendingKey`), kept between
/// `rotate_prepare` and `rotate_commit`. `key` is the raw form; `Debug`
/// hides it.
#[derive(Clone, PartialEq)]
pub struct PendingKeyDto {
    pub client_id: String,
    pub old_client_id: String,
    pub key: String,
}

impl std::fmt::Debug for PendingKeyDto {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PendingKeyDto")
            .field("client_id", &self.client_id)
            .field("old_client_id", &self.old_client_id)
            .field("key", &"<redacted>")
            .finish()
    }
}

impl From<core::rotation::PendingKey> for PendingKeyDto {
    fn from(p: core::rotation::PendingKey) -> Self {
        PendingKeyDto {
            client_id: p.client_id.to_string(),
            old_client_id: p.old_client_id.to_string(),
            key: p.key.to_raw(),
        }
    }
}

impl TryFrom<PendingKeyDto> for core::rotation::PendingKey {
    type Error = BridgeError;
    /// The error names no part of the key.
    fn try_from(p: PendingKeyDto) -> BridgeResult<Self> {
        Ok(core::rotation::PendingKey {
            client_id: parse_uuid(&p.client_id)?,
            old_client_id: parse_uuid(&p.old_client_id)?,
            key: core::key::parse_raw(&p.key)?,
        })
    }
}

/// A key typed or pasted: `key` is its raw form.
#[derive(Clone, PartialEq)]
pub struct ParsedKeyDto {
    pub key: String,
}

impl std::fmt::Debug for ParsedKeyDto {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ParsedKeyDto")
            .field("key", &"<redacted>")
            .finish()
    }
}

/// When an agent token expires. `Through` is the last day it works
/// (`YYYY-MM-DD`) in the IANA zone `tz`.
#[derive(Debug, Clone, PartialEq)]
pub enum TokenExpiryDto {
    Never,
    Days(u32),
    Through { date: String, tz: String },
}

/// What `rotate_commit` learned: `Done` (the account is under the pending
/// key, in this format), `Dropped` (it never will be: the old key stays) or
/// `Unknown` (keep the pending key). The last two hold the commit's error.
#[derive(Debug, Clone, PartialEq)]
pub enum CommittedDto {
    Done { key_format: u8 },
    Dropped { error: BridgeError },
    Unknown { error: BridgeError },
}

impl From<core::rotation::Committed> for CommittedDto {
    fn from(c: core::rotation::Committed) -> Self {
        use core::rotation::Committed as C;
        match c {
            C::Done(f) => CommittedDto::Done {
                key_format: f as u8,
            },
            C::Dropped(e) => CommittedDto::Dropped { error: e.into() },
            C::Unknown(e) => CommittedDto::Unknown { error: e.into() },
        }
    }
}

/// What `rejoin` did: `applied` is how many records got this device's edits,
/// `left_out` how many lost one (the account's is newer, or it is gone).
#[derive(Debug, Clone, PartialEq)]
pub struct RejoinDto {
    pub changed: bool,
    pub applied: u32,
    pub left_out: u32,
}

/// Whether a session config's key opens the account's data.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum KeyFoundDto {
    Unlocks,
    NoData,
}

impl From<core::sync::KeyCheck> for KeyFoundDto {
    fn from(k: core::sync::KeyCheck) -> Self {
        match k {
            core::sync::KeyCheck::Unlocks => KeyFoundDto::Unlocks,
            core::sync::KeyCheck::NoData => KeyFoundDto::NoData,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use velvet_core as core;

    fn rule_nth() -> RepeatRuleDto {
        RepeatRuleDto {
            freq: FreqDto::Monthly,
            interval: 2,
            weekdays: vec![],
            monthly: Some(MonthlyByDto::NthWeekday {
                n: -1,
                weekday: WeekdayDto::Fri,
            }),
            end: RepeatEndDto::On("2027-06-30".into()),
        }
    }

    fn rule_weekly() -> RepeatRuleDto {
        RepeatRuleDto {
            freq: FreqDto::Weekly,
            interval: 1,
            weekdays: vec![WeekdayDto::Mon, WeekdayDto::Sun],
            monthly: Some(MonthlyByDto::DayOfMonth(31)),
            end: RepeatEndDto::After(5),
        }
    }

    #[test]
    fn dto_roundtrip_every_type() {
        for k in [ListKeyDto::MyTasks, ListKeyDto::Named("Work".into())] {
            let c: core::ListKey = k.clone().into();
            assert_eq!(ListKeyDto::from(c), k);
        }
        for s in [
            SortModeDto::MyOrder,
            SortModeDto::Date,
            SortModeDto::Deadline,
            SortModeDto::StarredRecently,
            SortModeDto::Title,
            SortModeDto::Priority,
        ] {
            assert_eq!(SortModeDto::from(core::SortMode::from(s)), s);
        }
        for w in [
            WhenDto::AllDay("2026-12-04".into()),
            WhenDto::At(1_800_000_000_123),
        ] {
            let c = core::When::try_from(w.clone()).unwrap();
            assert_eq!(WhenDto::from(c), w);
        }
        for f in [
            FreqDto::Daily,
            FreqDto::Weekly,
            FreqDto::Monthly,
            FreqDto::Yearly,
        ] {
            assert_eq!(FreqDto::from(core::Freq::from(f)), f);
        }
        for w in [
            WeekdayDto::Mon,
            WeekdayDto::Tue,
            WeekdayDto::Wed,
            WeekdayDto::Thu,
            WeekdayDto::Fri,
            WeekdayDto::Sat,
            WeekdayDto::Sun,
        ] {
            assert_eq!(WeekdayDto::from(chrono::Weekday::from(w)), w);
        }
        for r in [rule_nth(), rule_weekly()] {
            let c = core::RepeatRule::try_from(r.clone()).unwrap();
            assert_eq!(RepeatRuleDto::from(c), r);
        }
        let id = uuid::Uuid::new_v4().to_string();
        let new = NewTaskDto {
            list: ListKeyDto::Named("Work".into()),
            parent: Some(id.clone()),
            title: "t".into(),
            details: "d".into(),
            when: Some(WhenDto::At(1_800_000_000_000)),
            deadline: Some("2027-01-02".into()),
            starred: true,
            repeat: Some(rule_nth()),
            nag: Some(15),
            priority: Some("H".into()),
            tags: vec!["errand".into()],
        };
        let c = core::model::NewTask::try_from(new.clone()).unwrap();
        assert_eq!(NewTaskDto::from(c), new);
        let mv = MoveToDto {
            list: ListKeyDto::MyTasks,
            parent: None,
            after: Some(id.clone()),
        };
        let c = core::MoveTo::try_from(mv.clone()).unwrap();
        assert_eq!(MoveToDto::from(c), mv);

        let cmds = vec![
            CommandDto::CreateList { name: "x".into() },
            CommandDto::RenameList {
                list: ListKeyDto::MyTasks,
                name: "y".into(),
            },
            CommandDto::DeleteList {
                list: ListKeyDto::Named("x".into()),
            },
            CommandDto::MoveList {
                list: ListKeyDto::Named("x".into()),
                to_index: 3,
            },
            CommandDto::SetListSort {
                list: ListKeyDto::MyTasks,
                sort: SortModeDto::Title,
            },
            CommandDto::SetStarredSort {
                sort: SortModeDto::Deadline,
            },
            CommandDto::RenameTag {
                tag: "a".into(),
                name: "b".into(),
                merge: true,
            },
            CommandDto::DeleteTag { tag: "a".into() },
            CommandDto::AddTask(new),
            CommandDto::UpdateTask {
                id: id.clone(),
                patch: TaskPatchDto {
                    title: Some("n".into()),
                    when: PatchWhen::Clear,
                    nag: PatchNag::Set(30),
                    priority: PatchPriority::Set("M".into()),
                    add_tags: vec!["a".into()],
                    remove_tags: vec!["b".into()],
                    ..TaskPatchDto::default()
                },
            },
            CommandDto::MoveTask {
                id: id.clone(),
                to: mv,
            },
            CommandDto::Complete { id: id.clone() },
            CommandDto::CompleteReminded {
                id: id.clone(),
                fire_at: 1_800_000_000_000,
            },
            CommandDto::Uncomplete { id: id.clone() },
            CommandDto::DeleteTask { id: id.clone() },
            CommandDto::DeleteCompleted {
                list: ListKeyDto::MyTasks,
            },
            CommandDto::Undo,
            CommandDto::ImportGoogle { json: "{}".into() },
            CommandDto::ExportJson,
            CommandDto::ExportTaskwarrior,
            CommandDto::PreviewTaskwarriorImport { json: "[]".into() },
            CommandDto::ImportTaskwarrior { json: "[]".into() },
            CommandDto::PreviewImport {
                source: ImportSourceDto::MicrosoftToDo,
                data: "{}".into(),
                completed: true,
            },
            CommandDto::ImportTasks {
                source: ImportSourceDto::MicrosoftToDo,
                data: "{}".into(),
                completed: false,
            },
        ];
        for c in cmds {
            let core_cmd = core::engine::Command::try_from(c.clone()).unwrap();
            assert_eq!(CommandDto::from(core_cmd), c);
        }

        let outs = vec![
            CommandOutputDto::Done,
            CommandOutputDto::List(ListKeyDto::MyTasks),
            CommandOutputDto::Task(id.clone()),
            CommandOutputDto::Successor(Some(id.clone())),
            CommandOutputDto::Successor(None),
            CommandOutputDto::Count(7),
            CommandOutputDto::Undone(true),
            CommandOutputDto::Import(ImportReportDto {
                lists_created: 1,
                tasks_created: 2,
                tasks_updated: 3,
                skipped: 4,
                repeats: vec!["Repeat test".into()],
            }),
            CommandOutputDto::Export("{}".into()),
            CommandOutputDto::TwPreview(TwImportPreviewDto {
                new_tasks: 1,
                already_present: 2,
                unreadable: vec!["index 3: no uuid".into()],
            }),
            CommandOutputDto::Imported(ImportSummaryDto {
                tasks: 1,
                lists: 2,
                lists_created: 3,
                already_present: 4,
                completed_left_out: 5,
                notes: vec![ImportNoteDto {
                    kind: ImportNoteKindDto::Repeat,
                    items: vec!["Repeat test".into()],
                }],
            }),
        ];
        for o in outs {
            let core_out = core::engine::CommandOutput::try_from(o.clone()).unwrap();
            assert_eq!(CommandOutputDto::from(core_out), o);
        }

        let item = TaskItemDto {
            id: id.clone(),
            title: "t".into(),
            details: "d".into(),
            list: ListKeyDto::MyTasks,
            parent: None,
            when: Some(WhenDto::AllDay("2026-12-04".into())),
            overdue: true,
            deadline: Some("2026-12-05".into()),
            starred: true,
            completed: true,
            completed_at: Some(1_800_000_000_000),
            repeat: Some(rule_nth()),
            repeat_text: Some("every monday".into()),
            next: Some(WhenDto::At(5)),
            nag: Some(15),
            priority: Some("H".into()),
            tags: vec!["errand".into(), "phone".into()],
            created: Some(1_700_000_000_000),
        };
        let c = core::TaskItem::try_from(item.clone()).unwrap();
        assert_eq!(TaskItemDto::from(c), item);
        let rem = ReminderDto {
            task: id,
            title: "r".into(),
            fire_at: 1_800_000_000_000,
            all_day: false,
            nag: Some(15),
        };
        let c = core::Reminder::try_from(rem.clone()).unwrap();
        assert_eq!(ReminderDto::from(c), rem);
    }

    #[test]
    fn search_query_maps() {
        use core::search::{SearchIn, SearchQuery, SearchStatus};
        let q = SearchQuery::from(SearchQueryDto {
            text: "rep dent".into(),
            status: SearchStatusDto::Both,
            fields: SearchInDto::TitleAndDetails,
            lists: Some(vec![ListKeyDto::MyTasks, ListKeyDto::Named("Work".into())]),
            priorities: Some(vec![Some("H".into()), None]),
            tags: Some(vec!["errand".into()]),
        });
        assert_eq!(
            q,
            SearchQuery {
                text: "rep dent".into(),
                status: SearchStatus::Both,
                fields: SearchIn::TitleAndDetails,
                lists: Some(vec![
                    core::ListKey::MyTasks,
                    core::ListKey::Named("Work".into())
                ]),
                priorities: Some(vec![Some("H".into()), None]),
                tags: Some(vec!["errand".into()]),
            }
        );
        for (d, c) in [
            (SearchStatusDto::Open, SearchStatus::Open),
            (SearchStatusDto::Completed, SearchStatus::Completed),
        ] {
            assert_eq!(SearchStatus::from(d), c);
        }
        assert_eq!(SearchIn::from(SearchInDto::Title), SearchIn::Title);
        let all = SearchQuery::from(SearchQueryDto {
            text: String::new(),
            status: SearchStatusDto::Open,
            fields: SearchInDto::Title,
            lists: None,
            priorities: None,
            tags: None,
        });
        assert_eq!(all.lists, None);
    }

    #[test]
    fn agenda_row_maps_day_and_kind() {
        let task = core::TaskItem::try_from(TaskItemDto {
            id: uuid::Uuid::new_v4().to_string(),
            title: "t".into(),
            details: String::new(),
            list: ListKeyDto::MyTasks,
            parent: None,
            when: None,
            overdue: false,
            deadline: Some("2026-12-24".into()),
            starred: false,
            completed: false,
            completed_at: None,
            repeat: None,
            repeat_text: None,
            next: None,
            nag: None,
            priority: None,
            tags: vec![],
            created: None,
        })
        .unwrap();
        let day = chrono::NaiveDate::from_ymd_opt(2026, 12, 24).unwrap();
        let v = AgendaViewDto::from(core::agenda::AgendaView {
            days: vec![core::agenda::AgendaDay {
                heading: core::Heading::On(day),
                rows: vec![core::agenda::AgendaRow {
                    kind: core::agenda::AgendaKind::Deadline,
                    day,
                    task,
                    list: core::ListKey::Named("Work".into()),
                    list_name: "Work".into(),
                    parent_title: Some("Parent".into()),
                    has_subtasks: true,
                    open_subtasks: 2,
                }],
            }],
        });
        let d = &v.days[0];
        assert_eq!(d.heading, HeadingDto::On("2026-12-24".into()));
        let r = &d.rows[0];
        assert_eq!(r.kind, AgendaKindDto::Deadline);
        assert_eq!(r.day, "2026-12-24");
        assert_eq!(r.list, ListKeyDto::Named("Work".into()));
        assert_eq!(r.list_name, "Work");
        assert_eq!(r.parent_title.as_deref(), Some("Parent"));
        assert!(r.has_subtasks);
        assert_eq!(r.open_subtasks, 2);
    }

    #[test]
    fn search_hit_maps_subtasks() {
        let task = core::TaskItem::try_from(TaskItemDto {
            id: uuid::Uuid::new_v4().to_string(),
            title: "t".into(),
            details: String::new(),
            list: ListKeyDto::MyTasks,
            parent: None,
            when: None,
            overdue: false,
            deadline: None,
            starred: false,
            completed: false,
            completed_at: None,
            repeat: None,
            repeat_text: None,
            next: None,
            nag: None,
            priority: None,
            tags: vec![],
            created: None,
        })
        .unwrap();
        let h = SearchHitDto::from(core::search::SearchHit {
            task,
            parent_title: None,
            has_subtasks: true,
            open_subtasks: 3,
        });
        assert!(h.has_subtasks);
        assert_eq!(h.open_subtasks, 3);
        assert_eq!(h.parent_title, None);
    }

    #[test]
    fn patch_tri_state_maps() {
        let w = WhenDto::AllDay("2026-12-04".into());
        let cw = core::When::try_from(w.clone()).unwrap();
        assert_eq!(
            core::TaskPatch::try_from(TaskPatchDto::default()).unwrap(),
            core::TaskPatch::default()
        );
        let p = |when, deadline, repeat| {
            core::TaskPatch::try_from(TaskPatchDto {
                when,
                deadline,
                repeat,
                ..Default::default()
            })
            .unwrap()
        };
        assert_eq!(
            p(PatchWhen::Keep, PatchDate::Keep, PatchRepeat::Keep).when,
            None
        );
        assert_eq!(
            p(PatchWhen::Clear, PatchDate::Keep, PatchRepeat::Keep).when,
            Some(None)
        );
        assert_eq!(
            p(PatchWhen::Set(w), PatchDate::Keep, PatchRepeat::Keep).when,
            Some(Some(cw))
        );
        let d = chrono::NaiveDate::from_ymd_opt(2026, 12, 4).unwrap();
        assert_eq!(
            p(PatchWhen::Keep, PatchDate::Keep, PatchRepeat::Keep).deadline,
            None
        );
        assert_eq!(
            p(PatchWhen::Keep, PatchDate::Clear, PatchRepeat::Keep).deadline,
            Some(None)
        );
        assert_eq!(
            p(
                PatchWhen::Keep,
                PatchDate::Set("2026-12-04".into()),
                PatchRepeat::Keep
            )
            .deadline,
            Some(Some(d))
        );
        let rule = core::RepeatRule::try_from(rule_nth()).unwrap();
        assert_eq!(
            p(PatchWhen::Keep, PatchDate::Keep, PatchRepeat::Keep).repeat,
            None
        );
        assert_eq!(
            p(PatchWhen::Keep, PatchDate::Keep, PatchRepeat::Clear).repeat,
            Some(None)
        );
        assert_eq!(
            p(
                PatchWhen::Keep,
                PatchDate::Keep,
                PatchRepeat::Set(rule_nth())
            )
            .repeat,
            Some(Some(rule))
        );
    }

    #[test]
    fn bad_inputs_are_invalid_input() {
        let e = core::When::try_from(WhenDto::AllDay("2026-13-01".into())).unwrap_err();
        assert_eq!(e.kind, "invalid_input");
        let e = parse_uuid("x").unwrap_err();
        assert_eq!(e.kind, "invalid_input");
        let e = parse_tz("Mars/Base").unwrap_err();
        assert_eq!(e.kind, "invalid_input");
        let e = parse_date("2026-13-01").unwrap_err();
        assert_eq!(e.kind, "invalid_input");
    }
}
