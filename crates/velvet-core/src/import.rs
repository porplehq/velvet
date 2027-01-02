//! Imports from other to-do apps: the form that every source is converted to,
//! and the one writer that adds it to the store.
//!
//! An import only adds. Each task and list has a uuid derived from its id in
//! the other app, so a second import finds what is here already and leaves it
//! as it is, deleted tasks too. The whole import is one commit.
//!
//! Another device may have imported from the same app without a sync since, and
//! a sync that brings the two together keeps the later change of a field that
//! they have different values for. So what an import writes has the oldest time
//! there is: anything done to those tasks here wins.
//!
//! Google's import is older and updates tasks instead ([`crate::import_google`]).

use crate::current::fit_rule;
use crate::error::Result;
use crate::import_microsoft;
use crate::index::Index;
use crate::keys::{ITER_TYPE_FIXED_PLUS, VELVET_NAMESPACE};
use crate::model::*;
use crate::order::key_between;
use crate::record::{write_list_fields, write_task_fields};
use crate::store::Store;
use crate::tags::{alphabetical, check_tag};
use crate::views::{self, my_tasks_norm, norm_with};
use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use taskchampion::storage::Storage;
use taskchampion::{Operation, Operations, TaskData};
use uuid::Uuid;

const MAX_NAME_CHARS: usize = 200;

/// The app that the data comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum ImportSource {
    /// JSON: see [`crate::import_microsoft`].
    MicrosoftToDo,
}

