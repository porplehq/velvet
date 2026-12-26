//! Combining this device with the server of its own account when the server's
//! history isn't the one this device knows: it was restored from a backup or
//! emptied. Nothing is asked and nothing any side holds is dropped.
//!
//! [`fetch`] reads what the server has, [`plan`] compares it with this device,
//! property by property, and the store takes the plan in one transaction. What
//! this device has over the server is then sent by an ordinary sync, with the
//! times it was changed at, so that other devices compare it as usual.
//!
//! Where both sides have a value and they differ:
//! - a change that was made to replace the other one wins, whatever the times
//!   say, as clocks differ. The server's history has it after the one of this
//!   device, or this device made it to the value that the server still has. (An
//!   ordinary sync compares the times before it sends, so what comes later in the
//!   history with an earlier time was made by somebody who had seen the other);
//! - otherwise the later change wins, by the times of the operations. Where one
//!   isn't known, the record's `modified` is the latest it can be, and the value
//!   that the other side's change replaced is the older one. Such a time is
//!   marked as a guess when it is sent ([`GUESS`]), and never beats what was
//!   changed offline here.
//!
//! A property that was removed leaves nothing in the record, so its removal is
//! sent too: another device may still have the value.
//!
//! The server keeps its history, so a record it lacks was lost with a version,
//! unless the history says that it was removed.
//!
//! The same is done after the account's key was replaced. The new history starts
//! with every change of the old one ([`History::operations`]), so a device that
//! comes back finds what it had among the values that were replaced since, also
//! when it doesn't know when it got it.
//!
//! When a restored server has the account again as it was before that, a device
//! with the newer key uploads what it has ([`everything`]).
//!
//! An account without tasks is filled in the same way, by a copy
//! ([`crate::store::Store`]'s `upload`). What it sends begins with an id
//! ([`signed`]) that the device noted before, so that it knows its own part
//! again if it had to stop ([`begun_by`]). A merge into another account with
//! tasks works like that too ([`missing`]).

use crate::error::{Result, VelvetError};
use crate::keys::{
    ACCOUNT_PREFIX, END, ENTRY, KIND, KIND_LIST, META_UUID, MODIFIED, SCHEMA, SCHEMA_VERSION,
    STATUS, decode_ts, encode_ts,
};
use crate::store::journal::{Did, Entry, Journal};
use crate::sync::{is_gone, is_not_sealed, is_unknown, key_error, map_sync_error};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use std::collections::{BTreeSet, HashMap, HashSet};
use taskchampion::Operation;
use taskchampion::server::{GetVersionResult, Server};
use uuid::Uuid;

pub(crate) type TaskMap = HashMap<String, String>;

/// TaskChampion's `SyncOp`, which is private.
#[derive(Debug, Clone, Deserialize)]
enum Op {
    Create {
        uuid: Uuid,
    },
    Delete {
        uuid: Uuid,
    },
    Update {
        uuid: Uuid,
        property: String,
        value: Option<String>,
        timestamp: DateTime<Utc>,
    },
}

impl Op {
    fn did(&self) -> Option<Did<'_>> {
        match self {
            Op::Update {
                uuid,
                property,
                timestamp,
                ..
            } => Some(Did::Set(*uuid, property, *timestamp)),
            Op::Delete { uuid } => Some(Did::Removed(*uuid)),
            Op::Create { .. } => None,
        }
    }
}

#[derive(Deserialize)]
struct Version {
    operations: Vec<Op>,
}

fn read(segment: &[u8]) -> Result<Vec<Op>> {
    let version: Version = serde_json::from_slice(segment)
        .map_err(|e| VelvetError::Corrupt(format!("a version from the server: {e}")))?;
    Ok(version.operations)
}

/// All the server has.
#[derive(Default)]
pub(crate) struct History {
    versions: Vec<(Uuid, Vec<Op>)>,
}

