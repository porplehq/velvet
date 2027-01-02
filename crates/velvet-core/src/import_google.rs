//! Google Tasks import (spec 7.3): Takeout `Tasks.json` and Google Tasks API dumps.
//!
//! Idempotent: every task and imported list has a uuid derived from its Google
//! id, so re-importing updates in place. The whole import is one commit.

use crate::current::fit_rule;
use crate::error::{Result, VelvetError};
use crate::import::{ListNames, clip_name, live_list, spread_keys};
use crate::index::Index;
use crate::keys::VELVET_NAMESPACE;
use crate::model::*;
use crate::record::write_task_fields;
use crate::store::Store;
use chrono::{DateTime, NaiveDate, Utc};
use serde::Deserialize;
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use taskchampion::storage::Storage;
use taskchampion::{Operations, TaskData};
use uuid::Uuid;

#[derive(Deserialize)]
struct GFile {
    /// Required: a JSON object without `items` is not a Google Tasks export (an empty array is a valid, empty one).
    items: Vec<GList>,
}

#[derive(Deserialize)]
struct GList {
    id: String,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    items: Vec<GTask>,
}

#[derive(Deserialize)]
struct GTask {
    id: String,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    notes: Option<String>,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    completed: Option<String>,
    #[serde(default)]
    updated: Option<String>,
    #[serde(default)]
    created: Option<String>,
    #[serde(default)]
    starred: Option<bool>,
    #[serde(default)]
    star_time: Option<String>,
    #[serde(default)]
    scheduled_time: Option<Vec<GSchedule>>,
    #[serde(default)]
    due: Option<String>,
    #[serde(default)]
    parent: Option<String>,
    #[serde(default)]
    position: Option<String>,
    #[serde(default)]
    deleted: Option<bool>,
    #[serde(default)]
    visibility: Option<String>,
    #[serde(default)]
    task_recurrence_id: Option<String>,
    #[serde(default)]
    deadline: Option<GDeadline>,
}

#[derive(Deserialize)]
struct GDeadline {
    date: GDate,
}

#[derive(Deserialize)]
struct GDate {
    year: i32,
    month: u32,
    day: u32,
}

#[derive(Deserialize)]
struct GSchedule {
    #[serde(default)]
    current: bool,
    start: String,
}

fn bad(msg: String) -> VelvetError {
    VelvetError::InvalidInput(msg)
}

/// RFC3339 with or without fractional seconds; returns the instant truncated
/// to whole seconds (what Velvet stores) and whether the fractional part was zero.
fn parse_ts(s: &str, what: &str, id: &str) -> Result<(DateTime<Utc>, bool)> {
    let t = DateTime::parse_from_rfc3339(s.trim())
        .map_err(|e| bad(format!("task {id}: bad {what} {s:?}: {e}")))?
        .with_timezone(&Utc);
    let whole = DateTime::from_timestamp(t.timestamp(), 0).unwrap_or(t);
    Ok((whole, t.timestamp_subsec_nanos() == 0))
}

fn utc_midnight(t: DateTime<Utc>) -> Option<NaiveDate> {
    (t.time() == chrono::NaiveTime::MIN).then(|| t.date_naive())
}

fn local_midnight(t: DateTime<Utc>, tz: chrono_tz::Tz) -> Option<NaiveDate> {
    let local = t.with_timezone(&tz);
    (local.time() == chrono::NaiveTime::MIN).then(|| local.date_naive())
}

/// The calendar day when the instant is an all-day marker: a whole second at
/// midnight in UTC (with `utc_days`), else at midnight in the store zone `tz`.
fn all_day_date(
    t: DateTime<Utc>,
    whole: bool,
    tz: chrono_tz::Tz,
    utc_days: bool,
) -> Option<NaiveDate> {
    if !whole {
        return None;
    }
    let utc = utc_midnight(t).filter(|_| utc_days);
    utc.or_else(|| local_midnight(t, tz))
}

fn to_when(s: &str, what: &str, id: &str, tz: chrono_tz::Tz, utc_days: bool) -> Result<When> {
    let (t, whole) = parse_ts(s, what, id)?;
    Ok(all_day_date(t, whole, tz, utc_days).map_or(When::At(t), When::AllDay))
}

/// Tasks deleted in Google, and the past occurrences of a repeat.
fn left_out(g: &GTask) -> bool {
    g.deleted == Some(true) || g.visibility.as_deref() == Some("PAST_HIDDEN")
}

fn current_start(g: &GTask) -> Option<&GSchedule> {
    g.scheduled_time.iter().flatten().rfind(|s| s.current)
}

/// Whether midnight in UTC is a day in this Takeout, as in older exports.
/// Newer ones write days at midnight in the account's zone, and then it is a
/// time (5 pm in Los Angeles). A file doesn't say which it is, so the more
/// common of the two midnights decides; a tie leaves it a day.
fn has_utc_days(file: &GFile, tz: chrono_tz::Tz) -> bool {
    let (mut utc, mut local) = (0, 0);
    let tasks = file.items.iter().flat_map(|l| &l.items);
    for g in tasks.filter(|g| g.created.is_some() && !left_out(g)) {
        let start = current_start(g).and_then(|s| parse_ts(&s.start, "", "").ok());
        if let Some((t, true)) = start {
            match (utc_midnight(t).is_some(), local_midnight(t, tz).is_some()) {
                (true, false) => utc += 1,
                (false, true) => local += 1,
                _ => {}
            }
        }
    }
    utc >= local
}

/// One non-deleted task, validated and ready to be written.
struct Prep<'a> {
    g: &'a GTask,
    list: usize,
    uuid: Uuid,
    when: Option<When>,
    deadline: Option<NaiveDate>,
    status: TaskStatus,
    starred_time: Option<DateTime<Utc>>,
    completed: Option<DateTime<Utc>>,
    updated: Option<DateTime<Utc>>,
    created: Option<DateTime<Utc>>,
    parent: Option<usize>,
    order: String,
}

fn google_uuid(id: &str) -> Uuid {
    Uuid::new_v5(&VELVET_NAMESPACE, format!("google:{id}").as_bytes())
}