impl ImportSource {
    /// What the ids start with. Never change it: a second import would double
    /// every task.
    fn prefix(self) -> &'static str {
        match self {
            ImportSource::MicrosoftToDo => "microsoft",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ImportOptions {
    /// Import completed tasks too.
    pub completed: bool,
}

/// What an import does, or would do.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ImportSummary {
    /// The tasks it adds, subtasks included.
    pub tasks: usize,
    /// The lists it adds tasks to.
    pub lists: usize,
    pub lists_created: usize,
    /// Tasks and subtasks that an earlier import added; left unchanged.
    pub already_present: usize,
    /// Completed tasks and subtasks left out, see [`ImportOptions::completed`].
    pub completed_left_out: usize,
    /// What doesn't come along as it was, one entry for each kind.
    pub notes: Vec<ImportNote>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ImportNote {
    pub kind: ImportNoteKind,
    /// The titles of the tasks, unless the kind says otherwise.
    pub items: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum ImportNoteKind {
    /// The repeat can't be kept: the task comes along as a one-off.
    Repeat,
    /// Left out: a repeating task can't have a deadline.
    Deadline,
    /// The date can't be read.
    Date,
    /// The reminder can't be read, or a repeating task has it on another day.
    Reminder,
    /// The day to start on, when it isn't the task's date.
    StartDate,
    /// A state between open and completed, such as "in progress".
    Status,
    /// A repeating task can't have subtasks: they are in its details.
    SubtasksInDetails,
    /// New subtasks of a repeating task that is here already: left out.
    NewSubtasks,
    Attachments,
    /// Links to things in other apps, such as an email.
    Links,
    /// Names of tags that Velvet can't have.
    Tags,
    /// Names of lists that are shared; the import is a copy.
    SharedLists,
    /// Names of fields that Velvet doesn't know.
    UnknownFields,
}

/// What a source is converted to.
#[derive(Debug, Default)]
pub(crate) struct Import {
    pub lists: Vec<ImportList>,
    pub unknown_fields: Vec<String>,
}

#[derive(Debug, Default)]
pub(crate) struct ImportList {
    pub id: String,
    pub name: String,
    /// The app's default list: its tasks go to My Tasks.
    pub my_tasks: bool,
    pub shared: bool,
    /// In the order to show them.
    pub tasks: Vec<ImportTask>,
}

#[derive(Debug, Default, Clone)]
pub(crate) struct ImportTask {
    /// Unique among all tasks and subtasks of the source.
    pub id: String,
    pub title: String,
    pub details: String,
    pub when: Option<When>,
    pub deadline: Option<NaiveDate>,
    pub starred: bool,
    pub repeat: Option<RepeatRule>,
    /// `H`, `M` or `L`.
    pub priority: Option<String>,
    /// As in the other app.
    pub tags: Vec<String>,
    pub completed: bool,
    pub completed_at: Option<DateTime<Utc>>,
    pub created: Option<DateTime<Utc>>,
    /// At any depth: Velvet has one level, so the writer puts them all under
    /// the top task, in order.
    pub subtasks: Vec<ImportTask>,
    /// What the converter had to leave out.
    pub notes: Vec<ImportNoteKind>,
}

impl ImportTask {
    /// Every subtask below this task, in the order they show.
    pub(crate) fn all_subtasks(&self) -> Vec<&ImportTask> {
        let below = |t| std::iter::once(t).chain(ImportTask::all_subtasks(t));
        self.subtasks.iter().flat_map(below).collect()
    }
}

/// The notes of an import, by kind.
#[derive(Default)]
struct Notes {
    items: BTreeMap<ImportNoteKind, Vec<String>>,
    names: HashSet<(ImportNoteKind, String)>,
}

impl Notes {
    fn add(&mut self, kind: ImportNoteKind, item: &str) {
        self.items.entry(kind).or_default().push(item.to_string());
    }

    /// Once for each name.
    fn add_name(&mut self, kind: ImportNoteKind, name: &str) {
        if self.names.insert((kind, name.to_string())) {
            self.add(kind, name);
        }
    }
}

/// `n` increasing keys after `after`, spread so their length stays logarithmic.
pub(crate) fn spread_keys(n: usize, after: Option<&str>) -> Vec<String> {
    fn fill(slice: &mut [String], lo: Option<&str>, hi: Option<&str>) {
        if slice.is_empty() {
            return;
        }
        let mid = slice.len() / 2;
        let key = key_between(lo, hi);
        let (left, rest) = slice.split_at_mut(mid);
        rest[0] = key.clone();
        fill(left, lo, Some(&key));
        fill(&mut rest[1..], Some(&key), hi);
    }
    let mut keys = vec![String::new(); n];
    fill(&mut keys, after, None);
    keys
}

pub(crate) fn clip_name(name: &str, suffix: &str) -> String {
    let keep = MAX_NAME_CHARS.saturating_sub(suffix.chars().count());
    let head: String = name.chars().take(keep).collect();
    format!("{}{suffix}", head.trim_end())
}

/// The names and order keys that lists have, for [`Store::add_import_list`].
pub(crate) struct ListNames {
    /// In lower case.
    pub taken: HashSet<String>,
    last_order: Option<String>,
    /// The next number to try for a name that is taken.
    next: HashMap<String, usize>,
}

impl ListNames {
    pub fn new(index: &Index) -> ListNames {
        let now = Utc::now();
        let lists = views::lists(index, now.with_timezone(&index.tz).date_naive(), now);
        ListNames {
            taken: lists.iter().map(|l| l.name.trim().to_lowercase()).collect(),
            last_order: index
                .lists
                .values()
                .filter(|l| !l.deleted)
                .filter_map(|l| l.order.clone())
                .chain(index.meta.my_tasks_order.clone())
                .max(),
            next: HashMap::new(),
        }
    }
}

/// The imported list, unless it was deleted here.
pub(crate) fn live_list(index: &Index, uuid: Uuid) -> Option<ListKey> {
    let rec = index.lists.get(&uuid)?;
    let name = rec.name.trim();
    (!rec.deleted && !name.is_empty()).then(|| ListKey::Named(name.to_string()))
}

/// A subtask added to a task that is here already: where it goes. `None`: the
/// task was deleted.
fn existing_parent(p: Option<&TaskRecord>, done: bool) -> Option<(ListKey, Option<TaskId>)> {
    let p = p.filter(|p| p.status != TaskStatus::Deleted)?;
    let takes_it = p.parent.is_none() && (done || p.status == TaskStatus::Open);
    Some((p.list.clone(), takes_it.then_some(p.id)))
}

impl<S: Storage> Store<S> {
    /// Adds the tasks of another app that aren't here yet. With `apply` false,
    /// only says what that would do. See the module docs.
    pub async fn import_tasks(
        &mut self,
        source: ImportSource,
        data: &str,
        options: ImportOptions,
        apply: bool,
    ) -> Result<ImportSummary> {
        let tz = self.index().tz;
        let import = match source {
            ImportSource::MicrosoftToDo => import_microsoft::convert(data, tz)?,
        };
        let uuid = |kind: &str, id: &str| {
            let name = format!("{}{kind}:{id}", source.prefix());
            Uuid::new_v5(&VELVET_NAMESPACE, name.as_bytes())
        };
        let mut present: HashSet<Uuid> = self.all_data().await?.into_keys().collect();
        let index = self.index().clone();
        let now = DateTime::from_timestamp(Utc::now().timestamp(), 0).unwrap_or_else(Utc::now);

        let mut out = ImportSummary::default();
        let mut notes = Notes::default();
        for field in &import.unknown_fields {
            notes.add_name(ImportNoteKind::UnknownFields, field);
        }
        let mut names = ListNames::new(&index);
        let mut ops = self.begin();
        let mut new: Vec<TaskRecord> = Vec::new();
        // The lists added so far, as a file can have one twice.
        let mut added: HashMap<Uuid, ListKey> = HashMap::new();
        let mut filled: HashSet<Uuid> = HashSet::new();
        for list in &import.lists {
            // The list's own key isn't known until it is clear that it's needed.
            let mut top: Vec<(TaskRecord, Vec<TaskRecord>)> = Vec::new();
            let before = new.len();
            for t in &list.tasks {
                let id = uuid("", &t.id);
                let subtasks = t.all_subtasks();
                if !present.insert(id) {
                    out.already_present += 1;
                    let here = index.task(TaskId(id));
                    // Its subtasks are in its details. Completed here, it has
                    // no rule any more, but the other app still says so.
                    let repeats = here.filter(|h| {
                        h.status != TaskStatus::Deleted
                            && (h.iter.is_some() || (t.repeat.is_some() && !t.completed))
                    });
                    if let Some(h) = repeats {
                        let lines: HashSet<&str> = h.details.lines().map(step_title).collect();
                        let new = |s: &&ImportTask| {
                            !present.contains(&uuid("", &s.id))
                                && !lines.contains(title(s).as_str())
                        };
                        if subtasks.iter().any(new) {
                            notes.add(ImportNoteKind::NewSubtasks, &h.title);
                        }
                        out.already_present += subtasks.len();
                        continue;
                    }
                    for s in subtasks {
                        let sid = uuid("", &s.id);
                        match existing_parent(here, s.completed) {
                            Some(_) if s.completed && !options.completed => {
                                let known = present.contains(&sid);
                                out.already_present += usize::from(known);
                                out.completed_left_out += usize::from(!known);
                            }
                            Some((list, parent)) if present.insert(sid) => {
                                let mut rec = record(s, sid, now, tz, true, &mut notes);
                                rec.list = list;
                                rec.parent = parent;
                                new.push(rec);
                            }
                            _ => out.already_present += 1,
                        }
                    }
                    continue;
                }
                if t.completed && !options.completed {
                    out.completed_left_out += 1 + subtasks.len();
                    continue;
                }
                let mut rec = record(t, id, now, tz, false, &mut notes);
                let mut children = Vec::new();
                if rec.iter.is_some() && !subtasks.is_empty() {
                    rec.details = with_subtasks(&rec.details, &subtasks);
                    notes.add(ImportNoteKind::SubtasksInDetails, &rec.title);
                } else {
                    for s in subtasks {
                        let sid = uuid("", &s.id);
                        if present.contains(&sid) {
                            out.already_present += 1;
                        } else if s.completed && !options.completed {
                            out.completed_left_out += 1;
                        } else {
                            present.insert(sid);
                            let mut child = record(s, sid, now, tz, true, &mut notes);
                            child.parent = Some(rec.id);
                            // As when completing it here.
                            if t.completed && !s.completed {
                                child.status = TaskStatus::Completed;
                                child.completed_at = rec.completed_at;
                                child.completed_with = Some(rec.id);
                            }
                            children.push(child);
                        }
                    }
                }
                top.push((rec, children));
            }

            let list_id = uuid("-list", &list.id);
            let key = if list.my_tasks {
                ListKey::MyTasks
            } else if let Some(key) = live_list(&index, list_id) {
                key
            } else if let Some(key) = added.get(&list_id) {
                key.clone()
            } else if top.is_empty() && present.contains(&list_id) {
                // Deleted here, and nothing new in it.
                continue;
            } else {
                out.lists_created += 1;
                let key = self
                    .add_import_list(&index, &mut names, list_id, &list.name, &mut ops)
                    .await?;
                added.insert(list_id, key.clone());
                key
            };
            for (mut rec, children) in top {
                rec.list = key.clone();
                new.push(rec);
                for mut child in children {
                    child.list = key.clone();
                    new.push(child);
                }
            }
            if new.len() > before && filled.insert(list_id) {
                out.lists += 1;
                if list.shared {
                    notes.add(ImportNoteKind::SharedLists, &list.name);
                }
            }
        }

        set_orders(&index, &mut new);
        out.tasks = new.len();
        out.notes = notes
            .items
            .into_iter()
            .map(|(kind, items)| ImportNote { kind, items })
            .collect();
        if apply {
            for rec in &new {
                let mut data = TaskData::create(rec.id.0, &mut ops);
                write_task_fields(&mut data, rec, None, tz, &mut ops);
            }
            make_oldest(&mut ops);
            self.commit_import(ops).await?;
        }
        Ok(out)
    }

    /// Queues the record of an imported list that isn't here, or was deleted,
    /// under a name that is free.
    pub(crate) async fn add_import_list(
        &mut self,
        index: &Index,
        names: &mut ListNames,
        uuid: Uuid,
        title: &str,
        ops: &mut Operations,
    ) -> Result<ListKey> {
        let existing = index.lists.get(&uuid);
        let title = title.trim();
        let base = if title.is_empty() {
            "Untitled list"
        } else {
            title
        };
        let mut name = clip_name(base, "");
        let n = names.next.entry(name.to_lowercase()).or_insert(2);
        while names.taken.contains(&name.to_lowercase()) {
            name = clip_name(base, &format!(" ({n})"));
            *n += 1;
        }
        names.taken.insert(name.to_lowercase());
        let order = existing
            .and_then(|r| r.order.clone())
            .unwrap_or_else(|| key_between(names.last_order.as_deref(), None));
        names.last_order = names.last_order.take().max(Some(order.clone()));
        let rec = ListRecord {
            uuid,
            name: name.clone(),
            order: Some(order),
            sort: existing.map_or(SortMode::MyOrder, |r| r.sort),
            deleted: false,
        };
        match self.load_data(uuid).await? {
            // One deleted long ago is there, but no longer known as a list.
            Some(mut data) => write_list_fields(&mut data, &rec, existing, ops),
            None => {
                let mut data = TaskData::create(uuid, ops);
                write_list_fields(&mut data, &rec, None, ops);
            }
        }
        Ok(ListKey::Named(name))
    }
}

/// Gives every field of the records that `ops` create the oldest time. A list
/// that comes back was deleted here, so that change is one of now.
fn make_oldest(ops: &mut Operations) {
    let created = |op: &Operation| match op {
        Operation::Create { uuid } => Some(*uuid),
        _ => None,
    };
    let created: HashSet<Uuid> = ops.iter().filter_map(created).collect();
    for op in ops {
        if let Operation::Update {
            uuid, timestamp, ..
        } = op
            && created.contains(uuid)
        {
            *timestamp = DateTime::UNIX_EPOCH;
        }
    }
}

/// The subtask in a line that [`with_subtasks`] wrote.
fn step_title(line: &str) -> &str {
    ["- [ ] ", "- [x] "]
        .iter()
        .find_map(|mark| line.strip_prefix(mark))
        .unwrap_or(line)
}

/// The details with the subtasks below them, one on each line.
fn with_subtasks(details: &str, subtasks: &[&ImportTask]) -> String {
    let lines = subtasks.iter().map(|s| {
        let mark = if s.completed { "x" } else { " " };
        format!("- [{mark}] {}", title(s))
    });
    let lines = lines.collect::<Vec<_>>().join("\n");
    if details.is_empty() {
        lines
    } else {
        format!("{details}\n\n{lines}")
    }
}

/// On one line, and never empty: the core refuses that.
fn title(t: &ImportTask) -> String {
    let line = t.title.replace(char::is_control, " ");
    match line.trim() {
        "" => "(untitled)".to_string(),
        title => title.to_string(),
    }
}

/// The task as Velvet has it, by the rules that `add_task` checks, but for its
/// list, parent and order.
fn record(
    t: &ImportTask,
    id: Uuid,
    now: DateTime<Utc>,
    tz: chrono_tz::Tz,
    subtask: bool,
    notes: &mut Notes,
) -> TaskRecord {
    let title = title(t);
    for kind in &t.notes {
        notes.add(*kind, &title);
    }
    // The other app has made a completed task's next one already.
    let mut repeat = t.repeat.clone().filter(|_| !t.completed);
    if let Some(rule) = &repeat
        && (subtask || t.when.is_none() || rule.validate().is_err())
    {
        notes.add(ImportNoteKind::Repeat, &title);
        repeat = None;
    }
    let mut deadline = t.deadline;
    if repeat.is_some() && deadline.take().is_some() {
        notes.add(ImportNoteKind::Deadline, &title);
    }
    let mut tags = Vec::new();
    for name in &t.tags {
        let tag = name.split_whitespace().collect::<Vec<_>>().join("-");
        match check_tag(&tag) {
            Ok(tag) => tags.push(tag),
            Err(_) => notes.add_name(ImportNoteKind::Tags, name),
        }
    }
    tags.sort_by(|a, b| alphabetical(a, b));
    tags.dedup();
    let mut rec = TaskRecord {
        id: TaskId(id),
        title,
        details: t.details.clone(),
        list: ListKey::MyTasks,
        parent: None,
        order: None,
        when: t.when.clone(),
        deadline,
        starred_at: t.starred.then(|| t.created.unwrap_or(now)),
        status: if t.completed {
            TaskStatus::Completed
        } else {
            TaskStatus::Open
        },
        iter: repeat.as_ref().map(|rule| rule.to_iter(tz)),
        iter_type: repeat.as_ref().map(|_| ITER_TYPE_FIXED_PLUS.to_string()),
        repeat,
        iter_count: 1,
        wait: None,
        entry: Some(t.created.unwrap_or(now)),
        completed_at: t.completed.then(|| t.completed_at.unwrap_or(now)),
        completed_with: None,
        series_end: None,
        google_id: None,
        nag: None,
        priority: t.priority.clone(),
        tags,
    };
    fit_rule(&mut rec, None, tz);
    rec
}

/// Puts the new tasks of each list, and of each parent, below the ones there.
fn set_orders(index: &Index, new: &mut [TaskRecord]) {
    let mt = my_tasks_norm(index);
    let group = |t: &TaskRecord| (norm_with(&mt, &t.list), t.parent);
    let mut last: HashMap<_, &str> = HashMap::new();
    for t in index.tasks.values() {
        if t.status != TaskStatus::Deleted
            && let Some(order) = &t.order
        {
            let of = last.entry(group(t)).or_default();
            *of = (*of).max(order);
        }
    }
    let mut groups: HashMap<_, Vec<usize>> = HashMap::new();
    for (i, t) in new.iter().enumerate() {
        groups.entry(group(t)).or_default().push(i);
    }
    for (group, members) in groups {
        let keys = spread_keys(members.len(), last.get(&group).copied());
        for (i, key) in members.into_iter().zip(keys) {
            new[i].order = Some(key);
        }
    }
}