impl History {
    /// All changes in it, as they were made.
    pub(crate) fn operations(&self) -> Vec<Operation> {
        let mut live = HashSet::new();
        let ops = self.versions.iter().flat_map(|(_, ops)| ops);
        ops.filter_map(|op| match op {
            Op::Create { uuid } => live
                .insert(*uuid)
                .then_some(Operation::Create { uuid: *uuid }),
            Op::Delete { uuid } => live.remove(uuid).then(|| Operation::Delete {
                uuid: *uuid,
                old_task: TaskMap::new(),
            }),
            Op::Update {
                uuid,
                property,
                value,
                timestamp,
            } => live
                .contains(uuid)
                .then(|| update(*uuid, property, None, value.as_ref(), *timestamp)),
        })
        .collect()
    }

    /// For the journal of a device that combined with it.
    pub(crate) fn entry(&self, account: Option<Uuid>) -> Entry {
        let versions = self.versions.iter().map(|(id, _)| *id).collect();
        let ops = self.versions.iter().flat_map(|(_, ops)| ops);
        Entry::new(account, Uuid::nil(), versions, ops.filter_map(Op::did))
    }

    pub(crate) fn has(&self, version: Uuid) -> bool {
        version.is_nil() || self.versions.iter().any(|(id, _)| *id == version)
    }

    /// Every record that was ever in it.
    #[cfg(feature = "native")]
    pub(crate) fn created(&self) -> HashSet<Uuid> {
        let ops = self.versions.iter().flat_map(|(_, ops)| ops);
        let created = ops.filter_map(|op| match op {
            Op::Create { uuid } => Some(*uuid),
            _ => None,
        });
        created.collect()
    }

    /// What was put there by `upload` ([`signed`]), or later.
    pub(crate) fn created_since(&self, upload: Uuid) -> HashSet<Uuid> {
        let created = |ops: &[Op]| -> HashSet<Uuid> {
            let ids = ops.iter().filter_map(|op| match op {
                Op::Create { uuid } => Some(*uuid),
                _ => None,
            });
            ids.collect()
        };
        let all = self.versions.iter().map(|(_, ops)| created(ops));
        all.skip_while(|ids| !ids.contains(&upload))
            .flatten()
            .collect()
    }