fn list_uuid(id: &str) -> Uuid {
    Uuid::new_v5(&VELVET_NAMESPACE, format!("google-list:{id}").as_bytes())
}

fn prepare<'a>(
    file: &'a GFile,
    tz: chrono_tz::Tz,
    report: &mut ImportReport,
) -> Result<Vec<Prep<'a>>> {
    let utc_days = has_utc_days(file, tz);
    let mut repeats = std::collections::BTreeSet::new();
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for (li, list) in file.items.iter().enumerate() {
        for g in &list.items {
            if left_out(g) {
                report.skipped += 1;
                continue;
            }
            if !seen.insert(g.id.as_str()) {
                // The same Google task twice in one file: the first one wins.
                report.skipped += 1;
                continue;
            }
            let id = g.id.as_str();
            let ts = |v: &Option<String>, what: &str| -> Result<Option<DateTime<Utc>>> {
                v.as_deref()
                    .map(|s| parse_ts(s, what, id).map(|p| p.0))
                    .transpose()
            };
            let status = match g.status.as_deref() {
                None | Some("needsAction") => TaskStatus::Open,
                Some("completed") => TaskStatus::Completed,
                Some(other) => return Err(bad(format!("task {id}: unknown status {other:?}"))),
            };
            let current = current_start(g);
            // Takeout tasks (they have `created`) carry the deadline in `due`;
            // API tasks carry the date in `due` and the deadline in `deadline`.
            let takeout = g.created.is_some();
            let (when, deadline) = if takeout {
                let when = current
                    .map(|s| to_when(&s.start, "scheduled_time", id, tz, utc_days))
                    .transpose()?;
                let deadline = g
                    .due
                    .as_deref()
                    .map(|d| {
                        let (t, whole) = parse_ts(d, "due", id)?;
                        Ok::<NaiveDate, VelvetError>(
                            all_day_date(t, whole, tz, true)
                                .unwrap_or_else(|| t.with_timezone(&tz).date_naive()),
                        )
                    })
                    .transpose()?;
                (when, deadline)
            } else {
                let when = match (current, &g.due) {
                    (Some(s), _) => Some(to_when(&s.start, "scheduled_time", id, tz, true)?),
                    (None, Some(d)) => Some(to_when(d, "due", id, tz, true)?),
                    (None, None) => None,
                };
                let deadline = g
                    .deadline
                    .as_ref()
                    .map(|d| {
                        NaiveDate::from_ymd_opt(d.date.year, d.date.month, d.date.day)
                            .ok_or_else(|| bad(format!("task {id}: bad deadline date")))
                    })
                    .transpose()?;
                (when, deadline)
            };
            if g.task_recurrence_id.is_some() {
                let title = g.title.as_deref().unwrap_or("").trim();
                repeats.insert(
                    if title.is_empty() {
                        "(untitled)"
                    } else {
                        title
                    }
                    .to_string(),
                );
            }
            out.push(Prep {
                g,
                list: li,
                uuid: google_uuid(id),
                when,
                deadline,
                status,
                starred_time: ts(&g.star_time, "star_time")?,
                completed: ts(&g.completed, "completed")?,
                updated: ts(&g.updated, "updated")?,
                created: ts(&g.created, "created")?,
                parent: None,
                order: String::new(),
            });
        }
    }
    report.repeats = repeats.into_iter().collect();
    Ok(out)
}

/// A parent is kept only when it is in the import, in the same list, and not a
/// subtask itself; everything else becomes top-level.
fn resolve_parents(preps: &mut [Prep]) {
    let by_id: HashMap<&str, usize> = preps
        .iter()
        .enumerate()
        .map(|(i, p)| (p.g.id.as_str(), i))
        .collect();
    let level1: Vec<Option<usize>> = preps
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let parent = *by_id.get(p.g.parent.as_deref()?)?;
            (parent != i && preps[parent].list == p.list).then_some(parent)
        })
        .collect();
    for (i, p) in preps.iter_mut().enumerate() {
        p.parent = level1[i].filter(|&parent| level1[parent].is_none());
    }
}