    /// Who put the first tasks or lists there. `upload`: this device's.
    pub(crate) fn begun_by(&self, upload: Option<Uuid>) -> Begun {
        for (_, ops) in &self.versions {
            let mut created = ops.iter().filter_map(|op| match op {
                Op::Create { uuid } => Some(*uuid),
                _ => None,
            });
            if created.clone().any(|id| Some(id) == upload) {
                return Begun::Here;
            }
            // Another upload's id is removed again at once.
            let removed = |id| {
                ops.iter()
                    .any(|op| matches!(op, Op::Delete { uuid } if *uuid == id))
            };
            if created.any(|id| id != META_UUID && !removed(id)) {
                return Begun::Elsewhere;
            }
        }
        Begun::Not
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Begun {
    /// There are none, at most settings.
    Not,
    Here,
    Elsewhere,
}

/// `ops` with the id of an upload: a record that is removed again at once, so
/// that no device ever has it.
pub(crate) fn signed(id: Uuid, ops: Vec<Operation>) -> Vec<Operation> {
    let remove = Operation::Delete {
        uuid: id,
        old_task: TaskMap::new(),
    };
    let mut all = vec![Operation::Create { uuid: id }, remove];
    all.extend(ops);
    all
}

/// Reads the server's whole history, for a sync.
pub(crate) async fn fetch(server: &mut dyn Server) -> Result<History> {
    let mut history = History::default();
    fetch_new(server, &mut history).await.map(|()| history)
}

/// Reads what the server has after `history`, for a sync.
pub(crate) async fn fetch_new(server: &mut dyn Server, history: &mut History) -> Result<()> {
    as_a_sync_says(fetch_more(server, history).await)
}

/// [`History::begun_by`], reading no more than that takes.
pub(crate) async fn begun_by(server: &mut dyn Server, upload: Option<Uuid>) -> Result<Begun> {
    let mut history = History::default();
    let mut met = HashSet::new();
    let mut begun = Begun::Not;
    while begun == Begun::Not && as_a_sync_says(fetch_next(server, &mut history, &mut met).await)? {
        begun = history.begun_by(upload);
    }
    Ok(begun)
}

fn as_a_sync_says<T>(read: Result<T>) -> Result<T> {
    read.map_err(|e| match e {
        VelvetError::WrongKey => VelvetError::SyncRejected(e.to_string()),
        e => e,
    })
}

/// Reads what comes after `history`. A failure keeps what was read until then.
/// A version that can't be decrypted is `WrongKey`, one that can't be read
/// otherwise `Corrupt`.
pub(crate) async fn fetch_more(server: &mut dyn Server, history: &mut History) -> Result<()> {
    let mut met: HashSet<Uuid> = history.versions.iter().map(|(id, _)| *id).collect();
    while fetch_next(server, history, &mut met).await? {}
    Ok(())
}

/// Reads one version, if there is one. `met`: those in `history`.
async fn fetch_next(
    server: &mut dyn Server,
    history: &mut History,
    met: &mut HashSet<Uuid>,
) -> Result<bool> {
    let last = history.versions.last().map_or(Uuid::nil(), |(id, _)| *id);
    let found = server
        .get_child_version(last)
        .await
        .map_err(|e| match is_not_sealed(&e) {
            true => VelvetError::Corrupt("a version from the server isn't encrypted".into()),
            false => key_error(e),
        })?;
    let GetVersionResult::Version {
        version_id,
        history_segment,
        ..
    } = found
    else {
        return Ok(false);
    };
    if !met.insert(version_id) {
        return Err(goes_round());
    }
    history.versions.push((version_id, read(&history_segment)?));
    Ok(true)
}

fn goes_round() -> VelvetError {
    VelvetError::Corrupt("the server's versions go round in a circle".into())
}

/// Reads the versions after `from` up to `to`, at most `limit` of them, for
/// the journal. `None` when they don't lead there.
pub(crate) async fn fetch_earlier(
    server: &mut dyn Server,
    (from, to): (Uuid, Uuid),
    limit: usize,
) -> Result<Option<Entry>> {
    let mut read_to = from;
    let mut met = HashSet::new();
    let mut versions = Vec::new();
    let mut ops = Vec::new();
    while read_to != to && versions.len() < limit {
        let found = match server.get_child_version(read_to).await {
            Err(e) if is_gone(&e) || is_unknown(&e) => return Ok(None),
            found => found.map_err(map_sync_error)?,
        };
        let GetVersionResult::Version {
            version_id,
            history_segment,
            ..
        } = found
        else {
            return Ok(None);
        };
        if !met.insert(version_id) {
            return Err(goes_round());
        }
        read_to = version_id;
        versions.push(version_id);
        ops.extend(read(&history_segment)?);
    }
    let mut entry = Entry::new(None, from, versions, ops.iter().filter_map(Op::did));
    entry.earlier = true;
    Ok(Some(entry))
}

/// This device's side.
pub(crate) struct Device {
    pub records: HashMap<Uuid, TaskMap>,
    pub base: Uuid,
    pub unsynced: Vec<Operation>,
    pub journal: Journal,
}

/// How to combine the two.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Plan {
    /// Changes this device takes from the server.
    pub take: Vec<Operation>,
    /// Changes the server lacks, to be sent, with their times.
    pub give: Vec<Operation>,
    /// How many tasks and lists `give` changes.
    pub put_back: usize,
    /// How many tasks and lists have an unsynced change that gives way.
    pub left_out: usize,
}

/// When something was changed: at `at`, or no later than that.
#[derive(Debug, Clone, Copy)]
struct When {
    at: DateTime<Utc>,
    exact: bool,
}

/// So many nanoseconds after a whole second is a record's `modified`, sent for
/// want of the time itself.
pub(crate) const GUESS: u32 = 1;

/// The time of an operation.
fn time_of(timestamp: DateTime<Utc>) -> When {
    When {
        at: timestamp,
        exact: timestamp.timestamp_subsec_nanos() != GUESS,
    }
}

/// A property on the server.
#[derive(Debug, Clone)]
struct Cell {
    value: Option<String>,
    when: When,
    /// The values it had before this one, and when they were set.
    past: Vec<(Option<String>, DateTime<Utc>)>,
}

impl Cell {
    /// Whether another value replaced `mine`, set at `at`. Without the time
    /// itself the value has to do.
    fn replaced(&self, mine: Option<&String>, at: When) -> bool {
        let mut past = self.past.iter();
        past.any(|(value, set)| value.as_ref() == mine && (!at.exact || *set == at.at))
    }
}

#[derive(Debug, Default)]
struct Rec {
    live: bool,
    /// The last version that changed it.
    touched: usize,
    removed: Option<usize>,
    /// When its properties had been set by then.
    was: HashMap<String, DateTime<Utc>>,
    cells: HashMap<String, Cell>,
}

fn modified(map: &TaskMap) -> DateTime<Utc> {
    map.get(MODIFIED)
        .and_then(|m| decode_ts(m))
        .unwrap_or_default()
}

/// The server's records.
fn replay(history: &History) -> HashMap<Uuid, Rec> {
    let mut recs: HashMap<Uuid, Rec> = HashMap::new();
    for (n, (_, ops)) in history.versions.iter().enumerate() {
        let version = n + 1;
        for op in ops {
            match op {
                Op::Create { uuid } => {
                    let r = recs.entry(*uuid).or_default();
                    if !r.live {
                        *r = Rec {
                            live: true,
                            touched: version,
                            ..Default::default()
                        };
                    }
                }
                Op::Delete { uuid } => {
                    let r = recs.entry(*uuid).or_default();
                    let cells = r.cells.drain();
                    *r = Rec {
                        removed: Some(version),
                        was: cells.map(|(k, c)| (k, c.when.at)).collect(),
                        ..Default::default()
                    };
                }
                Op::Update {
                    uuid,
                    property,
                    value,
                    timestamp,
                } => {
                    let Some(r) = recs.get_mut(uuid).filter(|r| r.live) else {
                        continue;
                    };
                    r.touched = version;
                    let past = match r.cells.remove(property) {
                        Some(mut c) => {
                            c.past.push((c.value, c.when.at));
                            c.past
                        }
                        None => vec![(None, DateTime::<Utc>::MIN_UTC)],
                    };
                    let cell = Cell {
                        value: value.clone(),
                        when: time_of(*timestamp),
                        past,
                    };
                    r.cells.insert(property.clone(), cell);
                }
            }
        }
    }
    recs
}

/// What this device did to a property since its last sync.
struct Unsynced {
    at: DateTime<Utc>,
    /// The value at that sync.
    old: Option<String>,
}

/// This device's unsynced operations, by what they change.
struct Edits {
    edits: HashMap<(Uuid, String), Unsynced>,
    created: HashSet<Uuid>,
    removed: HashSet<Uuid>,
}

impl Edits {
    fn new(ops: &[Operation]) -> Edits {
        let mut e = Edits {
            edits: HashMap::new(),
            created: HashSet::new(),
            removed: HashSet::new(),
        };
        for op in ops {
            match op {
                Operation::Create { uuid } => {
                    e.created.insert(*uuid);
                    e.removed.remove(uuid);
                }
                Operation::Delete { uuid, .. } => {
                    e.removed.insert(*uuid);
                    e.created.remove(uuid);
                }
                Operation::Update {
                    uuid,
                    property,
                    old_value,
                    timestamp,
                    ..
                } => {
                    e.edits
                        .entry((*uuid, property.clone()))
                        .and_modify(|u| u.at = *timestamp)
                        .or_insert_with(|| Unsynced {
                            at: *timestamp,
                            old: old_value.clone(),
                        });
                }
                Operation::UndoPoint => {}
            }
        }
        e
    }
}

/// Works out what each side takes from the other. `None` when this device's
/// last version isn't in `history` though it must be (`own` is false).
pub(crate) fn plan(device: &Device, history: &History, own: bool) -> Result<Option<Plan>> {
    if !own && !history.has(device.base) && !device.base.is_nil() {
        return Ok(None);
    }
    let journal = &device.journal;
    let ids = std::iter::once(Uuid::nil()).chain(history.versions.iter().map(|(id, _)| *id));
    let ids: Vec<Uuid> = ids.collect();
    let seen = ids.iter().rposition(|v| journal.saw(*v));
    // It went through every version there was, and these aren't among them.
    let seen = seen.or_else(|| journal.is_whole().then_some(0));
    let server = replay(history);
    let schema = server
        .get(&META_UUID)
        .and_then(|r| r.cells.get(SCHEMA)?.value.as_deref()?.parse::<u32>().ok());
    if schema.is_some_and(|s| s > SCHEMA_VERSION) {
        return Err(VelvetError::UpdateRequired);
    }

    let local = Edits::new(&device.unsynced);
    // The record's `modified` at the last sync.
    let synced_at = |uuid: Uuid, map: &TaskMap| match local.edits.get(&(uuid, MODIFIED.to_string()))
    {
        Some(u) => u.old.as_deref().and_then(decode_ts).unwrap_or_default(),
        None => modified(map),
    };
    let when = |uuid: Uuid, property: &str, map: &TaskMap| -> When {
        if let Some(u) = local.edits.get(&(uuid, property.to_string())) {
            return time_of(u.at);
        }
        if let Some(at) = journal.changed(uuid, property) {
            return time_of(at);
        }
        // What changed since the last sync is above.
        time_of(synced_at(uuid, map) + chrono::Duration::nanoseconds(GUESS.into()))
    };

    let mut edited: HashMap<Uuid, Vec<&str>> = HashMap::new();
    for (uuid, property) in local.edits.keys() {
        edited.entry(*uuid).or_default().push(property);
    }
    // What this device knows was removed from a record.
    let removed_from = |uuid: Uuid, map: &TaskMap| -> BTreeSet<&str> {
        let edited = edited.get(&uuid).into_iter().flatten().copied();
        let known = journal.properties(uuid).chain(edited);
        known.filter(|p| !map.contains_key(*p)).collect()
    };

    let gone = journal.gone(|uuid| device.records.contains_key(uuid));
    // An unsynced change that somebody would miss: not a stamp that goes with
    // another change, nor a value changed back.
    let is_a_loss = |uuid: Uuid, property: &str, mine: Option<&String>| {
        let edit = local.edits.get(&(uuid, property.to_string()));
        ![MODIFIED, ENTRY, END].contains(&property) && edit.is_some_and(|u| u.old.as_ref() != mine)
    };
    let mut plan = Plan::default();
    let mut changed: HashSet<Uuid> = HashSet::new();
    let mut lost: HashSet<Uuid> = HashSet::new();
    let empty = TaskMap::new();
    let uuids: BTreeSet<Uuid> = device
        .records
        .keys()
        .chain(server.keys())
        .copied()
        .collect();
    for uuid in uuids {
        let here = device.records.get(&uuid);
        let there = server.get(&uuid);
        match (here, there.filter(|r| r.live)) {
            (None, None) => {}
            (Some(map), None) => {
                let removed = there.and_then(|r| r.removed);
                // Not if the server had this very record: an upload got there
                // whose answer was lost, and then somebody removed it.
                let was = there.map(|r| &r.was);
                let sent = |k: &String| was.and_then(|w| w.get(k)) == Some(&when(uuid, k, map).at);
                let created = local.created.contains(&uuid) && !map.keys().any(sent);
                let came_back = created || removed.is_some_and(|v| seen.is_some_and(|k| v <= k));
                if removed.is_some() && !came_back {
                    plan.take.push(Operation::Delete {
                        uuid,
                        old_task: map.clone(),
                    });
                    continue;
                }
                plan.give.push(Operation::Create { uuid });
                let mut properties: Vec<_> = map.iter().collect();
                properties.sort();
                for (k, v) in properties {
                    let at = when(uuid, k, map).at;
                    plan.give.push(update(uuid, k, None, Some(v), at));
                }
                for k in removed_from(uuid, map) {
                    let at = when(uuid, k, map).at;
                    plan.give.push(update(uuid, k, None, None, at));
                }
                changed.insert(uuid);
            }
            (None, Some(rec)) => {
                let known = seen.is_some_and(|k| {
                    rec.touched <= k && !device.base.is_nil() && !journal.saw_before(ids[k])
                });
                if local.removed.contains(&uuid) || known {
                    // Removed here, after what the server has.
                    plan.give.push(Operation::Delete {
                        uuid,
                        old_task: empty.clone(),
                    });
                    changed.insert(uuid);
                    continue;
                }
                plan.take.push(Operation::Create { uuid });
                let mut cells: Vec<_> = rec.cells.iter().collect();
                cells.sort_by_key(|(k, _)| *k);
                for (k, cell) in cells {
                    if let Some(v) = &cell.value {
                        plan.take.push(update(uuid, k, None, Some(v), cell.when.at));
                    }
                }
                // Put back by a device that hadn't heard of the deletion.
                let deleted = gone.get(&uuid).copied().filter(|at| {
                    let status = rec.cells.get(STATUS);
                    status.is_some_and(|c| c.when.at < *at)
                });
                if let Some(at) = deleted {
                    let deleted = "deleted".to_string();
                    let op = update(uuid, STATUS, None, Some(&deleted), at);
                    plan.take.push(op.clone());
                    plan.give.push(op);
                    changed.insert(uuid);
                }
            }
            (Some(map), Some(rec)) => {
                let keys: BTreeSet<&String> = map.keys().chain(rec.cells.keys()).collect();
                let inherited: TaskMap = rec
                    .cells
                    .get(MODIFIED)
                    .and_then(|c| c.value.clone())
                    .map(|m| (MODIFIED.to_string(), m))
                    .into_iter()
                    .collect();
                let absent = Cell {
                    value: None,
                    when: When {
                        at: modified(&inherited),
                        exact: false,
                    },
                    past: Vec::new(),
                };
                // (property, here, there, whether this device's stays, both times,
                // whether the same change was made here again later)
                let mut rows = Vec::new();
                for k in keys {
                    let mine = map.get(k);
                    let found = rec.cells.get(k);
                    let cell = found.unwrap_or(&absent);
                    let theirs = cell.value.as_ref();
                    let at = when(uuid, k, map);
                    let never = found.is_none();
                    let edit = local.edits.get(&(uuid, k.clone()));
                    let stays = never
                        || mine_stays(MineOrTheirs {
                            property: k,
                            mine,
                            cell,
                            at,
                            edit: edit.map(|u| (u.old.as_ref(), journal.changed(uuid, k))),
                        });
                    let again = at.exact && at.at > cell.when.at && !cell.replaced(mine, at);
                    rows.push((k, mine, theirs, stays, at.at, cell.when.at, again));
                }
                for k in removed_from(uuid, map) {
                    if !rec.cells.contains_key(k) {
                        let at = when(uuid, k, map).at;
                        plan.give.push(update(uuid, k, None, None, at));
                    }
                }
                // Deleted there for good: nobody sees what else it gets.
                let deleted = rows.iter().any(|(k, _, theirs, stays, ..)| {
                    *k == STATUS && !stays && theirs.is_some_and(|s| s == "deleted")
                });
                for (k, mine, theirs, stays, at, their_at, again) in rows {
                    if mine == theirs {
                        // A third device may come back with a change made in
                        // between.
                        if again && k != MODIFIED {
                            plan.give.push(update(uuid, k, theirs, mine, at));
                        }
                        continue;
                    }
                    if stays {
                        plan.give.push(update(uuid, k, theirs, mine, at));
                        if k != MODIFIED && !deleted {
                            changed.insert(uuid);
                        }
                    } else {
                        plan.take.push(update(uuid, k, mine, theirs, their_at));
                    }
                    if (deleted || !stays) && is_a_loss(uuid, k, mine) {
                        lost.insert(uuid);
                    }
                }
            }
        }
    }
    // Another device may still have these. This one takes them too, so that all
    // have the same.
    for (uuid, at) in gone.iter().filter(|(uuid, _)| !server.contains_key(uuid)) {
        let set = |k, v: String| update(*uuid, k, None, Some(&v), *at);
        let mark = [
            Operation::Create { uuid: *uuid },
            set(STATUS, "deleted".into()),
            set(MODIFIED, encode_ts(*at)),
        ];
        plan.take.extend(mark.clone());
        plan.give.extend(mark);
    }
    changed.remove(&META_UUID);
    lost.remove(&META_UUID);
    plan.put_back = changed.len();
    plan.left_out = lost.len();
    Ok(Some(plan))
}

fn update(
    uuid: Uuid,
    property: &str,
    old: Option<&String>,
    value: Option<&String>,
    at: DateTime<Utc>,
) -> Operation {
    Operation::Update {
        uuid,
        property: property.to_string(),
        old_value: old.cloned(),
        value: value.cloned(),
        timestamp: at,
    }
}

struct MineOrTheirs<'a> {
    property: &'a str,
    mine: Option<&'a String>,
    cell: &'a Cell,
    at: When,
    /// If it was changed here since the last sync: what it was then, and when
    /// that was set, if this device knows.
    edit: Option<(Option<&'a String>, Option<DateTime<Utc>>)>,
}

/// Whether this device's value of a property stays (see the module's text).
fn mine_stays(p: MineOrTheirs<'_>) -> bool {
    let theirs = p.cell.value.as_ref();
    if p.property == MODIFIED {
        let secs = |v: Option<&String>| v.and_then(|v| v.parse::<i64>().ok());
        return secs(p.mine) > secs(theirs);
    }
    if p.cell.replaced(p.mine, p.at) {
        return false;
    }
    if let Some((old, set)) = p.edit {
        let made_to_theirs = old == theirs && set == Some(p.cell.when.at);
        if made_to_theirs || (p.at.exact && !p.cell.when.exact) {
            return true;
        }
    }
    p.at.at > p.cell.when.at
}

/// An account's client id, and the one that replaced it with a new key.
pub(crate) type Renewed = (Uuid, Uuid);

/// The replaced client ids in the properties of a settings record. Each has a
/// property of its own, so that none is lost whatever two devices say, and
/// whatever their clocks. A record that was merged or copied into another account
/// has some that aren't about it: [`earlier`] finds the way.
pub(crate) fn renewed<'a>(settings: impl Iterator<Item = &'a String>) -> HashSet<Renewed> {
    let ids = settings.filter_map(|p| {
        let (from, to) = p.strip_prefix(ACCOUNT_PREFIX)?.split_once('.')?;
        Some((from.parse().ok()?, to.parse().ok()?))
    });
    ids.collect()
}