/// Newest `created` first (tasks without one last), then Google id.
fn fallback_cmp(a: &Prep, b: &Prep) -> Ordering {
    match (a.created, b.created) {
        (Some(x), Some(y)) => y.cmp(&x),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
    .then_with(|| a.g.id.cmp(&b.g.id))
}

/// Assigns `order` per (list, parent): ascending `position` first, then the
/// rest newest-created first, then Google id.
fn assign_orders(preps: &mut [Prep]) {
    let mut groups: HashMap<(usize, Option<usize>), Vec<usize>> = HashMap::new();
    for (i, p) in preps.iter().enumerate() {
        groups.entry((p.list, p.parent)).or_default().push(i);
    }
    for mut members in groups.into_values() {
        members.sort_by(|&a, &b| {
            let (pa, pb) = (&preps[a], &preps[b]);
            match (&pa.g.position, &pb.g.position) {
                (Some(x), Some(y)) => x.cmp(y).then_with(|| pa.g.id.cmp(&pb.g.id)),
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                (None, None) => fallback_cmp(pa, pb),
            }
        });
        for (idx, key) in members
            .iter()
            .copied()
            .zip(spread_keys(members.len(), None))
        {
            preps[idx].order = key;
        }
    }
}

impl<S: Storage> Store<S> {
    /// Imports a Takeout or Google Tasks API dump. See the module docs.
    pub async fn import_google(&mut self, json: &str) -> Result<ImportReport> {
        let file: GFile = serde_json::from_str(json).map_err(|e| bad(e.to_string()))?;
        let mut report = ImportReport {
            lists_created: 0,
            tasks_created: 0,
            tasks_updated: 0,
            skipped: 0,
            repeats: Vec::new(),
        };
        let tz = self.index().tz;
        let mut preps = prepare(&file, tz, &mut report)?;
        resolve_parents(&mut preps);
        assign_orders(&mut preps);

        let now = DateTime::from_timestamp(Utc::now().timestamp(), 0).unwrap_or_else(Utc::now);
        let mut ops = self.begin();
        let index = self.index().clone();
        let keys = self
            .plan_lists(&index, &file, &mut ops, &mut report)
            .await?;

        // A task deleted here stays deleted.
        let deleted = |id: TaskId| {
            let prev = index.task(id);
            prev.is_some_and(|t| t.status == TaskStatus::Deleted)
        };
        for p in &preps {
            let list = keys[p.list].clone();
            let parent = p.parent.map(|i| TaskId(preps[i].uuid));
            let parent = parent.filter(|p| !deleted(*p));
            let id = TaskId(p.uuid);
            if deleted(id) {
                report.skipped += 1;
                continue;
            }
            let prev = index.task(id);
            let starred_at = (p.g.starred == Some(true)).then(|| {
                p.starred_time
                    .or(prev.and_then(|t| t.starred_at))
                    .unwrap_or(now)
            });
            let completed_at = (p.status == TaskStatus::Completed).then(|| {
                p.completed
                    .or(p.updated)
                    .or(prev.and_then(|t| t.completed_at))
                    .unwrap_or(now)
            });
            let mut rec = match prev {
                Some(t) => t.clone(),
                None => TaskRecord {
                    id,
                    title: String::new(),
                    details: String::new(),
                    list: list.clone(),
                    parent: None,
                    order: None,
                    when: None,
                    deadline: None,
                    starred_at: None,
                    status: TaskStatus::Open,
                    repeat: None,
                    iter: None,
                    iter_type: None,
                    iter_count: 1,
                    wait: None,
                    entry: Some(p.created.unwrap_or(now)),
                    completed_at: None,
                    completed_with: None,
                    series_end: None,
                    google_id: None,
                    nag: None,
                    priority: None,
                    tags: vec![],
                },
            };
            rec.title = p.g.title.clone().unwrap_or_default();
            rec.details = p.g.notes.clone().unwrap_or_default();
            rec.list = list;
            rec.parent = parent;
            rec.order = Some(p.order.clone());
            rec.when = p.when.clone();
            // Keep reminding needs a date.
            if rec.when.is_none() {
                rec.nag = None;
            }
            // Google's deadline overwrites ours only when it has one (a deadline set in
            // Velvet survives a re-import), and never on a repeating task: the core
            // rejects that combination.
            if rec.iter.is_none() && p.deadline.is_some() {
                rec.deadline = p.deadline;
            }
            fit_rule(&mut rec, None, tz);
            rec.starred_at = starred_at;
            rec.status = p.status;
            rec.completed_at = completed_at;
            rec.google_id = Some(p.g.id.clone());

            match prev {
                None => {
                    let mut data = TaskData::create(p.uuid, &mut ops);
                    write_task_fields(&mut data, &rec, None, tz, &mut ops);
                    report.tasks_created += 1;
                }
                Some(prev) => {
                    let mut data = self
                        .load_data(p.uuid)
                        .await?
                        .ok_or_else(|| VelvetError::Corrupt(format!("task {} vanished", p.uuid)))?;
                    let before = ops.len();
                    write_task_fields(&mut data, &rec, Some(prev), tz, &mut ops);
                    if ops.len() > before {
                        report.tasks_updated += 1;
                    }
                }
            }
        }
        self.commit_import(ops).await?;
        Ok(report)
    }

    /// Maps every Google list to a `ListKey`, queueing record creation for new lists.
    async fn plan_lists(
        &mut self,
        index: &Index,
        file: &GFile,
        ops: &mut Operations,
        report: &mut ImportReport,
    ) -> Result<Vec<ListKey>> {
        let my_tasks = file
            .items
            .iter()
            .position(|l| {
                l.title
                    .as_deref()
                    .is_some_and(|t| t.trim().eq_ignore_ascii_case("my tasks"))
            })
            .unwrap_or(0);
        let mut names = ListNames::new(index);
        // The default list keeps its Google name (people rename it, to
        // "Inbox" say), unless My Tasks was already renamed here.
        if index.meta.my_tasks_name.is_none()
            && let Some(title) = file.items.get(my_tasks).and_then(|l| l.title.as_deref())
        {
            let name = clip_name(title.trim(), "");
            let key = name.to_lowercase();
            if !name.is_empty() && key != "my tasks" && !names.taken.contains(&key) {
                self.update_meta(ops, |m| m.my_tasks_name = Some(name))
                    .await?;
                names.taken.insert(key);
            }
        }
        let mut keys = Vec::with_capacity(file.items.len());
        for (i, list) in file.items.iter().enumerate() {
            if i == my_tasks {
                keys.push(ListKey::MyTasks);
                continue;
            }
            let uuid = list_uuid(&list.id);
            if let Some(key) = live_list(index, uuid) {
                keys.push(key);
                continue;
            }
            let title = list.title.as_deref().unwrap_or_default();
            let key = self
                .add_import_list(index, &mut names, uuid, title, ops)
                .await?;
            report.lists_created += 1;
            keys.push(key);
        }
        Ok(keys)
    }
}

#[cfg(test)]
mod tests {
    use crate::error::VelvetError;
    use crate::keys::VELVET_NAMESPACE;
    use crate::model::*;
    use crate::test_support::mem_store;
    use crate::views;
    use chrono::{NaiveDate, TimeZone, Utc};
    use uuid::Uuid;

    const TAKEOUT: &str = include_str!("../tests/fixtures/google_takeout_small.json");
    const API: &str = include_str!("../tests/fixtures/google_api_small.json");
    const TZ: chrono_tz::Tz = chrono_tz::UTC;

    fn tid(g: &str) -> TaskId {
        TaskId(Uuid::new_v5(
            &VELVET_NAMESPACE,
            format!("google:{g}").as_bytes(),
        ))
    }

    #[test]
    fn clip_name_trims_trailing_space() {
        let name = format!("{} tail", "a".repeat(195));
        let clipped = super::clip_name(&name, " (2)");
        assert_eq!(clipped, format!("{} (2)", "a".repeat(195)));
        assert_eq!(super::clip_name("abc ", ""), "abc");
    }

    #[tokio::test]
    async fn import_takeout_maps_fields() {
        let mut s = mem_store(TZ).await;
        let r = s.import_google(TAKEOUT).await.unwrap();
        assert_eq!(
            r,
            ImportReport {
                lists_created: 1,
                tasks_created: 5,
                tasks_updated: 0,
                skipped: 1,
                repeats: vec![]
            }
        );
        let ix = s.index();
        assert_eq!(ix.tasks.len(), 5);
        assert!(ix.task(tid("t-deleted")).is_none());

        let n = ix.task(tid("t-notes")).unwrap();
        assert_eq!(n.title, "Water the ferns");
        assert_eq!(n.details, "Use the blue can.\nTwice a week.");
        assert_eq!(n.list, ListKey::MyTasks);
        assert_eq!(n.google_id.as_deref(), Some("t-notes"));
        assert_eq!(n.status, TaskStatus::Open);
        assert_eq!(n.parent, None);

        let st = ix.task(tid("t-star")).unwrap();
        assert_eq!(
            st.starred_at,
            Some(Utc.with_ymd_and_hms(2026, 1, 2, 7, 30, 15).unwrap())
        );

        let d = ix.task(tid("t-done")).unwrap();
        assert_eq!(d.status, TaskStatus::Completed);
        assert_eq!(
            d.completed_at,
            Some(Utc.with_ymd_and_hms(2026, 1, 3, 12, 0, 0).unwrap())
        );

        let ad = ix.task(tid("t-allday")).unwrap();
        assert_eq!(ad.list, ListKey::Named("Errands".into()));
        assert_eq!(
            ad.when,
            Some(When::AllDay(NaiveDate::from_ymd_opt(2026, 3, 8).unwrap()))
        );
        let ti = ix.task(tid("t-timed")).unwrap();
        assert_eq!(
            ti.when,
            Some(When::At(
                Utc.with_ymd_and_hms(2026, 3, 9, 15, 30, 0).unwrap()
            ))
        );
        let list_uuid = Uuid::new_v5(&VELVET_NAMESPACE, b"google-list:list-errands");
        assert_eq!(ix.lists[&list_uuid].name, "Errands");
    }

    #[tokio::test]
    async fn import_api_preserves_subtasks_and_order() {
        let mut s = mem_store(TZ).await;
        // Only list in the file: it becomes My Tasks.
        s.import_google(API).await.unwrap();
        let ix = s.index();
        let get = |g: &str| ix.task(tid(g)).unwrap();
        assert_eq!(get("p-child-a").parent, Some(tid("p-parent")));
        assert_eq!(get("p-child-b").parent, Some(tid("p-parent")));
        assert_eq!(get("p-grandchild").parent, None, "subtask of a subtask");
        assert_eq!(get("p-orphan").parent, None, "missing parent");
        assert_eq!(get("p-parent").list, ListKey::MyTasks);
        assert_eq!(
            get("p-parent").when,
            Some(When::AllDay(NaiveDate::from_ymd_opt(2026, 4, 1).unwrap()))
        );
        let ord = |g: &str| get(g).order.clone().unwrap();
        assert!(ord("p-child-a") < ord("p-child-b"));
        // top level by position: parent(1), grandchild(1 tie -> id), orphan(3), last(9)
        assert!(ord("p-parent") < ord("p-orphan"));
        assert!(ord("p-orphan") < ord("p-last"));
        // the view shows the subtasks under their parent
        let view = views::list_view(
            ix,
            &ListKey::MyTasks,
            crate::test_support::today(),
            crate::test_support::now(),
        )
        .unwrap();
        let parent = view
            .open
            .iter()
            .find(|n| n.task.id == tid("p-parent"))
            .unwrap();
        let subs: Vec<&str> = parent.subtasks.iter().map(|t| t.title.as_str()).collect();
        assert_eq!(subs, ["First step", "Second step"]);
    }

    #[tokio::test]
    async fn import_is_idempotent_and_atomic() {
        let mut s = mem_store(TZ).await;
        s.import_google(TAKEOUT).await.unwrap();
        let before = s.index().clone();
        let r = s.import_google(TAKEOUT).await.unwrap();
        assert_eq!(r.tasks_created, 0);
        assert_eq!(r.tasks_updated, 0);
        assert_eq!(r.lists_created, 0);
        assert_eq!(*s.index(), before);

        let edited = TAKEOUT.replace("Call the plumber", "Call the electrician");
        let r = s.import_google(&edited).await.unwrap();
        assert_eq!(r.tasks_updated, 1);
        assert_eq!(r.tasks_created, 0);
        assert_eq!(
            s.index().task(tid("t-star")).unwrap().title,
            "Call the electrician"
        );

        let before = s.index().clone();
        // Valid JSON that is not a takeout: no `items` at all.
        for not_takeout in ["{}", r#"{"kind":"tasks#taskLists"}"#, "[]", "null"] {
            let err = s.import_google(not_takeout).await.unwrap_err();
            assert!(
                matches!(err, VelvetError::InvalidInput(_)),
                "{not_takeout}: {err:?}"
            );
        }
        // An explicit empty `items` is an empty takeout.
        let r = s.import_google(r#"{"items":[]}"#).await.unwrap();
        assert_eq!(
            (r.lists_created, r.tasks_created, r.tasks_updated, r.skipped),
            (0, 0, 0, 0)
        );
        let err = s.import_google("{ not json").await.unwrap_err();
        assert!(matches!(err, VelvetError::InvalidInput(_)), "{err:?}");
        let err = s
            .import_google(r#"{"items":[{"id":"l","items":[{"id":"x","status":"bogus"}]}]}"#)
            .await
            .unwrap_err();
        assert!(matches!(err, VelvetError::InvalidInput(_)), "{err:?}");
        assert_eq!(*s.index(), before);
    }

    #[tokio::test]
    async fn reimport_overwrites_google_fields_only() {
        let mut s = mem_store(TZ).await;
        s.import_google(TAKEOUT).await.unwrap();
        s.update_task(
            tid("t-notes"),
            TaskPatch {
                title: Some("Edited".into()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        let r = s.import_google(TAKEOUT).await.unwrap();
        assert_eq!(r.tasks_updated, 1);
        assert_eq!(
            s.index().task(tid("t-notes")).unwrap().title,
            "Water the ferns"
        );
    }

    #[tokio::test]
    async fn non_google_fields_survive_a_reimport() {
        let mut s = mem_store(TZ).await;
        s.import_google(TAKEOUT).await.unwrap();
        let dl = NaiveDate::from_ymd_opt(2026, 4, 1).unwrap();
        s.update_task(
            tid("t-notes"),
            TaskPatch {
                deadline: Some(Some(dl)),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        let before = s.index().clone();
        let r = s.import_google(TAKEOUT).await.unwrap();
        assert_eq!(
            (r.lists_created, r.tasks_created, r.tasks_updated),
            (0, 0, 0)
        );
        assert_eq!(*s.index(), before);
        assert_eq!(s.index().task(tid("t-notes")).unwrap().deadline, Some(dl));
    }

    #[tokio::test]
    async fn a_deleted_task_stays_deleted_after_a_reimport() {
        let mut s = mem_store(TZ).await;
        s.import_google(TAKEOUT).await.unwrap();
        let (deleted, done) = (tid("t-notes"), tid("t-star"));
        s.delete_task(deleted).await.unwrap();
        s.complete(done).await.unwrap();
        let r = s.import_google(TAKEOUT).await.unwrap();
        // One more is deleted in the file itself.
        assert_eq!((r.tasks_created, r.tasks_updated, r.skipped), (0, 1, 2));
        let status = |id| s.index().task(id).unwrap().status;
        assert_eq!(status(deleted), TaskStatus::Deleted);
        assert_eq!(status(done), TaskStatus::Open);
    }

    #[tokio::test]
    async fn a_subtask_moved_out_of_a_deleted_task_is_kept_by_a_reimport() {
        let mut s = mem_store(TZ).await;
        s.import_google(API).await.unwrap();
        let (parent, child) = (tid("p-parent"), tid("p-child-a"));
        let out = MoveTo {
            list: ListKey::MyTasks,
            parent: None,
            after: None,
        };
        s.move_task(child, out).await.unwrap();
        s.delete_task(parent).await.unwrap();
        s.import_google(API).await.unwrap();
        assert_eq!(s.index().task(parent).unwrap().status, TaskStatus::Deleted);
        let child = s.index().task(child).unwrap();
        assert_eq!((child.status, child.parent), (TaskStatus::Open, None));
    }

    #[tokio::test]
    async fn repeat_survives_a_reimport() {
        let mut s = mem_store(TZ).await;
        s.import_google(TAKEOUT).await.unwrap();
        let rule = RepeatRule {
            freq: Freq::Weekly,
            interval: 1,
            weekdays: vec![],
            monthly: None,
            end: RepeatEnd::Never,
        };
        s.update_task(
            tid("t-allday"),
            TaskPatch {
                repeat: Some(Some(rule.clone())),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        let before = s.index().clone();
        s.import_google(TAKEOUT).await.unwrap();
        assert_eq!(*s.index(), before);
        assert_eq!(s.index().task(tid("t-allday")).unwrap().repeat, Some(rule));
    }

    #[tokio::test]
    async fn starred_and_completed_fallbacks_are_kept_on_reimport() {
        let json = r#"{"items":[{"id":"l","title":"My Tasks","items":[
            {"id":"star-no-time","title":"s","status":"needsAction","starred":true},
            {"id":"not-starred","title":"n","status":"needsAction","starred":false,
             "star_time":"2026-01-02T07:30:15Z"},
            {"id":"done-updated","title":"u","status":"completed",
             "updated":"2026-02-01T10:00:00Z"},
            {"id":"done-bare","title":"b","status":"completed"}]}]}"#;
        let mut s = mem_store(TZ).await;
        s.import_google(json).await.unwrap();
        let ix = s.index().clone();
        let star = ix.task(tid("star-no-time")).unwrap().starred_at;
        let bare = ix.task(tid("done-bare")).unwrap().completed_at;
        // Without a star time the import time is used, and a task that is not starred stays so.
        assert!(star.is_some());
        assert_eq!(ix.task(tid("not-starred")).unwrap().starred_at, None);
        // Completion falls back to `updated`, then to the import time.
        assert_eq!(
            ix.task(tid("done-updated")).unwrap().completed_at,
            Some(Utc.with_ymd_and_hms(2026, 2, 1, 10, 0, 0).unwrap())
        );
        assert!(bare.is_some());
        // A re-import keeps those fallbacks instead of stamping a new time.
        let r = s.import_google(json).await.unwrap();
        assert_eq!(r.tasks_updated, 0);
        assert_eq!(*s.index(), ix);
        assert_eq!(
            s.index().task(tid("star-no-time")).unwrap().starred_at,
            star
        );
        assert_eq!(s.index().task(tid("done-bare")).unwrap().completed_at, bare);
    }

    #[tokio::test]
    async fn api_fixture_import_is_idempotent() {
        let mut s = mem_store(TZ).await;
        let first = s.import_google(API).await.unwrap();
        assert!(first.tasks_created > 0);
        let before = s.index().clone();
        let again = s.import_google(API).await.unwrap();
        assert_eq!(
            (
                again.lists_created,
                again.tasks_created,
                again.tasks_updated
            ),
            (0, 0, 0)
        );
        assert_eq!(*s.index(), before);
    }

    #[tokio::test]
    async fn a_bad_task_after_valid_ones_imports_nothing() {
        let mut s = mem_store(TZ).await;
        let before = s.index().clone();
        let ops = s.num_local_operations().await.unwrap();
        for bad in [
            r#"{"id":"x","title":"x","status":"bogus"}"#,
            r#"{"id":"x","title":"x","status":"needsAction","due":"not a date"}"#,
            r#"{"id":"x","title":"x","status":"completed","completed":"nope"}"#,
        ] {
            let json = format!(
                r#"{{"items":[{{"id":"a","title":"A","items":[
                {{"id":"ok1","title":"one","status":"needsAction"}},
                {{"id":"ok2","title":"two","status":"needsAction"}}]}},
                {{"id":"b","title":"B","items":[{bad}]}}]}}"#
            );
            let err = s.import_google(&json).await.unwrap_err();
            assert!(matches!(err, VelvetError::InvalidInput(_)), "{err:?}");
            assert_eq!(*s.index(), before, "{bad}");
            assert_eq!(s.num_local_operations().await.unwrap(), ops, "{bad}");
        }
    }

    #[tokio::test]
    async fn list_identity_and_name_collisions() {
        let mut s = mem_store(TZ).await;
        s.create_list("errands").await.unwrap();
        s.import_google(TAKEOUT).await.unwrap();
        // collides case-insensitively with a different existing list
        let t = s.index().task(tid("t-allday")).unwrap();
        assert_eq!(t.list, ListKey::Named("Errands (2)".into()));
        // the user renames the imported list; re-import keeps the name, no suffix
        s.rename_list(&ListKey::Named("Errands (2)".into()), "Chores")
            .await
            .unwrap();
        let r = s.import_google(TAKEOUT).await.unwrap();
        assert_eq!(
            (r.lists_created, r.tasks_created, r.tasks_updated),
            (0, 0, 0)
        );
        assert_eq!(
            s.index().task(tid("t-allday")).unwrap().list,
            ListKey::Named("Chores".into())
        );
        let names: Vec<String> = views::lists(
            s.index(),
            crate::test_support::today(),
            crate::test_support::now(),
        )
        .into_iter()
        .map(|l| l.name)
        .collect();
        assert!(names.contains(&"Chores".to_string()) && names.contains(&"errands".to_string()));
        assert!(!names.iter().any(|n| n.starts_with("Errands")), "{names:?}");
    }

    #[tokio::test]
    async fn my_tasks_by_title_and_fallback_to_first() {
        let json = r#"{"items":[
            {"id":"a","title":"Other","items":[{"id":"1","title":"one","status":"needsAction"}]},
            {"id":"b","title":"My Tasks","items":[{"id":"2","title":"two","status":"needsAction"}]}]}"#;
        let mut s = mem_store(TZ).await;
        s.import_google(json).await.unwrap();
        assert_eq!(s.index().task(tid("2")).unwrap().list, ListKey::MyTasks);
        assert_eq!(
            s.index().task(tid("1")).unwrap().list,
            ListKey::Named("Other".into())
        );
        assert_eq!(s.index().meta.my_tasks_name, None);
        let json = json.replace("My Tasks", "Zed");
        let mut s = mem_store(TZ).await;
        s.import_google(&json).await.unwrap();
        assert_eq!(s.index().task(tid("1")).unwrap().list, ListKey::MyTasks);
    }

    #[tokio::test]
    async fn default_list_keeps_its_google_name() {
        let json = r#"{"items":[
            {"id":"a","title":"Inbox","items":[{"id":"1","title":"one","status":"needsAction"}]},
            {"id":"b","title":"Errands","items":[]}]}"#;
        let mut s = mem_store(TZ).await;
        s.import_google(json).await.unwrap();
        assert_eq!(s.index().task(tid("1")).unwrap().list, ListKey::MyTasks);
        assert_eq!(s.index().meta.my_tasks_name.as_deref(), Some("Inbox"));
        // A rename made in Velvet survives a re-import.
        s.rename_list(&ListKey::MyTasks, "Mine").await.unwrap();
        s.import_google(json).await.unwrap();
        assert_eq!(s.index().meta.my_tasks_name.as_deref(), Some("Mine"));
    }

    #[tokio::test]
    async fn dates_status_and_order_without_position() {
        let json = r#"{"items":[{"id":"l","title":"My Tasks","items":[
          {"id":"c","title":"b-title","status":"needsAction","due":"2026-05-01T00:00:00.000Z"},
          {"id":"b","title":"a-title","status":"needsAction","due":"2026-05-01T00:00:00Z"},
          {"id":"u","title":"undated","status":"needsAction"},
          {"id":"e","title":"early","status":"needsAction","scheduled_time":[
              {"current":true,"start":"2026-04-01T00:00:00.000Z"},
              {"current":true,"start":"2026-04-02T10:00:00.500Z"}]},
          {"id":"f","title":"frac","status":"needsAction","due":"2026-05-01T09:00:00.5Z"},
          {"id":"d1","title":"done","status":"completed","updated":"2026-01-09T01:02:03Z"},
          {"id":"stale","title":"stale","status":"needsAction","scheduled_time":[{"current":false,"start":"2026-04-01T00:00:00Z"}]}
        ]}]}"#;
        let mut s = mem_store(TZ).await;
        s.import_google(json).await.unwrap();
        let ix = s.index();
        let g = |i: &str| ix.task(tid(i)).unwrap();
        // last current entry wins, sub-second kept as instant (truncated to seconds)
        assert_eq!(
            g("e").when,
            Some(When::At(
                Utc.with_ymd_and_hms(2026, 4, 2, 10, 0, 0).unwrap()
            ))
        );
        // fractional zero is all-day; nonzero fraction is timed
        assert!(matches!(g("c").when, Some(When::AllDay(_))));
        assert!(matches!(g("b").when, Some(When::AllDay(_))));
        assert!(matches!(g("f").when, Some(When::At(_))));
        assert_eq!(g("stale").when, None);
        assert_eq!(
            g("d1").completed_at,
            Some(Utc.with_ymd_and_hms(2026, 1, 9, 1, 2, 3).unwrap())
        );
        // no `created` anywhere: order falls back to the Google id
        let mut ids = ["e", "c", "b", "f", "u", "d1", "stale"];
        ids.sort_by_key(|i| g(i).order.clone().unwrap());
        assert_eq!(ids, ["b", "c", "d1", "e", "f", "stale", "u"]);
    }

    const TAKEOUT_2026: &str = include_str!("../tests/fixtures/google_takeout_2026.json");
    const LA: chrono_tz::Tz = chrono_tz::America::Los_Angeles;

    fn day(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    fn one(extra: &str) -> String {
        format!(
            r#"{{"items":[{{"id":"l","title":"My Tasks","items":[{{"id":"a","title":"t"{extra}}}]}}]}}"#
        )
    }

    #[tokio::test]
    async fn takeout_2026_all_day_and_timed() {
        let mut s = mem_store(LA).await;
        s.import_google(TAKEOUT_2026).await.unwrap();
        let ix = s.index();
        assert_eq!(
            ix.task(tid("dateonly")).unwrap().when,
            Some(When::AllDay(day(2026, 12, 8)))
        );
        assert_eq!(
            ix.task(tid("timed")).unwrap().when,
            Some(When::At(
                Utc.with_ymd_and_hms(2026, 12, 23, 17, 0, 0).unwrap()
            ))
        );
        assert_eq!(
            ix.task(tid("rep-now")).unwrap().when,
            Some(When::AllDay(day(2026, 12, 8)))
        );
    }

    #[tokio::test]
    async fn timed_task_stays_timed_in_store_zone() {
        let mut s = mem_store(LA).await;
        let json = one(r#","scheduled_time":[{"current":true,"start":"2026-12-23T17:00:00Z"}]"#);
        s.import_google(&json).await.unwrap();
        assert_eq!(
            s.index().task(tid("a")).unwrap().when,
            Some(When::At(
                Utc.with_ymd_and_hms(2026, 12, 23, 17, 0, 0).unwrap()
            ))
        );
    }

    #[tokio::test]
    async fn all_day_in_store_zone_ahead_of_utc() {
        let mut s = mem_store(chrono_tz::Asia::Tokyo).await;
        let json = one(r#","scheduled_time":[{"current":true,"start":"2026-12-07T15:00:00Z"}]"#);
        s.import_google(&json).await.unwrap();
        assert_eq!(
            s.index().task(tid("a")).unwrap().when,
            Some(When::AllDay(day(2026, 12, 8)))
        );
    }

    /// A Takeout with one task for each start; the ids are "0", "1" and so on.
    fn starts(starts: &[&str]) -> String {
        let tasks: Vec<String> = starts
            .iter()
            .enumerate()
            .map(|(n, start)| {
                format!(
                    r#"{{"id":"{n}","title":"t","created":"2026-06-01T10:00:00Z",
                    "scheduled_time":[{{"current":true,"start":"{start}"}}]}}"#
                )
            })
            .collect();
        format!(
            r#"{{"items":[{{"id":"l","title":"My Tasks","items":[{}]}}]}}"#,
            tasks.join(",")
        )
    }

    /// 5 pm in Los Angeles is midnight in UTC, which older exports wrote for a day.
    #[tokio::test]
    async fn the_files_other_dates_tell_a_day_from_a_time() {
        let five = Utc.with_ymd_and_hms(2026, 7, 2, 0, 0, 0).unwrap();
        let (first, second) = ("2026-07-01T07:00:00Z", "2026-07-02T00:00:00Z");
        for (dates, last) in [
            // Days are at local midnight here, so this one is 5 pm on 1 July.
            (vec![first, first, second], When::At(five)),
            // Can't tell: a day, as before.
            (vec![first, second], When::AllDay(day(2026, 7, 2))),
            (vec![second], When::AllDay(day(2026, 7, 2))),
        ] {
            let mut s = mem_store(LA).await;
            let json = starts(&dates);
            s.import_google(&json).await.unwrap();
            let when = |n: usize| s.index().task(tid(&n.to_string())).unwrap().when.clone();
            assert_eq!(when(dates.len() - 1), Some(last), "{dates:?}");
            if dates.len() > 1 {
                assert_eq!(when(0), Some(When::AllDay(day(2026, 7, 1))));
            }
            let again = s.import_google(&json).await.unwrap();
            assert_eq!(again.tasks_updated, 0);
        }

        // An older export, with one task at local midnight.
        let mut dates = vec![second; 20];
        dates.push(first);
        let mut s = mem_store(LA).await;
        s.import_google(&starts(&dates)).await.unwrap();
        for n in 0..20 {
            let t = s.index().task(tid(&n.to_string())).unwrap();
            assert_eq!(t.when, Some(When::AllDay(day(2026, 7, 2))));
        }
    }

    /// A deadline has no time, and an API dump writes every date in UTC.
    #[tokio::test]
    async fn deadlines_and_api_dates_stay_days() {
        let json = starts(&["2026-07-01T07:00:00Z", "2026-07-01T07:00:00Z"]).replace(
            r#""items":[{"id":"0""#,
            r#""items":[
            {"id":"takeout","created":"2026-06-01T10:00:00Z","due":"2026-07-02T00:00:00Z"},
            {"id":"api","due":"2026-07-02T00:00:00Z"},
            {"id":"0""#,
        );
        let mut s = mem_store(LA).await;
        s.import_google(&json).await.unwrap();
        let get = |id: &str| s.index().task(tid(id)).unwrap();
        assert_eq!(get("takeout").deadline, Some(day(2026, 7, 2)));
        assert_eq!(get("api").when, Some(When::AllDay(day(2026, 7, 2))));
    }

    #[tokio::test]
    async fn past_hidden_occurrences_skipped() {
        let mut s = mem_store(LA).await;
        let r = s.import_google(TAKEOUT_2026).await.unwrap();
        let ix = s.index();
        assert!(ix.task(tid("rep-old1")).is_none());
        assert!(ix.task(tid("rep-old2")).is_none());
        assert!(ix.task(tid("rep-now")).is_some());
        assert_eq!(r.skipped, 2);
    }

    #[tokio::test]
    async fn past_hidden_parent_orphans_children() {
        let json = r#"{"items":[{"id":"l","title":"My Tasks","items":[
            {"id":"p","title":"p","visibility":"PAST_HIDDEN"},
            {"id":"c","title":"c","parent":"p"}]}]}"#;
        let mut s = mem_store(LA).await;
        s.import_google(json).await.unwrap();
        assert!(s.index().task(tid("p")).is_none());
        assert_eq!(s.index().task(tid("c")).unwrap().parent, None);
    }

    #[tokio::test]
    async fn takeout_due_is_deadline() {
        let mut s = mem_store(LA).await;
        s.import_google(TAKEOUT_2026).await.unwrap();
        let dl = s.index().task(tid("dl")).unwrap();
        assert_eq!(dl.deadline, Some(day(2026, 12, 4)));
        assert_eq!(dl.when, None);

        let mut s = mem_store(LA).await;
        let json = r#"{"items":[{"id":"l","items":[{"id":"a","title":"t","due":"2026-05-01T00:00:00Z","deadline":{"date":{"year":2026,"month":5,"day":3}}}]}]}"#;
        s.import_google(json).await.unwrap();
        let a = s.index().task(tid("a")).unwrap();
        assert_eq!(a.when, Some(When::AllDay(day(2026, 5, 1))));
        assert_eq!(a.deadline, Some(day(2026, 5, 3)));

        let bad = json.replace("\"day\":3", "\"day\":33");
        let err = s.import_google(&bad).await.unwrap_err();
        assert!(matches!(err, VelvetError::InvalidInput(_)), "{err:?}");
    }

    #[tokio::test]
    async fn reimport_keeps_deadline_on_repeating_task() {
        let mut s = mem_store(LA).await;
        s.import_google(TAKEOUT_2026).await.unwrap();
        let rule = RepeatRule {
            freq: Freq::Weekly,
            interval: 1,
            weekdays: vec![],
            monthly: None,
            end: RepeatEnd::Never,
        };
        s.update_task(
            tid("dl"),
            TaskPatch {
                deadline: Some(None),
                when: Some(Some(When::AllDay(day(2026, 12, 4)))),
                repeat: Some(Some(rule)),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        s.import_google(TAKEOUT_2026).await.unwrap();
        assert_eq!(s.index().task(tid("dl")).unwrap().deadline, None);
    }

    #[tokio::test]
    async fn reimport_fits_a_yearly_rule_to_its_date() {
        let mut s = mem_store(LA).await;
        let json = r#"{"items":[{"id":"l","items":[{"id":"a","title":"t","due":"2096-06-05T00:00:00Z"}]}]}"#;
        s.import_google(json).await.unwrap();
        let rule = RepeatRule {
            freq: Freq::Yearly,
            interval: 1,
            weekdays: vec![],
            monthly: None,
            end: RepeatEnd::Never,
        };
        let patch = TaskPatch {
            when: Some(Some(When::AllDay(day(2096, 2, 29)))),
            repeat: Some(Some(rule)),
            ..Default::default()
        };
        s.update_task(tid("a"), patch).await.unwrap();
        let iter = |s: &crate::store::Store<_>| s.index().task(tid("a")).unwrap().iter.clone();
        assert!(iter(&s).unwrap().contains("BYMONTH=2"));
        s.import_google(json).await.unwrap();
        assert_eq!(iter(&s).as_deref(), Some("FREQ=YEARLY;INTERVAL=1"));
    }

    #[tokio::test]
    async fn order_newest_created_first() {
        let mut s = mem_store(LA).await;
        s.import_google(TAKEOUT_2026).await.unwrap();
        let ix = s.index();
        let ord = |g: &str| ix.task(tid(g)).unwrap().order.clone().unwrap();
        // newest created first: dateonly (18:51:45) > star (18:51:39) > timed (Dec 4)
        assert!(ord("dateonly") < ord("star"));
        assert!(ord("star") < ord("timed"));
        assert!(ord("sub2") < ord("sub1"));

        let json = r#"{"items":[{"id":"l","title":"My Tasks","items":[
            {"id":"a","title":"no created"},
            {"id":"b","title":"old","created":"2020-01-01T00:00:00Z"}]}]}"#;
        let mut s = mem_store(LA).await;
        s.import_google(json).await.unwrap();
        let ix = s.index();
        assert!(ix.task(tid("b")).unwrap().order < ix.task(tid("a")).unwrap().order);
    }

    #[tokio::test]
    async fn repeats_listed_once_per_title() {
        let mut s = mem_store(LA).await;
        let r = s.import_google(TAKEOUT_2026).await.unwrap();
        assert_eq!(r.repeats, ["Repeat test", "Sub repeat"]);

        let json = TAKEOUT_2026.replace(
            r#""id": "rep2","#,
            r#""id": "rep3", "task_recurrence_id": "R3", "status": "needsAction", "created": "2026-12-01T10:00:00Z"},
        {"kind": "tasks#task", "id": "rep2","#,
        );
        let mut s = mem_store(LA).await;
        let r = s.import_google(&json).await.unwrap();
        assert_eq!(r.repeats, ["(untitled)", "Repeat test", "Sub repeat"]);
    }

    #[tokio::test]
    async fn reimport_2026_changes_nothing() {
        let mut s = mem_store(LA).await;
        s.import_google(TAKEOUT_2026).await.unwrap();
        let r = s.import_google(TAKEOUT_2026).await.unwrap();
        assert_eq!((r.tasks_created, r.tasks_updated), (0, 0));
    }

    /// Aggregate-only check against a private Takeout file:
    /// `VELVET_REAL_TAKEOUT=<path> cargo test -p velvet-core --release real_takeout -- --ignored --nocapture`
    #[tokio::test]
    #[ignore]
    async fn real_takeout_aggregates() {
        let Ok(path) = std::env::var("VELVET_REAL_TAKEOUT") else {
            eprintln!("VELVET_REAL_TAKEOUT not set; skipping");
            return;
        };
        let json = std::fs::read_to_string(path).unwrap();
        let mut s = mem_store(TZ).await;
        let t = std::time::Instant::now();
        let r = s.import_google(&json).await.unwrap();
        eprintln!("first import: {r:?} in {:?}", t.elapsed());
        let ix = s.index();
        let mut counts: Vec<usize> =
            views::lists(ix, crate::test_support::today(), crate::test_support::now())
                .iter()
                .map(|l| ix.tasks.values().filter(|t| t.list == l.key).count())
                .collect();
        counts.sort_unstable();
        eprintln!(
            "lists: {}, tasks per list (sorted): {counts:?}",
            counts.len()
        );
        let t = std::time::Instant::now();
        let r2 = s.import_google(&json).await.unwrap();
        eprintln!("second import: {r2:?} in {:?}", t.elapsed());
        assert_eq!(
            (r2.tasks_created, r2.tasks_updated, r2.lists_created),
            (0, 0, 0)
        );
    }
}