/// `id` and the client ids that its account had before. A device that knows an
/// earlier one has the same tasks, and a server that has the account under an
/// earlier one was restored from a backup.
pub(crate) fn earlier(id: Uuid, renewed: &HashSet<Renewed>) -> HashSet<Uuid> {
    let mut all = HashSet::from([id]);
    while let Some((from, _)) = renewed
        .iter()
        .find(|(from, to)| all.contains(to) && !all.contains(from))
    {
        all.insert(*from);
    }
    all
}

/// Notes `renewed` in the settings that `ops` make, if they make any.
pub(crate) fn note_renewed(ops: &mut Vec<Operation>, renewed: &[Renewed]) {
    let settings = |op: &Operation| matches!(op, Operation::Create { uuid } if *uuid == META_UUID);
    if !ops.iter().any(settings) {
        return;
    }
    for (from, to) in renewed {
        let property = format!("{ACCOUNT_PREFIX}{from}.{to}");
        let set = "x".to_string();
        ops.push(update(META_UUID, &property, None, Some(&set), Utc::now()));
    }
}

/// What the account lacks of `device` ([`crate::join::to_merge`]), as changes
/// with the times they were made at.
pub(crate) fn missing(device: &Device, history: &History) -> Result<Vec<Operation>> {
    let mut give = plan(device, history, true)?.unwrap_or_default().give;
    // The rest is about what isn't here: deleted on this device, or left out.
    give.retain(|op| {
        op.get_uuid()
            .is_some_and(|id| device.records.contains_key(&id))
    });
    // The lists first. If only a part arrives, the tasks in a list would count
    // as the account having it, and its own record would be left out.
    let is_list = |id: &Uuid| device.records[id].get(KIND).is_some_and(|k| k == KIND_LIST);
    give.sort_by_key(|op| !op.get_uuid().is_some_and(|id| is_list(&id)));
    Ok(give)
}

/// All that this device has, as changes with the times they were made at, for
/// an account that is empty. With what was deleted: a device that comes later
/// may not have heard of it.
pub(crate) fn everything(device: &Device) -> Result<Vec<Operation>> {
    let plan = plan(device, &History::default(), true)?;
    Ok(plan.unwrap_or_default().give)
}
