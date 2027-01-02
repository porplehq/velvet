//! Task commands (spec §6, §7, §7.2).

use super::Store;
use super::lists::assign_orders;
use super::undo::Step;
use crate::current::{self, fit_rule};
use crate::error::{Result, VelvetError};
use crate::keys::{
    ALLDAY, DEP_PREFIX, DEPENDS, ITER, ITER_TYPE, NAG_MAX, NAG_MIN, SCHEDULED, SERIES_END, START,
    STATUS, STATUS_ITERATIVE, encode_when, valid_nag,
};
use crate::model::*;
use crate::order::key_between;
use crate::record::write_task_fields;
use crate::repeat::{check_schedule, with_last_day};
use crate::successor::{complete_iterative, move_dates, successor_id};
use crate::tags::add_tags;
use crate::views::{
    later_instances, my_order, my_tasks_norm, norm_with, repeats, superseded, when_date,
};
use chrono::{DateTime, Utc};
use std::collections::{BTreeMap, HashMap};
use taskchampion::TaskData;
use taskchampion::storage::Storage;
use taskchampion::{Operation, Operations};
use uuid::Uuid;

/// The `iter_type` Velvet gives the repeats it creates.
const FIXED_PLUS: &str = crate::keys::ITER_TYPE_FIXED_PLUS;

fn invalid<T>(msg: &str) -> Result<T> {
    Err(VelvetError::InvalidInput(msg.to_string()))
}

fn check_nag(minutes: Option<u32>, when: &Option<When>) -> Result<()> {
    let Some(m) = minutes else { return Ok(()) };
    if !valid_nag(m) {
        return Err(VelvetError::InvalidInput(format!(
            "keep reminding takes {NAG_MIN} to {NAG_MAX} minutes"
        )));
    }
    if when.is_none() {
        return invalid("keep reminding needs a date");
    }
    Ok(())
}

fn check_priority(p: Option<&str>) -> Result<()> {
    match p {
        None | Some("H" | "M" | "L") => Ok(()),
        Some(_) => invalid("the priority is H, M or L"),
    }
}

impl<S: Storage> Store<S> {
    /// The task, if it exists and is not deleted.
    fn live_task(&self, id: TaskId) -> Result<TaskRecord> {
        self.index
            .task(id)
            .filter(|t| t.status != TaskStatus::Deleted)
            .cloned()
            .ok_or_else(|| VelvetError::NotFound(format!("task {id}")))
    }

    /// Non-deleted tasks whose parent is `id`, in uuid order.
    pub(super) fn subtasks_of(&self, id: TaskId) -> Vec<TaskRecord> {
        let mut v: Vec<TaskRecord> = self
            .index
            .tasks
            .values()
            .filter(|t| t.parent == Some(id) && t.status != TaskStatus::Deleted)
            .cloned()
            .collect();
        v.sort_by_key(|t| t.id.0);
        v
    }

    /// Open tasks of `list` with the given parent, in My order.
    fn open_siblings(&self, list: &ListKey, parent: Option<TaskId>) -> Vec<TaskRecord> {
        let mt = my_tasks_norm(&self.index);
        let n = norm_with(&mt, list);
        let mut v: Vec<TaskRecord> = self
            .index
            .tasks
            .values()
            .filter(|t| {
                t.status == TaskStatus::Open && t.parent == parent && norm_with(&mt, &t.list) == n
            })
            .cloned()
            .collect();
        v.sort_by(my_order);
        v
    }

    /// Checks `parent` can take a subtask and returns it.
    fn check_parent(&self, parent: TaskId) -> Result<TaskRecord> {
        let p = self.live_task(parent)?;
        if p.status != TaskStatus::Open {
            return invalid("the parent task is completed");
        }
        if p.parent.is_some() {
            return invalid("subtasks are only one level deep");
        }
        if p.iter.is_some() {
            return invalid("a repeating task can't have subtasks");
        }
        Ok(p)
    }

    /// Writes `rec` over `prev` (only changed fields).
    async fn put(
        &mut self,
        ops: &mut Operations,
        prev: &TaskRecord,
        rec: &TaskRecord,
    ) -> Result<()> {
        let mut data = self
            .load_data(prev.id.0)
            .await?
            .ok_or_else(|| VelvetError::Corrupt(format!("task {} vanished", prev.id)))?;
        write_task_fields(&mut data, rec, Some(prev), self.tz, ops);
        // Taskwarrior's `done` stops the clock.
        if rec.status == TaskStatus::Completed
            && prev.status != TaskStatus::Completed
            && data.has(START)
        {
            data.update(START, None, ops);
        }
        Ok(())
    }

    /// Takes back that the series of `id` was deleted at it or before it: it is
    /// completed, reopened or set to repeat, so what follows is wanted.
    async fn lift_series_end(&mut self, ops: &mut Operations, id: TaskId) -> Result<()> {
        let mut ended: Vec<TaskRecord> = self
            .index
            .tasks
            .values()
            .filter(|t| t.series_end.is_some())
            .filter(|t| t.id == id || later_instances(&self.index, t.id).any(|l| l.id == id))
            .cloned()
            .collect();
        ended.sort_by_key(|t| t.id.0);
        for old in ended {
            let mut rec = old.clone();
            rec.series_end = None;
            self.put(ops, &old, &rec).await?;
        }
        Ok(())
    }

    /// Deletes the open occurrences that follow a deleted one: another device
    /// completed it before it knew. Returns whether it wrote anything. Runs
    /// after every sync and can't be undone.
    ///
    /// Every device writes the same, `end` included, so they agree without
    /// waiting for each other.
    pub(super) async fn end_deleted_series(&mut self) -> Result<bool> {
        let mut changed: BTreeMap<Uuid, TaskRecord> = BTreeMap::new();
        for t in self.index.tasks.values() {
            let Some(end) = t.series_end else { continue };
            // Reopened after the delete: it lives, and goes on when completed.
            if t.status == TaskStatus::Open {
                let rec = changed.entry(t.id.0).or_insert_with(|| t.clone());
                rec.series_end = None;
                continue;
            }
            for l in later_instances(&self.index, t.id) {
                // A subtask added elsewhere would be left without its parent.
                if !repeats(l) || !self.subtasks_of(l.id).is_empty() {
                    continue;
                }
                let rec = changed.entry(l.id.0).or_insert_with(|| l.clone());
                rec.completed_at = match (l.completed_at, rec.status) {
                    (None, TaskStatus::Deleted) => rec.completed_at.min(Some(end)),
                    (None, _) => Some(end),
                    (at, _) => at,
                };
                rec.status = TaskStatus::Deleted;
            }
        }
        if changed.is_empty() {
            return Ok(false);
        }
        let mut ops = Operations::new();
        for (uuid, rec) in changed {
            let old = self.live_task(TaskId(uuid))?;
            self.put(&mut ops, &old, &rec).await?;
        }
        // Undo must not take these for a command.
        ops.push(Operation::UndoPoint);
        self.commit(ops).await?;
        Ok(true)
    }

    /// Stores the date a missed repeat shows, and returns the task with it.
    async fn save_shown(&mut self, ops: &mut Operations, t: TaskRecord) -> Result<TaskRecord> {
        let days = current::days_moved(&t, self.today(), self.tz);
        if days == 0 {
            return Ok(t);
        }
        let mut data = self
            .load_data(t.id.0)
            .await?
            .ok_or_else(|| VelvetError::Corrupt(format!("task {} vanished", t.id)))?;
        let mut map: HashMap<String, String> =
            data.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        move_dates(&mut map, days, self.tz);
        if data.has(ALLDAY) && !map.contains_key(ALLDAY) {
            data.update(ALLDAY, None, ops);
        }
        for (k, v) in map {
            if data.get(&k) != Some(v.as_str()) {
                data.update(k, Some(v), ops);
            }
        }
        Ok(current::moved_by(&t, days, self.tz))
    }

    /// Adds or removes the dependency Taskwarrior writes for
    /// `task <parent> modify depends:<child>`: `dep_<child>` = `x` and the
    /// child's uuid in the comma-separated `depends`. Only Velvet's own
    /// subtask changes call this; a mirror the user removed is not re-added.
    async fn mirror(
        &mut self,
        ops: &mut Operations,
        parent: TaskId,
        children: &[TaskId],
        add: bool,
    ) -> Result<()> {
        let Some(mut data) = self.load_data(parent.0).await? else {
            return Ok(());
        };
        let mut ids: Vec<String> = data
            .get(DEPENDS)
            .unwrap_or("")
            .split(',')
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect();
        for child in children {
            let key = format!("{DEP_PREFIX}{}", child.0);
            let child = child.0.to_string();
            if add {
                if data.get(&key) != Some("x") {
                    data.update(key, Some("x".to_string()), ops);
                }
                if !ids.contains(&child) {
                    ids.push(child);
                }
            } else {
                if data.has(&key) {
                    data.update(key, None, ops);
                }
                ids.retain(|s| *s != child);
            }
        }
        let joined = ids.join(",");
        let want = (!joined.is_empty()).then_some(joined);
        if data.get(DEPENDS) != want.as_deref() && (want.is_some() || data.has(DEPENDS)) {
            data.update(DEPENDS, want, ops);
        }
        Ok(())
    }

    pub async fn add_task(&mut self, t: NewTask) -> Result<TaskId> {
        self.insert_task(TaskId(Uuid::new_v4()), t).await
    }

    /// [`Store::add_task`] with the caller's id. Nothing happens when a record
    /// (deleted ones too) has it already, so an add can safely be repeated.
    pub async fn add_task_as(&mut self, id: TaskId, t: NewTask) -> Result<TaskId> {
        if self.load_data(id.0).await?.is_some() {
            self.history.add(Step::Nothing);
            return Ok(id);
        }
        self.insert_task(id, t).await
    }

    async fn insert_task(&mut self, id: TaskId, t: NewTask) -> Result<TaskId> {
        let title = t.title.trim().to_string();
        if title.is_empty() {
            return invalid("task title is empty");
        }
        if let Some(rule) = &t.repeat {
            check_schedule(rule, t.when.as_ref(), t.deadline)?;
            if t.parent.is_some() {
                return invalid("a subtask can't repeat");
            }
        }
        check_nag(t.nag, &t.when)?;
        check_priority(t.priority.as_deref())?;
        let mut tags = Vec::new();
        add_tags(&mut tags, t.tags)?;
        let (list, parent) = match t.parent {
            Some(p) => (self.check_parent(p)?.list, Some(p)),
            None => (self.resolve_list(&t.list)?.key, None),
        };
        let siblings = self.open_siblings(&list, parent);
        let orders = siblings.iter().filter_map(|s| s.order.as_deref());
        let order = if parent.is_some() {
            key_between(orders.max(), None)
        } else {
            key_between(None, orders.min())
        };
        let now = self.now();
        let (iter, iter_type) = match &t.repeat {
            Some(rule) => (Some(rule.to_iter(self.tz)), Some(FIXED_PLUS.to_string())),
            None => (None, None),
        };
        let mut rec = TaskRecord {
            id,
            title,
            details: t.details,
            list,
            parent,
            order: Some(order),
            when: t.when,
            deadline: t.deadline,
            starred_at: t.starred.then_some(now),
            status: TaskStatus::Open,
            repeat: t.repeat,
            iter,
            iter_type,
            iter_count: 1,
            wait: None,
            entry: Some(now),
            completed_at: None,
            completed_with: None,
            series_end: None,
            google_id: None,
            nag: t.nag,
            priority: t.priority,
            tags,
        };
        fit_rule(&mut rec, None, self.tz);
        let mut ops = self.begin();
        let mut data = TaskData::create(id.0, &mut ops);
        write_task_fields(&mut data, &rec, None, self.tz, &mut ops);
        if let Some(p) = parent {
            self.mirror(&mut ops, p, &[id], true).await?;
        }
        self.commit(ops).await?;
        Ok(id)
    }

    pub async fn update_task(&mut self, id: TaskId, p: TaskPatch) -> Result<()> {
        let mut prev = self.live_task(id)?;
        let mut ops = self.begin();
        // The rule counts from the date, so changing it keeps the date shown.
        if p.repeat.is_some() && p.when.is_none() && p.deadline.is_none() {
            prev = self.save_shown(&mut ops, prev).await?;
        }
        let mut rec = prev.clone();
        let when_patched = p.when.is_some();
        let touches_schedule = p.repeat.is_some() || p.when.is_some() || p.deadline.is_some();
        if let Some(title) = p.title {
            let title = title.trim();
            if title.is_empty() {
                return invalid("task title is empty");
            }
            rec.title = title.to_string();
        }
        if let Some(d) = p.details {
            rec.details = d;
        }
        if let Some(when) = p.when {
            rec.when = when;
        }
        if let Some(deadline) = p.deadline {
            rec.deadline = deadline;
        }
        if let Some(nag) = p.nag {
            check_nag(nag, &rec.when)?;
            rec.nag = nag;
        } else if when_patched && rec.when.is_none() {
            rec.nag = None;
        }
        if let Some(priority) = p.priority {
            check_priority(priority.as_deref())?;
            rec.priority = priority;
        }
        rec.tags.retain(|t| !p.remove_tags.contains(t));
        add_tags(&mut rec.tags, p.add_tags)?;
        let repeat_patched = matches!(p.repeat, Some(Some(_)));
        if let Some(repeat) = p.repeat {
            match &repeat {
                // A new or edited rule rewrites `iter`; `iter_type` and
                // `iter_count` stay (a new series starts at 1).
                Some(rule) => {
                    if rec.iter.is_none() {
                        rec.iter_count = 1;
                    }
                    rec.iter = Some(rule.to_iter(self.tz));
                    rec.iter_type.get_or_insert_with(|| FIXED_PLUS.to_string());
                }
                None => {
                    rec.iter = None;
                    rec.iter_type = None;
                }
            }
            rec.repeat = repeat;
        }
        // Only validate what this patch sets; stored state may have been
        // changed by another device. "No deadline" is Velvet's rule for its
        // own edits: setting a deadline on a repeat, or making a task with a
        // deadline repeat. A stored `due` (a Taskwarrior repeat's anchor)
        // stays, and counts as the date a repeat needs.
        if touches_schedule && let Some(rule) = &rec.repeat {
            let sets_deadline = matches!(p.deadline, Some(Some(_)));
            let starts_repeating = prev.repeat.is_none() && repeat_patched;
            rule.validate()?;
            if (sets_deadline || starts_repeating) && rec.deadline.is_some() {
                return invalid("a repeating task can't have a deadline");
            }
            if rec.when.is_none() && rec.deadline.is_none() {
                return invalid("a repeating task needs a date");
            }
        }
        if repeat_patched && !self.subtasks_of(id).is_empty() {
            return invalid("a task with subtasks can't repeat");
        }
        if repeat_patched && rec.parent.is_some() {
            return invalid("a subtask can't repeat");
        }
        // Its next instance is used up, so it would be hidden (`views::superseded`).
        if repeat_patched
            && later_instances(&self.index, id).any(|l| l.status != TaskStatus::Deleted)
        {
            return invalid("this repeat has moved on. Add a new task to repeat it");
        }
        if let Some(star) = p.starred {
            match (star, rec.starred_at) {
                (true, None) => rec.starred_at = Some(self.now()),
                (false, Some(_)) => rec.starred_at = None,
                _ => {}
            }
        }
        if touches_schedule {
            fit_rule(&mut rec, prev.iter.as_deref(), self.tz);
        }
        self.put(&mut ops, &prev, &rec).await?;
        if repeat_patched {
            self.lift_series_end(&mut ops, id).await?;
        }
        self.commit(ops).await
    }

    pub async fn move_task(&mut self, id: TaskId, to: MoveTo) -> Result<()> {
        let prev = self.live_task(id)?;
        let list = match to.parent {
            Some(p) => {
                if p == id {
                    return invalid("a task can't be its own parent");
                }
                if !self.subtasks_of(id).is_empty() {
                    return invalid("a task with subtasks can't become a subtask");
                }
                if prev.iter.is_some() {
                    return invalid("a repeating task can't become a subtask");
                }
                self.check_parent(p)?.list
            }
            None => self.resolve_list(&to.list)?.key,
        };
        let siblings: Vec<TaskRecord> = self
            .open_siblings(&list, to.parent)
            .into_iter()
            .filter(|s| s.id != id)
            .collect();
        let at = match to.after {
            None => 0,
            Some(x) => match siblings.iter().position(|s| s.id == x) {
                Some(i) => i + 1,
                None => return invalid("`after` is not a sibling in the target position"),
            },
        };
        let current: Vec<Option<String>> = siblings.iter().map(|s| s.order.clone()).collect();
        let (keys, inserted) = assign_orders(&current, Some(at));

        let mut ops = self.begin();
        for ((sib, cur), key) in siblings.iter().zip(&current).zip(keys) {
            if cur.is_none() {
                let mut rec = sib.clone();
                rec.order = Some(key);
                self.put(&mut ops, sib, &rec).await?;
            }
        }
        let mut rec = prev.clone();
        rec.list = list.clone();
        rec.parent = to.parent;
        rec.order = inserted;
        self.put(&mut ops, &prev, &rec).await?;
        if prev.parent != to.parent {
            if let Some(old) = prev.parent {
                self.mirror(&mut ops, old, &[id], false).await?;
            }
            if let Some(new) = to.parent {
                self.mirror(&mut ops, new, &[id], true).await?;
            }
        }
        for child in self.subtasks_of(id) {
            let mut c = child.clone();
            c.list = list.clone();
            self.put(&mut ops, &child, &c).await?;
        }
        self.commit_or_nothing(ops).await
    }

    /// The open next instance of the completed repeating task `id`, if it has one.
    fn open_successor(&self, id: TaskId) -> Option<TaskId> {
        let sid = TaskId(successor_id(id.0));
        self.index
            .task(sid)
            .filter(|t| t.status == TaskStatus::Open && t.iter.is_some())
            .map(|t| t.id)
    }

    /// Adds the successor `complete_iterative` built to `ops`: a new record, or
    /// the deleted one at the same id brought back as exactly this map (what
    /// TaskChampion would have spawned). A live record there is left as it is.
    async fn spawn_successor(
        &mut self,
        ops: &mut Operations,
        sid: Uuid,
        map: HashMap<String, String>,
    ) -> Result<()> {
        let mut keys: Vec<&String> = map.keys().collect();
        keys.sort();
        match self.load_data(sid).await? {
            None => {
                let mut data = TaskData::create(sid, ops);
                for k in keys {
                    data.update(k.clone(), Some(map[k].clone()), ops);
                }
            }
            Some(mut data) if data.get(STATUS) == Some("deleted") => {
                for k in keys {
                    if data.get(k) != Some(map[k].as_str()) {
                        data.update(k.clone(), Some(map[k].clone()), ops);
                    }
                }
                let mut stale: Vec<String> = data
                    .iter()
                    .map(|(k, _)| k.clone())
                    .filter(|k| !map.contains_key(k))
                    .collect();
                stale.sort();
                for k in stale {
                    data.update(k, None, ops);
                }
            }
            Some(_) => {}
        }
        Ok(())
    }

    /// Completes a task (and its open subtasks). Returns the id of the next
    /// instance when the task repeats.
    pub async fn complete(&mut self, id: TaskId) -> Result<Option<TaskId>> {
        let prev = self.live_task(id)?;
        if prev.status == TaskStatus::Completed {
            self.history.add(Step::Nothing);
            return Ok(self.open_successor(id));
        }
        let now = self.now();
        let mut ops = self.begin();
        self.lift_series_end(&mut ops, id).await?;
        let mut successor = None;
        let mut data = self
            .load_data(id.0)
            .await?
            .ok_or_else(|| VelvetError::Corrupt(format!("task {id} vanished")))?;
        // Merging an un-complete with another device's complete can take the
        // rule (the task then completes as a one-off) or only its type.
        if data.get(STATUS) == Some(STATUS_ITERATIVE) && data.has(ITER) {
            // Only the keys TaskChampion changes on completion are written;
            // everything else on the record stays as it is.
            let mut map: HashMap<String, String> =
                data.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
            map.remove(SERIES_END);
            // An all-day date set in another time zone is midnight there, which
            // can be the day before here: a rule for Mondays would count from a
            // Sunday.
            if let Some(when @ When::AllDay(_)) = &prev.when
                && let Some(scheduled) = map.get_mut(SCHEDULED)
            {
                *scheduled = encode_when(when, self.tz).0;
            }
            // It is the occurrence shown that is done, and the next one
            // follows that. Otherwise a missed 23:00 done at 21:00 would give
            // today's 23:00 again. The completed task keeps its stored date:
            // another device may be setting it, and a write could undo that.
            let days = current::days_moved(&prev, self.today(), self.tz);
            move_dates(&mut map, days, self.tz);
            map.entry(ITER_TYPE.to_string())
                .or_insert_with(|| FIXED_PLUS.to_string());
            // What follows is on the last day of a shorter month too.
            if let Some(iter) = map.get_mut(ITER)
                && let Some(new) = with_last_day(iter)
            {
                *iter = new;
            }
            let mut shown = current::moved_by(&prev, days, self.tz);
            fit_rule(&mut shown, None, self.tz);
            if shown.iter != prev.iter
                && let Some(iter) = shown.iter
            {
                map.insert(ITER.to_string(), iter);
            }
            let done = complete_iterative(&map, id.0, now, self.tz)?;
            // TaskChampion's changes, plus what Taskwarrior's `done` does: it
            // stops the clock.
            let mut changes = done.completed;
            changes.push((START.to_string(), None));
            for (k, v) in changes {
                if data.get(&k) != v.as_deref() && (v.is_some() || data.has(&k)) {
                    data.update(k, v, &mut ops);
                }
            }
            if let Some((sid, smap)) = done.successor {
                self.spawn_successor(&mut ops, sid, smap).await?;
                successor = Some(TaskId(sid));
            }
        } else {
            let mut rec = prev.clone();
            rec.status = TaskStatus::Completed;
            rec.completed_at = Some(now);
            self.put(&mut ops, &prev, &rec).await?;
        }
        for child in self.subtasks_of(id) {
            if child.status != TaskStatus::Open {
                continue;
            }
            let mut c = child.clone();
            c.status = TaskStatus::Completed;
            c.completed_at = Some(now);
            c.completed_with = Some(id);
            self.put(&mut ops, &child, &c).await?;
        }
        self.commit(ops).await?;
        Ok(successor)
    }

    /// [`Store::complete`] from a reminder that was for `fire_at`. Does nothing
    /// when that occurrence is completed, or the repeat has moved on from it.
    pub async fn complete_reminded(
        &mut self,
        id: TaskId,
        fire_at: DateTime<Utc>,
    ) -> Result<Option<TaskId>> {
        let t = self.live_task(id)?;
        let gone = if t.iter.is_some() {
            let shown = current::shown(&t, self.today(), self.tz);
            let when = shown.when.as_ref().map(|w| when_date(w, self.tz));
            // A widget completes a task that only has a deadline, too.
            when.or(shown.deadline) != Some(fire_at.with_timezone(&self.tz).date_naive())
        } else {
            t.status == TaskStatus::Completed
        };
        if gone {
            self.history.add(Step::Nothing);
            return Ok(None);
        }
        self.complete(id).await
    }

    /// Reopens a completed task and the subtasks that completed with it.
    ///
    /// A repeating task takes its rule back from its open successor, which is
    /// deleted. When the successor is gone, deleted, completed or no longer
    /// repeats, the task reopens as a one-off: the series lives on (or ended)
    /// without it.
    pub async fn uncomplete(&mut self, id: TaskId) -> Result<()> {
        let prev = self.live_task(id)?;
        if prev.status != TaskStatus::Completed {
            self.history.add(Step::Nothing);
            return Ok(());
        }
        let now = self.now();
        let mut ops = self.begin();
        self.lift_series_end(&mut ops, id).await?;
        let mut rec = prev.clone();
        rec.status = TaskStatus::Open;
        rec.completed_at = None;
        rec.completed_with = None;
        // A subtask can't stay under a completed parent: it goes to the top.
        let parent_done = prev
            .parent
            .and_then(|p| self.index.task(p))
            .is_some_and(|p| p.status == TaskStatus::Completed);
        if parent_done {
            if let Some(p) = prev.parent {
                self.mirror(&mut ops, p, &[id], false).await?;
            }
            rec.parent = None;
            let siblings = self.open_siblings(&prev.list, None);
            rec.order = Some(key_between(
                None,
                siblings.iter().filter_map(|s| s.order.as_deref()).min(),
            ));
        }
        let successor = self
            .index
            .task(TaskId(successor_id(id.0)))
            .filter(|t| t.status == TaskStatus::Open && t.iter.is_some())
            .cloned();
        if let Some(succ) = &successor {
            rec.iter = succ.iter.clone();
            rec.iter_type = succ
                .iter_type
                .clone()
                .or_else(|| Some(FIXED_PLUS.to_string()));
            rec.iter_count = succ.iter_count.saturating_sub(1).max(1);
            rec.repeat = succ.repeat.clone();
            // The next one may have been moved to another day.
            fit_rule(&mut rec, None, self.tz);
        }
        self.put(&mut ops, &prev, &rec).await?;
        if let Some(succ) = successor {
            // Deleted as Taskwarrior deletes: the status and an end time.
            let mut gone = succ.clone();
            gone.status = TaskStatus::Deleted;
            gone.completed_at = Some(now);
            self.put(&mut ops, &succ, &gone).await?;
        }
        for child in self.subtasks_of(id) {
            if child.status == TaskStatus::Completed && child.completed_with == Some(id) {
                let mut c = child.clone();
                c.status = TaskStatus::Open;
                c.completed_at = None;
                c.completed_with = None;
                self.put(&mut ops, &child, &c).await?;
            }
        }
        self.commit(ops).await
    }

    /// Deletes a task and its subtasks.
    pub async fn delete_task(&mut self, id: TaskId) -> Result<()> {
        let prev = self.live_task(id)?;
        let mut ops = self.begin();
        let now = self.now();
        // Instances the series has moved past would show again without it.
        let mut past: Vec<TaskRecord> = self
            .index
            .tasks
            .values()
            .filter(|t| superseded(&self.index, t))
            .filter(|t| later_instances(&self.index, t.id).any(|l| l.id == id))
            .cloned()
            .collect();
        if prev.status != TaskStatus::Open {
            past.clear();
        }
        past.sort_by_key(|t| t.id.0);
        // A deleted parent keeps its own dep_*/depends, as in Taskwarrior.
        for old in std::iter::once(prev.clone())
            .chain(self.subtasks_of(id))
            .chain(past)
        {
            let mut rec = old.clone();
            rec.status = TaskStatus::Deleted;
            // Taskwarrior stamps `end` on delete when it is missing.
            rec.completed_at.get_or_insert(now);
            // The occurrence deleted, not the ones the series had moved past.
            if old.id == id && repeats(&old) {
                rec.series_end = Some(now);
            }
            self.put(&mut ops, &old, &rec).await?;
        }
        // A deleted subtask leaves its parent's dependencies.
        if let Some(p) = prev.parent {
            self.mirror(&mut ops, p, &[id], false).await?;
        }
        self.commit(ops).await
    }

    /// Deletes every completed task of `list`; returns how many.
    pub async fn delete_completed(&mut self, list: &ListKey) -> Result<usize> {
        let key = self.resolve_list(list)?.key;
        let mt = my_tasks_norm(&self.index);
        let n = norm_with(&mt, &key);
        let mut done: Vec<TaskRecord> = self
            .index
            .tasks
            .values()
            .filter(|t| t.status == TaskStatus::Completed && norm_with(&mt, &t.list) == n)
            .cloned()
            .collect();
        done.sort_by_key(|t| t.id.0);
        let mut ops = self.begin();
        for old in &done {
            let mut rec = old.clone();
            rec.status = TaskStatus::Deleted;
            self.put(&mut ops, old, &rec).await?;
        }
        // Completed subtasks of a surviving parent leave its dependencies.
        let gone: Vec<TaskId> = done.iter().map(|t| t.id).collect();
        let mut by_parent: Vec<(TaskId, Vec<TaskId>)> = Vec::new();
        for old in &done {
            if let Some(p) = old.parent.filter(|p| !gone.contains(p)) {
                match by_parent.iter_mut().find(|(q, _)| *q == p) {
                    Some((_, v)) => v.push(old.id),
                    None => by_parent.push((p, vec![old.id])),
                }
            }
        }
        for (p, kids) in by_parent {
            self.mirror(&mut ops, p, &kids, false).await?;
        }
        self.commit_or_nothing(ops).await?;
        Ok(done.len())
    }
}

#[cfg(test)]
mod tests {
    use crate::error::VelvetError;
    use crate::model::*;
    use crate::store::Store;
    use crate::successor::successor_id;
    use crate::test_support::mem_store;
    use crate::views;
    use chrono::{DateTime, NaiveDate, TimeZone, Utc};
    use chrono_tz::Tz;
    use std::collections::HashMap;
    use taskchampion::TaskData;
    use taskchampion::storage::inmemory::InMemoryStorage;
    use uuid::Uuid;

    const TZ: Tz = chrono_tz::UTC;

    fn new(title: &str) -> NewTask {
        NewTask {
            list: ListKey::MyTasks,
            parent: None,
            title: title.into(),
            details: String::new(),
            when: None,
            deadline: None,
            starred: false,
            repeat: None,
            nag: None,
            priority: None,
            tags: vec![],
        }
    }

    async fn raw(s: &mut Store<InMemoryStorage>, id: TaskId, key: &str) -> Option<String> {
        let d = s.load_data(id.0).await.unwrap().unwrap();
        d.get(key).map(str::to_string)
    }

    fn invalid(r: crate::error::Result<impl Sized>) -> bool {
        matches!(r, Err(VelvetError::InvalidInput(_)))
    }

    #[tokio::test]
    async fn nag_is_stored_needs_a_date_and_goes_with_it_in_one_undo() {
        let mut s = mem_store(TZ).await;
        let nag = |n| TaskPatch {
            nag: Some(n),
            ..TaskPatch::default()
        };
        let when = |w| TaskPatch {
            when: Some(w),
            ..TaskPatch::default()
        };
        let every = |m| NewTask {
            when: Some(day(5)),
            nag: Some(m),
            ..new("t")
        };
        for bad in [0, 4, 1441] {
            assert!(invalid(s.add_task(every(bad)).await), "{bad}");
        }
        let dateless = NewTask {
            when: None,
            ..every(15)
        };
        assert!(invalid(s.add_task(dateless).await));
        let id = s.add_task(every(15)).await.unwrap();
        assert_eq!(raw(&mut s, id, "velvet_nag").await.as_deref(), Some("15"));
        assert!(invalid(s.update_task(id, nag(Some(3))).await));

        // Another date keeps it; removing the date removes it, and Undo
        // brings both back.
        s.update_task(id, when(Some(day(6)))).await.unwrap();
        assert_eq!(s.index().task(id).unwrap().nag, Some(15));
        s.update_task(id, when(None)).await.unwrap();
        assert_eq!(raw(&mut s, id, "velvet_nag").await, None);
        s.undo().await.unwrap();
        let t = s.index().task(id).unwrap();
        assert_eq!((t.when.clone(), t.nag), (Some(day(6)), Some(15)));

        s.update_task(id, nag(None)).await.unwrap();
        assert_eq!(raw(&mut s, id, "velvet_nag").await, None);
        let none = s.add_task(new("no date")).await.unwrap();
        assert!(invalid(s.update_task(none, nag(Some(15))).await));
        // The date and the reminding in one edit.
        let both = TaskPatch {
            when: Some(Some(day(5))),
            ..nag(Some(20))
        };
        s.update_task(none, both).await.unwrap();
        assert_eq!(s.index().task(none).unwrap().nag, Some(20));
    }

    #[tokio::test]
    async fn the_next_occurrence_keeps_reminding() {
        let mut s = mem_store(TZ).await;
        let id = s
            .add_task(NewTask {
                when: Some(day(5)),
                repeat: Some(daily(RepeatEnd::Never)),
                nag: Some(30),
                ..new("t")
            })
            .await
            .unwrap();
        let next = s.complete(id).await.unwrap().unwrap();
        assert_eq!(s.index().task(next).unwrap().nag, Some(30));
    }

    #[tokio::test]
    async fn priority_is_h_m_or_l_and_anothers_value_is_kept() {
        let mut s = mem_store(TZ).await;
        let set = |p: Option<&str>| TaskPatch {
            priority: Some(p.map(str::to_string)),
            ..TaskPatch::default()
        };
        let with = |p: &str| NewTask {
            priority: Some(p.into()),
            ..new("t")
        };
        assert!(invalid(s.add_task(with("urgent")).await));
        let id = s.add_task(with("H")).await.unwrap();
        assert_eq!(raw(&mut s, id, "priority").await.as_deref(), Some("H"));
        assert!(invalid(s.update_task(id, set(Some("h"))).await));
        s.update_task(id, set(Some("L"))).await.unwrap();
        assert_eq!(raw(&mut s, id, "priority").await.as_deref(), Some("L"));
        s.update_task(id, set(None)).await.unwrap();
        assert_eq!(raw(&mut s, id, "priority").await, None);

        // A value of the user's own, set in Taskwarrior.
        let mut ops = s.begin();
        let mut d = s.load_data(id.0).await.unwrap().unwrap();
        d.update("priority", Some("now".into()), &mut ops);
        s.commit(ops).await.unwrap();
        let title = TaskPatch {
            title: Some("other".into()),
            ..TaskPatch::default()
        };
        s.update_task(id, title).await.unwrap();
        assert_eq!(raw(&mut s, id, "priority").await.as_deref(), Some("now"));
        let (today, now) = (crate::test_support::today(), crate::test_support::now());
        let item = views::task(s.index(), id, today, now).unwrap();
        assert_eq!(item.priority.as_deref(), Some("now"));
        assert!(item.created.is_some());
    }

    fn tags(add: &[&str], remove: &[&str]) -> TaskPatch {
        TaskPatch {
            add_tags: add.iter().map(|t| t.to_string()).collect(),
            remove_tags: remove.iter().map(|t| t.to_string()).collect(),
            ..TaskPatch::default()
        }
    }

    /// The task's tags, as the apps get them.
    fn tags_of(s: &Store<InMemoryStorage>, id: TaskId) -> Vec<String> {
        let (today, now) = (crate::test_support::today(), crate::test_support::now());
        views::task(s.index(), id, today, now).unwrap().tags
    }

    #[tokio::test]
    async fn tags_are_added_and_removed_by_name() {
        let mut s = mem_store(TZ).await;
        let id = s
            .add_task(NewTask {
                starred: true,
                tags: vec!["phone".into(), "#Errand".into(), "phone".into()],
                ..new("t")
            })
            .await
            .unwrap();
        // The star is no tag.
        assert_eq!(tags_of(&s, id), ["Errand", "phone"]);
        assert_eq!(raw(&mut s, id, "tag_phone").await.as_deref(), Some(""));
        assert_eq!(raw(&mut s, id, "tags").await, None);

        s.update_task(id, tags(&["garden"], &["phone"]))
            .await
            .unwrap();
        assert_eq!(tags_of(&s, id), ["Errand", "garden"]);
        assert_eq!(raw(&mut s, id, "tag_phone").await, None);
        assert!(s.index().task(id).unwrap().starred_at.is_some());
        assert!(s.undo().await.unwrap());
        assert_eq!(tags_of(&s, id), ["Errand", "phone"]);

        for bad in ["starred", "two words", "a,b", "OVERDUE", ""] {
            let task = NewTask {
                tags: vec![bad.into()],
                ..new("t")
            };
            assert!(invalid(s.add_task(task).await), "{bad:?}");
            assert!(
                invalid(s.update_task(id, tags(&[bad], &[])).await),
                "{bad:?}"
            );
        }
        // Nor can the star be removed as one.
        s.update_task(id, tags(&[], &["starred"])).await.unwrap();
        assert!(s.index().task(id).unwrap().starred_at.is_some());
    }

    #[tokio::test]
    async fn only_changed_tags_are_written() {
        let mut s = mem_store(TZ).await;
        let id = s.add_task(new("t")).await.unwrap();
        // As Taskwarrior writes them, one with a name Velvet doesn't give.
        let mut ops = s.begin();
        let mut d = s.load_data(id.0).await.unwrap().unwrap();
        for (k, v) in [("tag_a", "x"), ("tag_B,c", "x"), ("tags", "a,B,c")] {
            d.update(k, Some(v.into()), &mut ops);
        }
        s.commit(ops).await.unwrap();
        assert_eq!(tags_of(&s, id), ["a", "B,c"]);

        // Tags that are there, or not there to remove, change nothing.
        let before = s.unsynced_operations().await.unwrap().len();
        s.update_task(id, tags(&["a", "B,c"], &["gone"]))
            .await
            .unwrap();
        assert_eq!(s.unsynced_operations().await.unwrap().len(), before);

        s.update_task(id, tags(&["d"], &["B,c"])).await.unwrap();
        let written: Vec<(String, Option<String>)> = s.unsynced_operations().await.unwrap()
            [before..]
            .iter()
            .filter_map(|o| match o {
                taskchampion::Operation::Update {
                    property, value, ..
                } if property != "modified" => Some((property.clone(), value.clone())),
                _ => None,
            })
            .collect();
        assert_eq!(
            written,
            [
                ("tag_B,c".to_string(), None),
                ("tag_d".to_string(), Some(String::new()))
            ]
        );
        assert_eq!(raw(&mut s, id, "tag_a").await.as_deref(), Some("x"));
        assert_eq!(raw(&mut s, id, "tags").await.as_deref(), Some("a,B,c"));
        assert_eq!(tags_of(&s, id), ["a", "d"]);
    }

    #[tokio::test]
    async fn the_next_occurrence_keeps_tags_and_priority() {
        let mut s = mem_store(TZ).await;
        let id = s
            .add_task(NewTask {
                when: Some(day(5)),
                repeat: Some(daily(RepeatEnd::Never)),
                priority: Some("H".into()),
                tags: vec!["phone".into(), "errand".into()],
                ..new("t")
            })
            .await
            .unwrap();
        let next = s.complete(id).await.unwrap().unwrap();
        for id in [id, next] {
            assert_eq!(tags_of(&s, id), ["errand", "phone"]);
            assert_eq!(s.index().task(id).unwrap().priority.as_deref(), Some("H"));
        }
    }

    fn sub(parent: TaskId, title: &str) -> NewTask {
        NewTask {
            parent: Some(parent),
            ..new(title)
        }
    }

    fn day(d: u32) -> When {
        When::AllDay(NaiveDate::from_ymd_opt(2026, 1, d).unwrap())
    }

    fn daily(end: RepeatEnd) -> RepeatRule {
        RepeatRule {
            freq: Freq::Daily,
            interval: 1,
            weekdays: vec![],
            monthly: None,
            end,
        }
    }

    fn move_to(list: ListKey, parent: Option<TaskId>, after: Option<TaskId>) -> MoveTo {
        MoveTo {
            list,
            parent,
            after,
        }
    }

    fn open_titles(s: &Store<InMemoryStorage>, list: &ListKey) -> Vec<String> {
        views::list_view(
            s.index(),
            list,
            crate::test_support::today(),
            crate::test_support::now(),
        )
        .unwrap()
        .open
        .into_iter()
        .map(|n| n.task.title)
        .collect()
    }

    fn sub_titles(s: &Store<InMemoryStorage>, list: &ListKey) -> Vec<Vec<String>> {
        views::list_view(
            s.index(),
            list,
            crate::test_support::today(),
            crate::test_support::now(),
        )
        .unwrap()
        .open
        .into_iter()
        .map(|n| n.subtasks.into_iter().map(|t| t.title).collect())
        .collect()
    }

    fn status(s: &Store<InMemoryStorage>, id: TaskId) -> TaskStatus {
        s.index().task(id).unwrap().status
    }

    #[tokio::test]
    async fn add_goes_first_subtask_goes_last() {
        let mut s = mem_store(TZ).await;
        let a = s.add_task(new("a")).await.unwrap();
        s.add_task(new("b")).await.unwrap();
        s.add_task(new("c")).await.unwrap();
        assert_eq!(open_titles(&s, &ListKey::MyTasks), ["c", "b", "a"]);

        s.add_task(sub(a, "a1")).await.unwrap();
        s.add_task(sub(a, "a2")).await.unwrap();
        s.add_task(sub(a, "a3")).await.unwrap();
        assert_eq!(
            sub_titles(&s, &ListKey::MyTasks),
            [vec![], vec![], vec!["a1", "a2", "a3"]]
        );
        let t = s.index().task(a).unwrap();
        assert_eq!(t.status, TaskStatus::Open);
        assert!(t.entry.is_some());
    }

    #[tokio::test]
    async fn add_to_named_list_uses_canonical_name() {
        let mut s = mem_store(TZ).await;
        s.create_list("Work").await.unwrap();
        let id = s
            .add_task(NewTask {
                list: ListKey::Named("wORK".into()),
                ..new("x")
            })
            .await
            .unwrap();
        assert_eq!(
            s.index().task(id).unwrap().list,
            ListKey::Named("Work".into())
        );
        let r = s
            .add_task(NewTask {
                list: ListKey::Named("Nope".into()),
                ..new("y")
            })
            .await;
        assert!(matches!(r, Err(VelvetError::NotFound(_))));
    }

    #[tokio::test]
    async fn add_validation() {
        let mut s = mem_store(TZ).await;
        assert!(matches!(
            s.add_task(new("   ")).await,
            Err(VelvetError::InvalidInput(_))
        ));
        let p = s.add_task(new("p")).await.unwrap();
        let c = s.add_task(sub(p, "c")).await.unwrap();
        assert!(matches!(
            s.add_task(sub(c, "gc")).await,
            Err(VelvetError::InvalidInput(_))
        ));
        assert!(matches!(
            s.add_task(sub(TaskId(Uuid::new_v4()), "x")).await,
            Err(VelvetError::NotFound(_))
        ));
    }

    #[tokio::test]
    async fn add_validation_repeat() {
        let mut s = mem_store(TZ).await;
        let r = s
            .add_task(NewTask {
                repeat: Some(daily(RepeatEnd::Never)),
                ..new("r")
            })
            .await;
        assert!(matches!(r, Err(VelvetError::InvalidInput(_))));
        let bad = RepeatRule {
            interval: 0,
            ..daily(RepeatEnd::Never)
        };
        let r = s
            .add_task(NewTask {
                repeat: Some(bad),
                when: Some(day(1)),
                ..new("r")
            })
            .await;
        assert!(matches!(r, Err(VelvetError::InvalidInput(_))));

        let rep = s
            .add_task(NewTask {
                repeat: Some(daily(RepeatEnd::Never)),
                when: Some(day(1)),
                ..new("rep")
            })
            .await
            .unwrap();
        assert_eq!(s.index().task(rep).unwrap().iter_count, 1);
        assert!(matches!(
            s.add_task(sub(rep, "x")).await,
            Err(VelvetError::InvalidInput(_))
        ));
    }

    #[tokio::test]
    async fn complete_cascades_and_uncomplete_restores_exactly() {
        let mut s = mem_store(TZ).await;
        let p = s.add_task(new("p")).await.unwrap();
        let a = s.add_task(sub(p, "a")).await.unwrap();
        let b = s.add_task(sub(p, "b")).await.unwrap();
        let c = s.add_task(sub(p, "c")).await.unwrap();
        assert_eq!(s.complete(c).await.unwrap(), None);

        assert_eq!(s.complete(p).await.unwrap(), None);
        for id in [p, a, b, c] {
            assert_eq!(status(&s, id), TaskStatus::Completed);
            assert!(s.index().task(id).unwrap().completed_at.is_some());
        }
        assert_eq!(s.index().task(a).unwrap().completed_with, Some(p));
        assert_eq!(s.index().task(c).unwrap().completed_with, None);

        s.uncomplete(p).await.unwrap();
        for id in [p, a, b] {
            let t = s.index().task(id).unwrap();
            assert_eq!(t.status, TaskStatus::Open);
            assert_eq!(t.completed_at, None);
            assert_eq!(t.completed_with, None);
        }
        assert_eq!(status(&s, c), TaskStatus::Completed);
    }

    #[tokio::test]
    async fn move_between_lists_carries_subtasks() {
        let mut s = mem_store(TZ).await;
        let work = s.create_list("Work").await.unwrap();
        let p = s.add_task(new("p")).await.unwrap();
        let a = s.add_task(sub(p, "a")).await.unwrap();
        let b = s.add_task(sub(p, "b")).await.unwrap();
        s.complete(b).await.unwrap();
        let order_a = s.index().task(a).unwrap().order.clone();

        s.move_task(p, move_to(ListKey::Named("work".into()), None, None))
            .await
            .unwrap();
        for id in [p, a, b] {
            assert_eq!(s.index().task(id).unwrap().list, work);
        }
        assert_eq!(s.index().task(a).unwrap().order, order_a);
        assert_eq!(open_titles(&s, &ListKey::MyTasks), Vec::<String>::new());
        assert_eq!(sub_titles(&s, &work), [vec!["a"]]);
        assert!(matches!(
            s.move_task(p, move_to(ListKey::Named("Nope".into()), None, None))
                .await,
            Err(VelvetError::NotFound(_))
        ));
    }

    #[tokio::test]
    async fn move_orders_after_sibling() {
        let mut s = mem_store(TZ).await;
        let a = s.add_task(new("a")).await.unwrap();
        let b = s.add_task(new("b")).await.unwrap();
        let c = s.add_task(new("c")).await.unwrap();
        assert_eq!(open_titles(&s, &ListKey::MyTasks), ["c", "b", "a"]);
        s.move_task(c, move_to(ListKey::MyTasks, None, Some(a)))
            .await
            .unwrap();
        assert_eq!(open_titles(&s, &ListKey::MyTasks), ["b", "a", "c"]);
        s.move_task(c, move_to(ListKey::MyTasks, None, Some(b)))
            .await
            .unwrap();
        assert_eq!(open_titles(&s, &ListKey::MyTasks), ["b", "c", "a"]);
        s.move_task(a, move_to(ListKey::MyTasks, None, None))
            .await
            .unwrap();
        assert_eq!(open_titles(&s, &ListKey::MyTasks), ["a", "b", "c"]);
        // `after` must be a sibling in the target.
        let w = s.create_list("W").await.unwrap();
        assert!(matches!(
            s.move_task(a, move_to(w, None, Some(b))).await,
            Err(VelvetError::InvalidInput(_))
        ));
        assert!(matches!(
            s.move_task(a, move_to(ListKey::MyTasks, None, Some(a)))
                .await,
            Err(VelvetError::InvalidInput(_))
        ));
    }

    #[tokio::test]
    async fn indent_and_outdent() {
        let mut s = mem_store(TZ).await;
        let a = s.add_task(new("a")).await.unwrap();
        let b = s.add_task(new("b")).await.unwrap();
        let c = s.add_task(new("c")).await.unwrap();
        // list is c, b, a. Indent b under a.
        s.move_task(b, move_to(ListKey::MyTasks, Some(a), None))
            .await
            .unwrap();
        assert_eq!(sub_titles(&s, &ListKey::MyTasks), [vec![], vec!["b"]]);
        s.move_task(c, move_to(ListKey::MyTasks, Some(a), Some(b)))
            .await
            .unwrap();
        assert_eq!(sub_titles(&s, &ListKey::MyTasks), [vec!["b", "c"]]);
        // A parent with subtasks can't be indented; no nesting of subtasks.
        let d = s.add_task(new("d")).await.unwrap();
        assert!(matches!(
            s.move_task(a, move_to(ListKey::MyTasks, Some(d), None))
                .await,
            Err(VelvetError::InvalidInput(_))
        ));
        assert!(matches!(
            s.move_task(d, move_to(ListKey::MyTasks, Some(b), None))
                .await,
            Err(VelvetError::InvalidInput(_))
        ));
        assert!(matches!(
            s.move_task(d, move_to(ListKey::MyTasks, Some(d), None))
                .await,
            Err(VelvetError::InvalidInput(_))
        ));
        // Outdent b to right after a.
        s.move_task(b, move_to(ListKey::MyTasks, None, Some(a)))
            .await
            .unwrap();
        assert_eq!(open_titles(&s, &ListKey::MyTasks), ["d", "a", "b"]);
        assert_eq!(s.index().task(b).unwrap().parent, None);
        assert_eq!(sub_titles(&s, &ListKey::MyTasks)[1], ["c"]);
    }

    #[tokio::test]
    async fn star_toggle() {
        let mut s = mem_store(TZ).await;
        let a = s.add_task(new("a")).await.unwrap();
        assert!(s.index().task(a).unwrap().starred_at.is_none());
        let patch = |v| TaskPatch {
            starred: Some(v),
            ..Default::default()
        };
        s.update_task(a, patch(true)).await.unwrap();
        assert!(s.index().task(a).unwrap().starred_at.is_some());
        let d = s.load_data(a.0).await.unwrap().unwrap();
        assert!(d.has("tag_starred"));
        assert_eq!(
            views::starred_view(
                s.index(),
                crate::test_support::today(),
                crate::test_support::now()
            )
            .len(),
            1
        );
        s.update_task(a, patch(false)).await.unwrap();
        assert!(s.index().task(a).unwrap().starred_at.is_none());
        let d = s.load_data(a.0).await.unwrap().unwrap();
        assert!(!d.has("tag_starred"));
    }

    #[tokio::test]
    async fn taskwarrior_unstar_and_star_again() {
        let mut s = mem_store(TZ).await;
        let a = s.add_task(new("a")).await.unwrap();
        let entry = s.index().task(a).unwrap().entry;
        // Starred in Velvet a day later, so the star's time isn't `entry`.
        s.set_clock_offset(chrono::Duration::days(1));
        let star = TaskPatch {
            starred: Some(true),
            ..Default::default()
        };
        s.update_task(a, star).await.unwrap();
        // `task <id> modify -starred` removes the tag and leaves the time.
        set_raw(&mut s, a, "tag_starred", None).await;
        assert!(
            s.load_data(a.0)
                .await
                .unwrap()
                .unwrap()
                .has("velvet_starred_at")
        );
        assert!(s.index().task(a).unwrap().starred_at.is_none());
        let in_starred = |s: &Store<InMemoryStorage>| {
            views::starred_view(
                s.index(),
                crate::test_support::today(),
                crate::test_support::now(),
            )
            .len()
        };
        assert_eq!(in_starred(&s), 0);
        // A later edit in Velvet keeps it unstarred.
        let rename = TaskPatch {
            title: Some("b".into()),
            ..Default::default()
        };
        s.update_task(a, rename).await.unwrap();
        assert!(s.index().task(a).unwrap().starred_at.is_none());
        assert!(!s.load_data(a.0).await.unwrap().unwrap().has("tag_starred"));
        // `task <id> modify +starred`: starred at its creation, not at the
        // star Taskwarrior removed.
        set_raw(&mut s, a, "tag_starred", Some("x")).await;
        assert_eq!(s.index().task(a).unwrap().starred_at, entry);
        assert_eq!(in_starred(&s), 1);
    }

    #[tokio::test]
    async fn update_patches_and_rules() {
        let mut s = mem_store(TZ).await;
        let a = s.add_task(new("a")).await.unwrap();
        s.update_task(
            a,
            TaskPatch {
                title: Some("  new ".into()),
                details: Some("det".into()),
                when: Some(Some(day(3))),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        let t = s.index().task(a).unwrap();
        assert_eq!((t.title.as_str(), t.details.as_str()), ("new", "det"));
        assert_eq!(t.when, Some(day(3)));
        assert!(matches!(
            s.update_task(
                a,
                TaskPatch {
                    title: Some(" ".into()),
                    ..Default::default()
                }
            )
            .await,
            Err(VelvetError::InvalidInput(_))
        ));

        s.update_task(
            a,
            TaskPatch {
                when: Some(None),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        assert_eq!(s.index().task(a).unwrap().when, None);
    }

    #[tokio::test]
    async fn update_repeat_rules() {
        let mut s = mem_store(TZ).await;
        let a = s
            .add_task(NewTask {
                when: Some(day(3)),
                ..new("a")
            })
            .await
            .unwrap();
        // Repeat on, then clearing the date is rejected; clearing repeat is fine.
        let rep = |r| TaskPatch {
            repeat: Some(r),
            ..Default::default()
        };
        s.update_task(a, rep(Some(daily(RepeatEnd::Never))))
            .await
            .unwrap();
        assert!(matches!(
            s.update_task(
                a,
                TaskPatch {
                    when: Some(None),
                    ..Default::default()
                }
            )
            .await,
            Err(VelvetError::InvalidInput(_))
        ));
        s.update_task(a, rep(None)).await.unwrap();
        s.update_task(
            a,
            TaskPatch {
                when: Some(None),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        // Repeat needs a date.
        assert!(matches!(
            s.update_task(a, rep(Some(daily(RepeatEnd::Never)))).await,
            Err(VelvetError::InvalidInput(_))
        ));
        // A task with subtasks can't repeat.
        s.add_task(sub(a, "x")).await.unwrap();
        s.update_task(
            a,
            TaskPatch {
                when: Some(Some(day(1))),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        assert!(matches!(
            s.update_task(a, rep(Some(daily(RepeatEnd::Never)))).await,
            Err(VelvetError::InvalidInput(_))
        ));
    }

    #[tokio::test]
    async fn delete_parent_deletes_subtasks() {
        let mut s = mem_store(TZ).await;
        let p = s.add_task(new("p")).await.unwrap();
        let a = s.add_task(sub(p, "a")).await.unwrap();
        let other = s.add_task(new("o")).await.unwrap();
        s.delete_task(p).await.unwrap();
        assert_eq!(status(&s, p), TaskStatus::Deleted);
        assert_eq!(status(&s, a), TaskStatus::Deleted);
        assert_eq!(status(&s, other), TaskStatus::Open);
        assert!(
            views::task(
                s.index(),
                a,
                crate::test_support::today(),
                crate::test_support::now()
            )
            .is_none()
        );
        assert!(matches!(
            s.delete_task(p).await,
            Err(VelvetError::NotFound(_))
        ));
    }

    #[tokio::test]
    async fn delete_completed_counts() {
        let mut s = mem_store(TZ).await;
        let a = s.add_task(new("a")).await.unwrap();
        let b = s.add_task(new("b")).await.unwrap();
        s.add_task(new("c")).await.unwrap();
        s.complete(a).await.unwrap();
        s.complete(b).await.unwrap();
        assert_eq!(s.delete_completed(&ListKey::MyTasks).await.unwrap(), 2);
        assert_eq!(status(&s, a), TaskStatus::Deleted);
        assert_eq!(s.delete_completed(&ListKey::MyTasks).await.unwrap(), 0);
        assert_eq!(open_titles(&s, &ListKey::MyTasks), ["c"]);
    }

    #[tokio::test]
    async fn undo_reverts_move_and_its_order_backfill() {
        let mut s = mem_store(TZ).await;
        let a = s.add_task(new("a")).await.unwrap();
        let b = s.add_task(new("b")).await.unwrap();
        let c = s.add_task(new("c")).await.unwrap();
        // Make the siblings unordered, as imported or synced data can be.
        for id in [a, b] {
            let prev = s.live_task(id).unwrap();
            let mut rec = prev.clone();
            rec.order = None;
            let mut ops = s.begin();
            s.put(&mut ops, &prev, &rec).await.unwrap();
            s.commit(ops).await.unwrap();
        }
        let before = s.index().clone();
        let w = s.create_list("W").await.unwrap();
        let after_list = s.index().clone();
        s.move_task(a, move_to(w.clone(), None, None))
            .await
            .unwrap();
        assert_eq!(open_titles(&s, &w), ["a"]);
        assert!(s.undo().await.unwrap());
        assert_eq!(*s.index(), after_list);
        assert_eq!(s.index().task(a).unwrap().list, ListKey::MyTasks);
        // Moving within the list backfills the unordered sibling `b`; undo
        // takes the backfill back too.
        s.move_task(c, move_to(ListKey::MyTasks, None, Some(a)))
            .await
            .unwrap();
        assert!(s.index().task(b).unwrap().order.is_some());
        assert!(s.undo().await.unwrap());
        assert_eq!(s.index().task(b).unwrap().order, None);
        assert_eq!(
            s.index().task(c).unwrap().order,
            before.task(c).unwrap().order
        );
    }

    #[tokio::test]
    async fn adding_to_a_list_with_a_long_key_changes_no_other_task() {
        let mut s = mem_store(TZ).await;
        let old = s.add_task(new("old")).await.unwrap();
        // What earlier versions gave the 1,000th task added at the top.
        let long = format!("{}1", "0".repeat(200));
        let prev = s.live_task(old).unwrap();
        let mut rec = prev.clone();
        rec.order = Some(long.clone());
        let mut ops = s.begin();
        s.put(&mut ops, &prev, &rec).await.unwrap();
        s.commit(ops).await.unwrap();
        let before = s.index().task(old).unwrap().clone();
        let mut newest = old;
        for n in 0..50 {
            newest = s.add_task(new(&format!("t{n}"))).await.unwrap();
        }
        assert_eq!(*s.index().task(old).unwrap(), before);
        let titles = open_titles(&s, &ListKey::MyTasks);
        assert_eq!((titles[0].as_str(), titles[50].as_str()), ("t49", "old"));
        let key = s.index().task(newest).unwrap().order.clone().unwrap();
        assert!(key.len() <= long.len() + 3, "{key}");
    }

    #[tokio::test]
    async fn move_backfills_orders_of_unordered_siblings() {
        let mut s = mem_store(TZ).await;
        let a = s.add_task(new("a")).await.unwrap();
        let b = s.add_task(new("b")).await.unwrap();
        let c = s.add_task(new("c")).await.unwrap();
        let d = s.add_task(new("d")).await.unwrap();
        for id in [a, b, c] {
            let prev = s.live_task(id).unwrap();
            let mut rec = prev.clone();
            rec.order = None;
            let mut ops = s.begin();
            s.put(&mut ops, &prev, &rec).await.unwrap();
            s.commit(ops).await.unwrap();
        }
        // The ordered task sorts first; unordered ones follow in a stable order.
        let before = open_titles(&s, &ListKey::MyTasks);
        assert_eq!(before[0], "d");
        let by_title = |t: &str| [a, b, c][["a", "b", "c"].iter().position(|x| *x == t).unwrap()];
        let second = by_title(&before[2]);
        s.move_task(d, move_to(ListKey::MyTasks, None, Some(second)))
            .await
            .unwrap();
        for id in [a, b, c, d] {
            assert!(s.index().task(id).unwrap().order.is_some(), "{id:?}");
        }
        // Unordered siblings keep their display order around the moved task.
        assert_eq!(
            open_titles(&s, &ListKey::MyTasks),
            [&before[1], &before[2], "d", &before[3]]
        );
        let orders: Vec<_> = [&before[1], &before[2], "d", &before[3]]
            .iter()
            .map(|t| {
                let id = if **t == *"d" { d } else { by_title(t) };
                s.index().task(id).unwrap().order.clone().unwrap()
            })
            .collect();
        assert!(orders.windows(2).all(|w| w[0] < w[1]), "{orders:?}");
    }

    #[tokio::test]
    async fn undo_reverts_delete_with_subtasks() {
        let mut s = mem_store(TZ).await;
        let p = s.add_task(new("p")).await.unwrap();
        s.add_task(sub(p, "c1")).await.unwrap();
        s.add_task(sub(p, "c2")).await.unwrap();
        let before = s.index().clone();
        s.delete_task(p).await.unwrap();
        assert!(open_titles(&s, &ListKey::MyTasks).is_empty());
        assert!(s.undo().await.unwrap());
        assert_eq!(*s.index(), before);
        assert_eq!(sub_titles(&s, &ListKey::MyTasks), [["c1", "c2"]]);
    }

    #[tokio::test]
    async fn undo_reverts_cascaded_completion() {
        let mut s = mem_store(TZ).await;
        let p = s.add_task(new("p")).await.unwrap();
        let a = s.add_task(sub(p, "a")).await.unwrap();
        let b = s.add_task(sub(p, "b")).await.unwrap();
        s.complete(b).await.unwrap();
        let before = s.index().clone();
        s.complete(p).await.unwrap();
        assert_eq!(status(&s, a), TaskStatus::Completed);
        assert!(s.undo().await.unwrap());
        assert_eq!(*s.index(), before);
        for id in [p, a] {
            let t = s.index().task(id).unwrap();
            assert_eq!(t.status, TaskStatus::Open);
            assert_eq!((t.completed_at, t.completed_with), (None, None));
        }
        // The subtask completed earlier stays completed by itself.
        assert_eq!(status(&s, b), TaskStatus::Completed);
        assert_eq!(s.index().task(b).unwrap().completed_with, None);
    }

    #[tokio::test]
    async fn rejected_update_leaves_state_and_undo_unchanged() {
        let mut s = mem_store(TZ).await;
        let id = s.add_task(new("t")).await.unwrap();
        s.add_task(new("u")).await.unwrap();
        let before = s.index().clone();
        let ops_before = s.num_local_operations().await.unwrap();
        let bad = [
            TaskPatch {
                title: Some("  ".into()),
                ..Default::default()
            },
            TaskPatch {
                title: Some("renamed".into()),
                repeat: Some(Some(daily(RepeatEnd::Never))),
                ..Default::default()
            },
        ];
        for patch in bad {
            assert!(matches!(
                s.update_task(id, patch).await,
                Err(VelvetError::InvalidInput(_))
            ));
            assert_eq!(*s.index(), before);
            assert_eq!(s.num_local_operations().await.unwrap(), ops_before);
        }
        // Undo still reverts the last good command, not a phantom one.
        assert!(s.undo().await.unwrap());
        assert_eq!(s.index().tasks.len(), 1);
    }

    #[tokio::test]
    async fn update_ignores_stored_state_it_does_not_patch() {
        let mut s = mem_store(TZ).await;
        let id = s
            .add_task(NewTask {
                when: Some(day(5)),
                repeat: Some(daily(RepeatEnd::Never)),
                ..new("r")
            })
            .await
            .unwrap();
        // Simulate a synced edit that removed the date.
        let prev = s.live_task(id).unwrap();
        let mut rec = prev.clone();
        rec.when = None;
        let mut ops = s.begin();
        s.put(&mut ops, &prev, &rec).await.unwrap();
        s.commit(ops).await.unwrap();
        s.update_task(
            id,
            TaskPatch {
                title: Some("renamed".into()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        assert_eq!(s.index().task(id).unwrap().title, "renamed");
        // Patching the date or repeat is still validated.
        let e = s
            .update_task(
                id,
                TaskPatch {
                    repeat: Some(Some(daily(RepeatEnd::Never))),
                    ..Default::default()
                },
            )
            .await;
        assert!(e.is_err());
    }

    #[tokio::test]
    async fn clearing_the_date_leaves_the_deadline_alone() {
        let mut s = mem_store(TZ).await;
        let dl = NaiveDate::from_ymd_opt(2026, 1, 20).unwrap();
        let a = s
            .add_task(NewTask {
                when: Some(day(3)),
                deadline: Some(dl),
                ..new("a")
            })
            .await
            .unwrap();
        s.update_task(
            a,
            TaskPatch {
                when: Some(None),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        let t = s.index().task(a).unwrap();
        assert_eq!((t.when.clone(), t.deadline), (None, Some(dl)));
        let data = s.load_data(a.0).await.unwrap().unwrap();
        assert_eq!(data.get("velvet_deadline"), Some("2026-01-20"));
        // And setting a date again leaves it alone too.
        s.update_task(
            a,
            TaskPatch {
                when: Some(Some(day(4))),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        assert_eq!(s.index().task(a).unwrap().deadline, Some(dl));
    }

    #[tokio::test]
    async fn deadline_rules() {
        let mut s = mem_store(TZ).await;
        let dl = NaiveDate::from_ymd_opt(2026, 1, 20).unwrap();
        let a = s.add_task(new("a")).await.unwrap();
        let set = |d| TaskPatch {
            deadline: Some(d),
            ..Default::default()
        };
        s.update_task(a, set(Some(dl))).await.unwrap();
        assert_eq!(s.index().task(a).unwrap().deadline, Some(dl));
        let data = s.load_data(a.0).await.unwrap().unwrap();
        assert_eq!(data.get("velvet_deadline"), Some("2026-01-20"));
        assert!(data.get("due").is_some());
        s.update_task(a, set(None)).await.unwrap();
        assert_eq!(s.index().task(a).unwrap().deadline, None);
        let data = s.load_data(a.0).await.unwrap().unwrap();
        assert!(data.get("velvet_deadline").is_none() && data.get("due").is_none());
    }

    #[tokio::test]
    async fn deadline_repeat_rules() {
        let mut s = mem_store(TZ).await;
        let dl = NaiveDate::from_ymd_opt(2026, 1, 20).unwrap();
        let a = s.add_task(new("a")).await.unwrap();
        let set = |d| TaskPatch {
            deadline: Some(d),
            ..Default::default()
        };
        // Deadline then repeat, and repeat then deadline, are both rejected.
        s.update_task(a, set(Some(dl))).await.unwrap();
        let rep = TaskPatch {
            when: Some(Some(day(1))),
            repeat: Some(Some(daily(RepeatEnd::Never))),
            ..Default::default()
        };
        assert!(matches!(
            s.update_task(a, rep).await,
            Err(VelvetError::InvalidInput(_))
        ));
        let b = s
            .add_task(NewTask {
                when: Some(day(1)),
                repeat: Some(daily(RepeatEnd::Never)),
                ..new("b")
            })
            .await
            .unwrap();
        assert!(matches!(
            s.update_task(b, set(Some(dl))).await,
            Err(VelvetError::InvalidInput(_))
        ));
        assert!(matches!(
            s.add_task(NewTask {
                when: Some(day(1)),
                repeat: Some(daily(RepeatEnd::Never)),
                deadline: Some(dl),
                ..new("c")
            })
            .await,
            Err(VelvetError::InvalidInput(_))
        ));
        // Clearing the deadline while setting a repeat is fine.
        s.update_task(
            a,
            TaskPatch {
                when: Some(Some(day(1))),
                repeat: Some(Some(daily(RepeatEnd::Never))),
                deadline: Some(None),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    }

    fn open_instances(s: &Store<InMemoryStorage>) -> Vec<TaskId> {
        let mut v: Vec<TaskId> = s
            .index()
            .tasks
            .values()
            .filter(|t| t.status == TaskStatus::Open)
            .map(|t| t.id)
            .collect();
        v.sort_by_key(|t| t.0);
        v
    }

    /// A date far enough ahead that a successor is the next day whatever the clock says.
    fn fut(d: u32) -> When {
        When::AllDay(NaiveDate::from_ymd_opt(2099, 1, d).unwrap())
    }

    fn repeating(title: &str) -> NewTask {
        NewTask {
            when: Some(fut(5)),
            repeat: Some(daily(RepeatEnd::Never)),
            ..new(title)
        }
    }

    #[tokio::test]
    async fn uncomplete_subtask_under_completed_parent_promotes() {
        let mut s = mem_store(TZ).await;
        let p = s.add_task(new("p")).await.unwrap();
        s.add_task(new("other")).await.unwrap();
        let c = s.add_task(sub(p, "c")).await.unwrap();
        s.complete(p).await.unwrap();
        assert_eq!(status(&s, c), TaskStatus::Completed);
        s.uncomplete(c).await.unwrap();
        let t = s.index().task(c).unwrap();
        assert_eq!(t.status, TaskStatus::Open);
        assert_eq!(t.parent, None);
        assert_eq!(t.completed_with, None);
        assert_eq!(open_titles(&s, &ListKey::MyTasks), ["c", "other"]);
        // Uncompleting the parent leaves it top-level.
        s.uncomplete(p).await.unwrap();
        assert_eq!(s.index().task(c).unwrap().parent, None);
        assert_eq!(open_titles(&s, &ListKey::MyTasks), ["c", "other", "p"]);
    }

    #[tokio::test]
    async fn subtasks_cannot_repeat() {
        let mut s = mem_store(TZ).await;
        let p = s.add_task(new("p")).await.unwrap();
        // add_task
        let err = s
            .add_task(NewTask {
                when: Some(day(5)),
                repeat: Some(daily(RepeatEnd::Never)),
                ..sub(p, "c")
            })
            .await
            .unwrap_err();
        assert!(matches!(err, VelvetError::InvalidInput(_)), "{err:?}");
        // update_task
        let c = s
            .add_task(NewTask {
                when: Some(day(5)),
                ..sub(p, "c")
            })
            .await
            .unwrap();
        let err = s
            .update_task(
                c,
                TaskPatch {
                    repeat: Some(Some(daily(RepeatEnd::Never))),
                    ..Default::default()
                },
            )
            .await
            .unwrap_err();
        assert!(matches!(err, VelvetError::InvalidInput(_)), "{err:?}");
        // move_task
        let r = s.add_task(repeating("r")).await.unwrap();
        let err = s
            .move_task(r, move_to(ListKey::MyTasks, Some(p), None))
            .await
            .unwrap_err();
        assert!(matches!(err, VelvetError::InvalidInput(_)), "{err:?}");
        assert_eq!(s.index().task(r).unwrap().parent, None);
    }

    #[tokio::test]
    async fn legacy_repeating_subtask_gets_no_successor_on_cascade() {
        let mut s = mem_store(TZ).await;
        let p = s.add_task(new("p")).await.unwrap();
        let c = s
            .add_task(NewTask {
                when: Some(day(5)),
                ..sub(p, "c")
            })
            .await
            .unwrap();
        // Older synced data may hold a repeating subtask; write one directly.
        let prev = s.index().task(c).unwrap().clone();
        let mut rec = prev.clone();
        rec.iter = Some("FREQ=DAILY;INTERVAL=1".into());
        rec.iter_type = Some("fixed+".into());
        let mut ops = s.begin();
        s.put(&mut ops, &prev, &rec).await.unwrap();
        s.commit(ops).await.unwrap();

        s.complete(p).await.unwrap();
        assert_eq!(status(&s, c), TaskStatus::Completed);
        assert!(s.index().task(TaskId(successor_id(c.0))).is_none());
        s.uncomplete(p).await.unwrap();
        assert_eq!(open_instances(&s), {
            let mut v = vec![p, c];
            v.sort_by_key(|t| t.0);
            v
        });
    }

    /// Back-dates `id`'s `modified` past TaskChampion's 180 days and runs the
    /// expiry Taskwarrior runs, so a deleted record is removed.
    async fn expire(s: &mut Store<InMemoryStorage>, id: TaskId) {
        let mut ops = taskchampion::Operations::new();
        let mut data = s.load_data(id.0).await.unwrap().unwrap();
        let old = chrono::Utc::now() - chrono::Duration::days(181);
        data.update(
            crate::keys::MODIFIED,
            Some(crate::keys::encode_ts(old)),
            &mut ops,
        );
        s.replica.commit_operations(ops).await.unwrap();
        s.replica.expire_tasks().await.unwrap();
        s.refresh().await.unwrap();
        assert!(s.load_data(id.0).await.unwrap().is_none(), "expired");
    }

    // ---- repeats are TaskChampion iterative tasks ----

    fn sid(id: TaskId) -> TaskId {
        TaskId(successor_id(id.0))
    }

    async fn map_of(s: &mut Store<InMemoryStorage>, id: TaskId) -> HashMap<String, String> {
        s.load_data(id.0)
            .await
            .unwrap()
            .unwrap()
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect()
    }

    /// A task as another Taskwarrior client wrote it: exactly these keys.
    async fn put_raw(s: &mut Store<InMemoryStorage>, pairs: &[(&str, &str)]) -> TaskId {
        let id = Uuid::new_v4();
        let mut ops = taskchampion::Operations::new();
        let mut d = TaskData::create(id, &mut ops);
        for (k, v) in pairs {
            d.update(*k, Some(v.to_string()), &mut ops);
        }
        s.replica.commit_operations(ops).await.unwrap();
        s.refresh().await.unwrap();
        TaskId(id)
    }

    fn secs(y: i32, m: u32, d: u32, h: u32) -> String {
        chrono::Utc
            .with_ymd_and_hms(y, m, d, h, 0, 0)
            .unwrap()
            .timestamp()
            .to_string()
    }

    fn weekly() -> RepeatRule {
        RepeatRule {
            freq: Freq::Weekly,
            ..daily(RepeatEnd::Never)
        }
    }

    #[tokio::test]
    async fn add_repeating_writes_iterative() {
        let mut s = mem_store(TZ).await;
        let id = s.add_task(repeating("r")).await.unwrap();
        let m = map_of(&mut s, id).await;
        assert_eq!(m["status"], "iterative");
        assert_eq!(m["iter"], "FREQ=DAILY;INTERVAL=1");
        assert_eq!(m["iter_type"], "fixed+");
        assert_eq!(m["iter_count"], "1");
        assert!(m.keys().all(|k| !k.contains("repeat")), "{m:?}");
        let t = s.index().task(id).unwrap();
        assert_eq!(t.status, TaskStatus::Open);
        assert_eq!(t.repeat, Some(daily(RepeatEnd::Never)));
        let item = views::task(
            s.index(),
            id,
            crate::test_support::today(),
            crate::test_support::now(),
        )
        .unwrap();
        assert_eq!((item.repeat, item.repeat_text), (t.repeat.clone(), None));
    }

    #[tokio::test]
    async fn complete_repeating_creates_one_successor() {
        let mut s = mem_store(TZ).await;
        s.create_list("Work").await.unwrap();
        let id = s
            .add_task(NewTask {
                list: ListKey::Named("Work".into()),
                details: "d".into(),
                starred: true,
                ..repeating("water")
            })
            .await
            .unwrap();
        let succ = s.complete(id).await.unwrap().unwrap();
        assert_eq!(succ, sid(id));
        let t = s.index().task(succ).unwrap().clone();
        assert_eq!(t.status, TaskStatus::Open);
        assert_eq!(t.when, Some(fut(6)));
        assert_eq!(t.iter_count, 2);
        assert_eq!(t.iter_type.as_deref(), Some("fixed+"));
        assert_eq!(t.iter.as_deref(), Some("FREQ=DAILY;INTERVAL=1"));
        assert_eq!(t.title, "water");
        assert_eq!(t.details, "d");
        assert_eq!(t.list, ListKey::Named("Work".into()));
        assert!(t.starred_at.is_some());
        assert_eq!(t.order, s.index().task(id).unwrap().order);
        assert_eq!(t.parent, None);
        let done = map_of(&mut s, id).await;
        assert_eq!(done["status"], "completed");
        assert!(done.contains_key("end"));
        assert!(!done.contains_key("iter") && !done.contains_key("iter_type"));
        assert_eq!(status(&s, id), TaskStatus::Completed);
        assert_eq!(s.index().tasks.len(), 2, "one successor");
        let view = views::list_view(
            s.index(),
            &ListKey::Named("Work".into()),
            chrono::NaiveDate::from_ymd_opt(2099, 1, 5).unwrap(),
            crate::test_support::now(),
        )
        .unwrap();
        assert!(view.open.iter().any(|n| n.task.id == succ));
        assert_eq!(view.completed[0].next, Some(fut(6)));
    }

    #[tokio::test]
    async fn the_31st_is_the_last_day_of_a_shorter_month() {
        let mut s = mem_store(TZ).await;
        let monthly = RepeatRule {
            freq: Freq::Monthly,
            monthly: Some(crate::model::MonthlyBy::DayOfMonth(31)),
            ..daily(RepeatEnd::Never)
        };
        let mut id = s
            .add_task(NewTask {
                when: Some(fut(31)),
                repeat: Some(monthly),
                ..repeating("rent")
            })
            .await
            .unwrap();
        for (month, day) in [(2, 28), (3, 31), (4, 30), (5, 31)] {
            id = s.complete(id).await.unwrap().unwrap();
            let want = chrono::NaiveDate::from_ymd_opt(2099, month, day).unwrap();
            assert_eq!(s.index().task(id).unwrap().when, Some(When::AllDay(want)));
        }
    }

    #[tokio::test]
    async fn an_old_rule_for_the_31st_changes_when_completed() {
        let old = "FREQ=MONTHLY;INTERVAL=1;BYMONTHDAY=31";
        for (iter, day, next_iter) in [
            (
                old,
                (2, 28),
                "FREQ=MONTHLY;INTERVAL=1;BYMONTHDAY=28,29,30,31;BYSETPOS=-1",
            ),
            // Not as Velvet wrote it: it stays.
            (
                "FREQ=MONTHLY;BYMONTHDAY=31",
                (3, 31),
                "FREQ=MONTHLY;BYMONTHDAY=31",
            ),
        ] {
            let mut s = mem_store(TZ).await;
            let id = put_raw(
                &mut s,
                &[
                    ("status", "iterative"),
                    ("description", "rent"),
                    ("iter", iter),
                    ("iter_type", "fixed+"),
                    ("scheduled", &secs(2099, 1, 31, 12)),
                ],
            )
            .await;
            // Any other edit leaves the rule alone.
            let title = TaskPatch {
                title: Some("the rent".into()),
                ..Default::default()
            };
            s.update_task(id, title).await.unwrap();
            assert_eq!(map_of(&mut s, id).await["iter"], iter);

            let next = s.complete(id).await.unwrap().unwrap();
            let map = map_of(&mut s, next).await;
            let (month, day) = day;
            let at = DateTime::from_timestamp(map["scheduled"].parse().unwrap(), 0).unwrap();
            let want = chrono::NaiveDate::from_ymd_opt(2099, month, day).unwrap();
            assert_eq!(at.with_timezone(&TZ).date_naive(), want, "{iter}");
            assert_eq!(map["iter"], next_iter);
        }
    }

    async fn yearly_from(s: &mut Store<InMemoryStorage>, day: &str) -> TaskId {
        let rule = RepeatRule {
            freq: Freq::Yearly,
            weekdays: vec![],
            ..weekly()
        };
        let t = NewTask {
            when: Some(When::AllDay(day.parse().unwrap())),
            repeat: Some(rule),
            ..new("born")
        };
        s.add_task(t).await.unwrap()
    }

    fn to_day(day: &str) -> TaskPatch {
        TaskPatch {
            when: Some(Some(When::AllDay(day.parse().unwrap()))),
            ..Default::default()
        }
    }

    /// Completes the task `days.len()` times; each next one is on its day.
    async fn goes_on(s: &mut Store<InMemoryStorage>, mut id: TaskId, days: &[&str]) {
        for day in days {
            id = s.complete(id).await.unwrap().unwrap();
            let want = When::AllDay(day.parse().unwrap());
            assert_eq!(stored_when(s, id), Some(want));
        }
    }

    const LEAP: &str = "FREQ=YEARLY;INTERVAL=1;BYMONTH=2;BYMONTHDAY=28,29;BYSETPOS=-1";
    const YEARLY: &str = "FREQ=YEARLY;INTERVAL=1";

    #[tokio::test]
    async fn a_yearly_29_february_is_on_the_28th_in_other_years() {
        let mut s = mem_store(TZ).await;
        let id = yearly_from(&mut s, "2096-02-29").await;
        assert_eq!(map_of(&mut s, id).await["iter"], LEAP);
        // 2100 is no leap year.
        let days = [
            "2097-02-28",
            "2098-02-28",
            "2099-02-28",
            "2100-02-28",
            "2101-02-28",
            "2102-02-28",
            "2103-02-28",
            "2104-02-29",
            "2105-02-28",
        ];
        goes_on(&mut s, id, &days).await;

        // One from the 28th stays on it.
        let id = yearly_from(&mut s, "2095-02-28").await;
        assert_eq!(map_of(&mut s, id).await["iter"], YEARLY);
        goes_on(&mut s, id, &["2096-02-28", "2097-02-28"]).await;
    }

    #[tokio::test]
    async fn an_old_yearly_rule_changes_when_completed() {
        for (kind, want) in [("fixed+", LEAP), ("chained", YEARLY)] {
            let mut s = mem_store(TZ).await;
            let pairs = [
                ("status", "iterative"),
                ("description", "born"),
                ("iter", YEARLY),
                ("iter_type", kind),
                ("scheduled", &secs(2096, 2, 29, 20)),
            ];
            let id = put_raw(&mut s, &pairs).await;
            let next = s.complete(id).await.unwrap().unwrap();
            assert_eq!(map_of(&mut s, next).await["iter"], want);
            s.uncomplete(id).await.unwrap();
            assert_eq!(map_of(&mut s, id).await["iter"], want);
        }
    }

    #[tokio::test]
    async fn a_yearly_29_february_can_be_missed() {
        let noon = |y, m, d| chrono::Utc.with_ymd_and_hms(y, m, d, 20, 0, 0).unwrap();
        let mut s = store_at(noon(2030, 3, 5)).await;
        let id = yearly_from(&mut s, "2028-02-29").await;
        let shown = |s: &Store<InMemoryStorage>, id| {
            let item = views::task(s.index(), id, s.today(), s.now()).unwrap();
            item.when
        };
        let on = |day: &str| Some(When::AllDay(day.parse().unwrap()));
        assert_eq!(shown(&s, id), on("2030-02-28"));
        goes_on(&mut s, id, &["2031-02-28", "2032-02-29"]).await;
    }

    #[tokio::test]
    async fn uncomplete_fits_the_rule_to_its_own_day() {
        let mut s = mem_store(TZ).await;
        let id = yearly_from(&mut s, "2095-06-05").await;
        let next = s.complete(id).await.unwrap().unwrap();
        s.update_task(next, to_day("2096-02-29")).await.unwrap();
        assert_eq!(map_of(&mut s, next).await["iter"], LEAP);
        s.uncomplete(id).await.unwrap();
        assert_eq!(map_of(&mut s, id).await["iter"], YEARLY);
    }

    #[tokio::test]
    async fn a_yearly_29_february_follows_its_edits() {
        let mut s = mem_store(TZ).await;
        let first = yearly_from(&mut s, "2096-02-29").await;
        let id = s.complete(first).await.unwrap().unwrap();
        // On 28 February, another interval keeps the 29th.
        let mut rule = s.index.tasks[&id].repeat.clone().unwrap();
        rule.interval = 7;
        let patch = TaskPatch {
            repeat: Some(Some(rule)),
            ..Default::default()
        };
        s.update_task(id, patch).await.unwrap();
        let every_7 = LEAP.replace("=1;", "=7;");
        assert_eq!(map_of(&mut s, id).await["iter"], every_7);
        // Another date has its own day, and 29 February has the rule again.
        s.update_task(id, to_day("2097-06-05")).await.unwrap();
        assert_eq!(map_of(&mut s, id).await["iter"], "FREQ=YEARLY;INTERVAL=7");
        s.update_task(id, to_day("2104-02-29")).await.unwrap();
        assert_eq!(map_of(&mut s, id).await["iter"], every_7);
        goes_on(&mut s, id, &["2111-02-28"]).await;
    }

    #[tokio::test]
    async fn a_weekday_stays_the_same_when_completed_in_another_zone() {
        // Midnight on Monday 2099-01-05 in Tokyo is still Sunday in Los Angeles.
        let mut s = mem_store(chrono_tz::Asia::Tokyo).await;
        let mondays = RepeatRule {
            freq: Freq::Weekly,
            weekdays: vec![chrono::Weekday::Mon],
            ..daily(RepeatEnd::Never)
        };
        let id = s
            .add_task(NewTask {
                repeat: Some(mondays),
                ..repeating("r")
            })
            .await
            .unwrap();
        s.set_tz(chrono_tz::America::Los_Angeles).await.unwrap();
        let next = s.complete(id).await.unwrap().unwrap();
        assert_eq!(s.index().task(next).unwrap().when, Some(fut(12)));
    }

    /// `2026-12-<day> <hour>:<minute>` in UTC.
    fn dec(day: u32, hour: u32, minute: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, day, hour, minute, 0)
            .unwrap()
    }

    /// A store whose clock says `now`.
    async fn store_at(now: DateTime<Utc>) -> Store<InMemoryStorage> {
        let mut s = mem_store(TZ).await;
        s.set_clock_offset(now - Utc::now());
        s
    }

    fn stored_when(s: &Store<InMemoryStorage>, id: TaskId) -> Option<When> {
        s.index().task(id).unwrap().when.clone()
    }

    #[tokio::test]
    async fn completing_a_missed_repeat_completes_the_occurrence_shown() {
        // Daily at 23:14, missed for three days, done today at 21:14.
        let mut s = store_at(dec(19, 21, 14)).await;
        let id = s
            .add_task(NewTask {
                when: Some(When::At(dec(16, 23, 14))),
                ..repeating("r")
            })
            .await
            .unwrap();
        let next = s.complete(id).await.unwrap().unwrap();
        assert_eq!(stored_when(&s, next), Some(When::At(dec(20, 23, 14))));
        assert_eq!(stored_when(&s, id), Some(When::At(dec(16, 23, 14))));

        // One Undo takes back all of it.
        assert!(s.undo().await.unwrap());
        assert_eq!(stored_when(&s, id), Some(When::At(dec(16, 23, 14))));
        assert_eq!(status(&s, id), TaskStatus::Open);
        assert_eq!(s.index().tasks.len(), 1);

        // Un-completed, it shows the same day again.
        s.complete(id).await.unwrap();
        s.uncomplete(id).await.unwrap();
        let item = views::task(s.index(), id, s.today(), s.now()).unwrap();
        assert_eq!(item.when, Some(When::At(dec(19, 23, 14))));
        assert!(item.repeat.is_some());
    }

    #[tokio::test]
    async fn only_a_new_rule_saves_the_date_shown() {
        let mut s = store_at(dec(19, 12, 0)).await;
        let on = |d: u32| Some(When::AllDay(dec(d, 0, 0).date_naive()));
        let missed = || NewTask {
            when: on(16),
            ..repeating("r")
        };
        let id = s.add_task(missed()).await.unwrap();
        let other = TaskPatch {
            title: Some("renamed".into()),
            details: Some("d".into()),
            starred: Some(true),
            ..Default::default()
        };
        s.update_task(id, other).await.unwrap();
        assert_eq!(stored_when(&s, id), on(16));

        // Every other day, from today and not from the missed one.
        let rule = RepeatRule {
            interval: 2,
            ..daily(RepeatEnd::Never)
        };
        for repeat in [Some(rule), None] {
            let id = s.add_task(missed()).await.unwrap();
            let patch = TaskPatch {
                repeat: Some(repeat),
                ..Default::default()
            };
            s.update_task(id, patch).await.unwrap();
            assert_eq!(stored_when(&s, id), on(19));
            assert!(s.undo().await.unwrap());
            assert_eq!(stored_when(&s, id), on(16));
        }

        // A date picked along with the rule is the one that counts.
        let patch = TaskPatch {
            when: Some(on(25)),
            repeat: Some(Some(daily(RepeatEnd::Never))),
            ..Default::default()
        };
        s.update_task(id, patch).await.unwrap();
        assert_eq!(stored_when(&s, id), on(25));
    }

    #[tokio::test]
    async fn a_taskwarrior_repeat_keeps_its_due_time() {
        let mut s = store_at(dec(19, 12, 0)).await;
        let at = |t: DateTime<Utc>| t.timestamp().to_string();
        let id = put_raw(
            &mut s,
            &[
                ("status", "iterative"),
                ("description", "tw"),
                ("iter", "FREQ=DAILY"),
                ("iter_type", "fixed+"),
                ("due", &at(dec(16, 17, 0))),
                ("wait", &at(dec(16, 8, 0))),
            ],
        )
        .await;
        let next = s.complete(id).await.unwrap().unwrap();
        let (done, next) = (map_of(&mut s, id).await, map_of(&mut s, next).await);
        assert_eq!(done["due"], at(dec(16, 17, 0)));
        assert_eq!(next["due"], at(dec(20, 17, 0)));
        assert_eq!(next["wait"], at(dec(20, 8, 0)));
    }

    #[tokio::test]
    async fn complete_twice_returns_same_successor() {
        let mut s = mem_store(TZ).await;
        let id = s.add_task(repeating("r")).await.unwrap();
        let first = s.complete(id).await.unwrap().unwrap();
        assert_eq!(s.complete(id).await.unwrap(), Some(first));
        assert_eq!(s.index().tasks.len(), 2);
        let plain = s.add_task(new("plain")).await.unwrap();
        assert_eq!(s.complete(plain).await.unwrap(), None);
        assert_eq!(s.complete(plain).await.unwrap(), None);
    }

    #[tokio::test]
    async fn complete_twice_same_successor() {
        // Two devices start from the same operations and each complete the task.
        let mut a = mem_store(TZ).await;
        let id = a.add_task(repeating("r")).await.unwrap();
        let base = a.unsynced_operations().await.unwrap();
        let mut b = Store::open_bare(InMemoryStorage::new(), TZ).await.unwrap();
        b.replica.commit_operations(base.clone()).await.unwrap();
        b.refresh().await.unwrap();
        let sa = a.complete(id).await.unwrap().unwrap();
        let sb = b.complete(id).await.unwrap().unwrap();
        assert_eq!(sa, sb, "the successor id is the same on every device");
        let after_base = |all: Vec<taskchampion::Operation>| all[base.len()..].to_vec();
        let a_ops = after_base(a.unsynced_operations().await.unwrap());
        let b_ops = after_base(b.unsynced_operations().await.unwrap());

        // Merge both into one store, as a sync does: a second `Create` of the
        // same record is dropped, its updates apply over the first's.
        let mut c = Store::open_bare(InMemoryStorage::new(), TZ).await.unwrap();
        c.replica.commit_operations(base).await.unwrap();
        c.replica.commit_operations(a_ops.clone()).await.unwrap();
        let created: Vec<Uuid> = a_ops
            .iter()
            .filter_map(|o| match o {
                taskchampion::Operation::Create { uuid } => Some(*uuid),
                _ => None,
            })
            .collect();
        let rest = b_ops
            .into_iter()
            .filter(|o| !matches!(o, taskchampion::Operation::Create { uuid } if created.contains(uuid)))
            .collect();
        c.replica.commit_operations(rest).await.unwrap();
        c.refresh().await.unwrap();
        assert_eq!(open_instances(&c), [sa]);
        assert_eq!(status(&c, id), TaskStatus::Completed);
        assert_eq!(c.index().task(sa).unwrap().iter_count, 2);
    }

    #[tokio::test]
    async fn repeat_count_ends_series() {
        let mut s = mem_store(TZ).await;
        let id = s
            .add_task(NewTask {
                repeat: Some(daily(RepeatEnd::After(2))),
                ..repeating("r")
            })
            .await
            .unwrap();
        let second = s.complete(id).await.unwrap().unwrap();
        assert_eq!(s.complete(second).await.unwrap(), None);
        assert_eq!(s.index().tasks.len(), 2);
        assert_eq!(status(&s, second), TaskStatus::Completed);
    }

    #[tokio::test]
    async fn uncomplete_restores_rule_from_successor() {
        let mut s = mem_store(TZ).await;
        let id = s.add_task(repeating("r")).await.unwrap();
        let succ = s.complete(id).await.unwrap().unwrap();
        // The rule was changed on the next instance; the original gets that rule.
        s.update_task(
            succ,
            TaskPatch {
                repeat: Some(Some(weekly())),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        s.uncomplete(id).await.unwrap();
        let m = map_of(&mut s, id).await;
        assert_eq!(m["status"], "iterative");
        assert_eq!(m["iter"], "FREQ=WEEKLY;INTERVAL=1");
        assert_eq!(m["iter_type"], "fixed+");
        assert_eq!(m["iter_count"], "1");
        assert!(!m.contains_key("end"));
        let gone = map_of(&mut s, succ).await;
        assert_eq!(gone["status"], "deleted");
        assert!(gone.contains_key("end"));
        assert_eq!(open_instances(&s), [id]);
        assert_eq!(s.index().task(id).unwrap().repeat, Some(weekly()));
    }

    #[tokio::test]
    async fn uncomplete_then_complete_reopens_deleted_successor() {
        let mut s = mem_store(TZ).await;
        let id = s.add_task(repeating("r")).await.unwrap();
        let succ = s.complete(id).await.unwrap().unwrap();
        s.update_task(
            succ,
            TaskPatch {
                title: Some("edited".into()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        s.uncomplete(id).await.unwrap();
        assert_eq!(status(&s, succ), TaskStatus::Deleted);
        // The same successor comes back, as TaskChampion would have spawned it.
        assert_eq!(s.complete(id).await.unwrap(), Some(succ));
        let m = map_of(&mut s, succ).await;
        assert_eq!(m["status"], "iterative");
        assert_eq!(m["iter_count"], "2");
        assert_eq!(m["description"], "r");
        assert!(!m.contains_key("end"));
        assert_eq!(s.index().task(succ).unwrap().when, Some(fut(6)));
        assert_eq!(open_instances(&s), [succ]);
        assert_eq!(s.index().tasks.len(), 2);
    }

    #[tokio::test]
    async fn uncomplete_without_successor_is_one_off() {
        let mut s = mem_store(TZ).await;
        let id = s.add_task(repeating("r")).await.unwrap();
        let succ = s.complete(id).await.unwrap().unwrap();
        s.delete_task(succ).await.unwrap();
        expire(&mut s, succ).await;
        s.uncomplete(id).await.unwrap();
        let m = map_of(&mut s, id).await;
        assert_eq!(m["status"], "pending");
        assert!(!m.contains_key("iter") && !m.contains_key("iter_type"));
        assert_eq!(s.index().task(id).unwrap().repeat, None);
        assert_eq!(open_instances(&s), [id]);
    }

    #[tokio::test]
    async fn uncomplete_when_successor_completed_is_one_off() {
        let mut s = mem_store(TZ).await;
        let id = s.add_task(repeating("r")).await.unwrap();
        let succ = s.complete(id).await.unwrap().unwrap();
        let third = s.complete(succ).await.unwrap().unwrap();
        s.uncomplete(id).await.unwrap();
        // The series lives on in the later instances.
        let m = map_of(&mut s, id).await;
        assert_eq!(m["status"], "pending");
        assert!(!m.contains_key("iter"));
        assert_eq!(status(&s, succ), TaskStatus::Completed);
        assert_eq!(status(&s, third), TaskStatus::Open);
        assert_eq!(open_instances(&s).len(), 2);
    }

    /// It would be hidden behind the later instances.
    #[tokio::test]
    async fn an_old_instance_cannot_repeat_again() {
        let mut s = mem_store(TZ).await;
        let again = |repeat| TaskPatch {
            title: Some("renamed".into()),
            repeat: Some(repeat),
            ..Default::default()
        };
        let rule = Some(daily(RepeatEnd::Never));
        let id = s.add_task(repeating("r")).await.unwrap();
        let succ = s.complete(id).await.unwrap().unwrap();
        let third = s.complete(succ).await.unwrap().unwrap();
        s.uncomplete(id).await.unwrap();
        let before = map_of(&mut s, id).await;
        let refused = s.update_task(id, again(rule.clone())).await;
        assert_eq!(
            refused.unwrap_err().to_string(),
            "this repeat has moved on. Add a new task to repeat it"
        );
        assert_eq!(map_of(&mut s, id).await, before);
        let view = views::list_view(s.index(), &ListKey::MyTasks, s.today(), s.now()).unwrap();
        let shown: Vec<_> = view.open.iter().map(|n| n.task.id).collect();
        assert!(shown.contains(&id) && shown.contains(&third));
        s.update_task(id, again(None)).await.unwrap();

        // The last instance can: with no next one yet, or a deleted one.
        s.update_task(third, again(None)).await.unwrap();
        s.update_task(third, again(rule.clone())).await.unwrap();
        let next = s.complete(third).await.unwrap().unwrap();
        s.uncomplete(third).await.unwrap();
        s.update_task(third, again(None)).await.unwrap();
        s.update_task(third, again(rule)).await.unwrap();
        assert_eq!(s.complete(third).await.unwrap(), Some(next));
    }

    /// What merging one device's un-complete with another's complete can leave.
    #[tokio::test]
    async fn repeat_without_its_rule_or_type_can_be_completed() {
        let mut s = mem_store(TZ).await;
        let due = secs(2099, 1, 5, 12);
        let raw = [
            ("description", "r"),
            ("status", "iterative"),
            ("scheduled", due.as_str()),
        ];
        let no_rule = put_raw(&mut s, &raw).await;
        let item = views::task(
            s.index(),
            no_rule,
            crate::test_support::today(),
            crate::test_support::now(),
        )
        .unwrap();
        assert_eq!((item.repeat, item.repeat_text), (None, None));
        assert_eq!(s.complete(no_rule).await.unwrap(), None);
        assert_eq!(status(&s, no_rule), TaskStatus::Completed);

        let no_type = [&raw[..], &[("iter", "FREQ=DAILY;INTERVAL=1")]].concat();
        let no_type = put_raw(&mut s, &no_type).await;
        let next = s.complete(no_type).await.unwrap().unwrap();
        let m = map_of(&mut s, next).await;
        assert_eq!(m["iter_type"], "fixed+");
        assert_eq!(m["scheduled"], secs(2099, 1, 6, 12));
    }

    /// Taskwarrior can make one. A widget completes it for its deadline's day.
    #[tokio::test]
    async fn repeat_with_only_a_deadline_completes_for_its_day() {
        let mut s = mem_store(TZ).await;
        let due = secs(2099, 1, 5, 17);
        let raw = [
            ("description", "r"),
            ("status", "iterative"),
            ("iter", "FREQ=DAILY;INTERVAL=1"),
            ("iter_type", "fixed+"),
            ("due", due.as_str()),
        ];
        let id = put_raw(&mut s, &raw).await;
        let on = |d| chrono::Utc.with_ymd_and_hms(2099, 1, d, 17, 0, 0).unwrap();
        assert_eq!(s.complete_reminded(id, on(6)).await.unwrap(), None);
        assert_eq!(status(&s, id), TaskStatus::Open);
        assert!(s.complete_reminded(id, on(5)).await.unwrap().is_some());
        // A second tap.
        assert_eq!(s.complete_reminded(id, on(5)).await.unwrap(), None);
        assert_eq!(open_instances(&s).len(), 1);
    }

    #[tokio::test]
    async fn delete_repeating_ends_series() {
        let mut s = mem_store(TZ).await;
        let id = s.add_task(repeating("r")).await.unwrap();
        s.delete_task(id).await.unwrap();
        assert_eq!(status(&s, id), TaskStatus::Deleted);
        assert!(s.index().task(sid(id)).is_none());
        assert_eq!(s.index().tasks.len(), 1);
    }

    #[tokio::test]
    async fn taskwarrior_shorthand_shows_repeat_text() {
        let mut s = mem_store(TZ).await;
        let due = secs(2099, 1, 5, 12);
        let id = put_raw(
            &mut s,
            &[
                ("description", "weekly thing"),
                ("status", "iterative"),
                ("iter", "every monday"),
                ("iter_type", "fixed+"),
                ("due", &due),
                ("priority", "H"),
            ],
        )
        .await;
        let before = map_of(&mut s, id).await;
        let item = views::task(
            s.index(),
            id,
            crate::test_support::today(),
            crate::test_support::now(),
        )
        .unwrap();
        assert_eq!(item.repeat, None);
        assert_eq!(item.repeat_text.as_deref(), Some("every monday"));
        s.update_task(
            id,
            TaskPatch {
                title: Some("renamed".into()),
                starred: Some(true),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        let after = map_of(&mut s, id).await;
        for k in [
            "iter",
            "iter_type",
            "iter_count",
            "status",
            "due",
            "priority",
        ] {
            assert_eq!(after.get(k), before.get(k), "{k}");
        }
        assert_eq!(after["description"], "renamed");
        let item = views::task(
            s.index(),
            id,
            crate::test_support::today(),
            crate::test_support::now(),
        )
        .unwrap();
        assert_eq!(item.repeat_text.as_deref(), Some("every monday"));
    }

    /// In UTC+12 to +14, the next instance of a daily repeat shows the next
    /// day, both when Velvet spawned it and when Taskwarrior did (copying the
    /// day key unchanged).
    #[tokio::test]
    async fn daily_repeat_moves_a_day_in_auckland() {
        let tz = chrono_tz::Pacific::Auckland;
        let mut s = mem_store(tz).await;
        let id = s
            .add_task(NewTask {
                when: Some(fut(5)),
                ..repeating("r")
            })
            .await
            .unwrap();
        let succ = s.complete(id).await.unwrap().unwrap();
        assert_eq!(s.index().task(succ).unwrap().when, Some(fut(6)));
        assert_eq!(map_of(&mut s, succ).await["velvet_allday"], "2099-01-06");

        let midnight = |d| {
            tz.with_ymd_and_hms(2099, 1, d, 0, 0, 0)
                .unwrap()
                .timestamp()
                .to_string()
        };
        let by_taskwarrior = put_raw(
            &mut s,
            &[
                ("description", "spawned by Taskwarrior"),
                ("status", "iterative"),
                ("iter", "FREQ=DAILY;INTERVAL=1"),
                ("iter_type", "fixed+"),
                ("iter_count", "2"),
                ("scheduled", &midnight(6)),
                ("velvet_allday", "2099-01-05"),
            ],
        )
        .await;
        assert_eq!(s.index().task(by_taskwarrior).unwrap().when, Some(fut(6)));
    }

    #[tokio::test]
    async fn daily_repeat_moves_a_day_in_new_york() {
        let mut s = mem_store(chrono_tz::America::New_York).await;
        let id = s.add_task(repeating("r")).await.unwrap();
        let succ = s.complete(id).await.unwrap().unwrap();
        assert_eq!(s.index().task(succ).unwrap().when, Some(fut(6)));
        assert_eq!(map_of(&mut s, succ).await["velvet_allday"], "2099-01-06");
    }

    /// Days with no midnight, and two (Havana and the Azores, autumn).
    #[tokio::test]
    async fn no_day_is_left_out_when_the_clocks_change_at_midnight() {
        let date = |y, m, d| NaiveDate::from_ymd_opt(y, m, d).unwrap();
        for (tz, change) in [
            (chrono_tz::Africa::Cairo, date(2026, 4, 24)),
            (chrono_tz::Asia::Beirut, date(2026, 3, 29)),
            (chrono_tz::America::Santiago, date(2026, 9, 6)),
            (chrono_tz::America::Havana, date(2026, 3, 8)),
            (chrono_tz::America::Havana, date(2026, 11, 1)),
            (chrono_tz::Atlantic::Azores, date(2026, 3, 29)),
            (chrono_tz::Atlantic::Azores, date(2026, 10, 25)),
        ] {
            let on = |n: i64| change + chrono::Duration::days(n);
            let noon = |n: i64| {
                let noon = on(n).and_hms_opt(12, 0, 0).unwrap();
                tz.from_local_datetime(&noon).unwrap().to_utc()
            };
            let mut s = mem_store(tz).await;
            s.set_clock_offset(noon(-2) - Utc::now());
            let mut id = s
                .add_task(NewTask {
                    when: Some(When::AllDay(on(-2))),
                    ..repeating("daily")
                })
                .await
                .unwrap();
            for n in -2..3 {
                s.set_clock_offset(noon(n) - Utc::now());
                id = s.complete(id).await.unwrap().unwrap();
                let next = Some(When::AllDay(on(n + 1)));
                assert_eq!(stored_when(&s, id), next, "{tz} {change}");
            }

            s.set_clock_offset(noon(-7) - Utc::now());
            let id = s
                .add_task(NewTask {
                    when: Some(When::AllDay(on(-7))),
                    repeat: Some(RepeatRule {
                        freq: Freq::Weekly,
                        ..daily(RepeatEnd::Never)
                    }),
                    ..new("weekly")
                })
                .await
                .unwrap();
            let next = s.complete(id).await.unwrap().unwrap();
            assert_eq!(stored_when(&s, next), Some(When::AllDay(change)), "{tz}");
        }
    }

    /// Velvet's "no deadline on a repeat" rule is for its own edits: a
    /// Taskwarrior repeat anchored on `due` takes date, rule and title edits.
    #[tokio::test]
    async fn taskwarrior_repeat_with_due_is_editable() {
        let mut s = mem_store(TZ).await;
        let due = secs(2099, 1, 5, 12);
        let id = put_raw(
            &mut s,
            &[
                ("description", "rent"),
                ("status", "iterative"),
                ("iter", "FREQ=DAILY;INTERVAL=1"),
                ("iter_type", "fixed+"),
                ("due", &due),
            ],
        )
        .await;
        assert!(s.index().task(id).unwrap().deadline.is_some());
        let edit = |p: TaskPatch| p;
        for (what, patch) in [
            (
                "title",
                edit(TaskPatch {
                    title: Some("pay rent".into()),
                    ..Default::default()
                }),
            ),
            (
                "rule",
                edit(TaskPatch {
                    repeat: Some(Some(weekly())),
                    ..Default::default()
                }),
            ),
            (
                "date",
                edit(TaskPatch {
                    when: Some(Some(fut(7))),
                    ..Default::default()
                }),
            ),
            (
                "date cleared, due still anchors",
                edit(TaskPatch {
                    when: Some(None),
                    ..Default::default()
                }),
            ),
        ] {
            s.update_task(id, patch)
                .await
                .unwrap_or_else(|e| panic!("{what}: {e:?}"));
        }
        let m = map_of(&mut s, id).await;
        assert_eq!(m["due"], due);
        assert_eq!(m["status"], "iterative");
        assert_eq!(m["description"], "pay rent");
        // Clearing the only anchor still needs a date.
        let err = s
            .update_task(
                id,
                TaskPatch {
                    deadline: Some(None),
                    ..Default::default()
                },
            )
            .await
            .unwrap_err();
        assert!(
            matches!(&err, VelvetError::InvalidInput(m) if m.contains("needs a date")),
            "{err:?}"
        );
        // Setting a deadline on a repeat is still refused, here too.
        let err = s
            .update_task(
                id,
                TaskPatch {
                    deadline: Some(Some(NaiveDate::from_ymd_opt(2099, 2, 1).unwrap())),
                    ..Default::default()
                },
            )
            .await
            .unwrap_err();
        assert!(
            matches!(&err, VelvetError::InvalidInput(m) if m.contains("deadline")),
            "{err:?}"
        );
        assert_eq!(map_of(&mut s, id).await["due"], due);
    }

    #[tokio::test]
    async fn velvet_repeat_still_cant_get_a_deadline() {
        let mut s = mem_store(TZ).await;
        let id = s.add_task(repeating("r")).await.unwrap();
        let deadline = Some(Some(NaiveDate::from_ymd_opt(2099, 2, 1).unwrap()));
        let err = s
            .update_task(
                id,
                TaskPatch {
                    deadline,
                    ..Default::default()
                },
            )
            .await
            .unwrap_err();
        assert!(
            matches!(&err, VelvetError::InvalidInput(m) if m.contains("deadline")),
            "{err:?}"
        );
        // Nor can a task with a deadline start repeating.
        let one_off = s
            .add_task(NewTask {
                when: Some(fut(5)),
                deadline: Some(NaiveDate::from_ymd_opt(2099, 2, 1).unwrap()),
                ..new("one-off")
            })
            .await
            .unwrap();
        let err = s
            .update_task(
                one_off,
                TaskPatch {
                    repeat: Some(Some(daily(RepeatEnd::Never))),
                    ..Default::default()
                },
            )
            .await
            .unwrap_err();
        assert!(
            matches!(&err, VelvetError::InvalidInput(m) if m.contains("deadline")),
            "{err:?}"
        );
    }

    #[tokio::test]
    async fn repeating_with_due_anchors_on_due() {
        let mut s = mem_store(TZ).await;
        let (due, scheduled) = (secs(2099, 1, 10, 12), secs(2099, 1, 8, 12));
        let id = put_raw(
            &mut s,
            &[
                ("description", "both"),
                ("status", "iterative"),
                ("iter", "FREQ=DAILY;INTERVAL=1"),
                ("iter_type", "fixed+"),
                ("due", &due),
                ("scheduled", &scheduled),
            ],
        )
        .await;
        let succ = s.complete(id).await.unwrap().unwrap();
        let m = map_of(&mut s, succ).await;
        assert_eq!(m["due"], secs(2099, 1, 11, 12));
        assert_eq!(m["scheduled"], secs(2099, 1, 9, 12));
        assert_eq!(m["iter_count"], "2");
    }

    #[tokio::test]
    async fn other_keys_survive_complete_uncomplete_and_edits() {
        let mut s = mem_store(TZ).await;
        let due = secs(2099, 1, 5, 12);
        let extras = [
            ("priority", "H"),
            ("tag_work", ""),
            ("annotation_1700000000", "a note"),
            ("depends", "6ab813ab-3ff5-56f4-820e-31ada24844af"),
            ("dep_6ab813ab-3ff5-56f4-820e-31ada24844af", "x"),
            ("myuda", "v"),
        ];
        let mut pairs = vec![
            ("description", "t"),
            ("status", "iterative"),
            ("iter", "FREQ=DAILY;INTERVAL=1"),
            ("iter_type", "fixed+"),
            ("due", due.as_str()),
        ];
        pairs.extend(extras);
        let id = put_raw(&mut s, &pairs).await;
        let check = |m: &HashMap<String, String>| {
            for (k, v) in extras {
                assert_eq!(m.get(k).map(String::as_str), Some(v), "{k}");
            }
        };
        s.update_task(
            id,
            TaskPatch {
                details: Some("d".into()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        check(&map_of(&mut s, id).await);
        let succ = s.complete(id).await.unwrap().unwrap();
        check(&map_of(&mut s, id).await);
        // TaskChampion's successor keeps the rest but not annotations or dep_ keys.
        let m = map_of(&mut s, succ).await;
        for (k, v) in extras {
            let dropped = k.starts_with("annotation_") || k.starts_with("dep_");
            assert_eq!(m.get(k).map(String::as_str), (!dropped).then_some(v), "{k}");
        }
        s.uncomplete(id).await.unwrap();
        check(&map_of(&mut s, id).await);
        s.complete(id).await.unwrap();
        s.uncomplete(id).await.unwrap();
        check(&map_of(&mut s, id).await);
    }

    #[tokio::test]
    async fn complete_repeating_without_a_date_errors_and_changes_nothing() {
        let mut s = mem_store(TZ).await;
        let id = put_raw(
            &mut s,
            &[
                ("description", "t"),
                ("status", "iterative"),
                ("iter", "FREQ=DAILY;INTERVAL=1"),
                ("iter_type", "fixed+"),
            ],
        )
        .await;
        let before = s.index().clone();
        assert!(matches!(
            s.complete(id).await,
            Err(VelvetError::InvalidInput(_))
        ));
        assert_eq!(*s.index(), before);
        assert_eq!(status(&s, id), TaskStatus::Open);
    }

    #[tokio::test]
    async fn editing_the_rule_keeps_iter_type_and_count() {
        let mut s = mem_store(TZ).await;
        let id = s.add_task(repeating("r")).await.unwrap();
        let succ = s.complete(id).await.unwrap().unwrap();
        s.update_task(
            succ,
            TaskPatch {
                repeat: Some(Some(RepeatRule {
                    interval: 2,
                    ..daily(RepeatEnd::Never)
                })),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        let m = map_of(&mut s, succ).await;
        assert_eq!(m["iter"], "FREQ=DAILY;INTERVAL=2");
        assert_eq!(m["iter_type"], "fixed+");
        assert_eq!(m["iter_count"], "2");
        assert_eq!(m["status"], "iterative");
        // Clearing the repeat makes it a plain pending task.
        s.update_task(
            succ,
            TaskPatch {
                repeat: Some(None),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        let m = map_of(&mut s, succ).await;
        assert_eq!(m["status"], "pending");
        assert!(!m.contains_key("iter") && !m.contains_key("iter_type"));
    }

    #[tokio::test]
    async fn undo_reverts_complete_including_successor() {
        let mut s = mem_store(TZ).await;
        let id = s.add_task(repeating("r")).await.unwrap();
        let succ = s.complete(id).await.unwrap().unwrap();
        assert!(s.undo().await.unwrap());
        assert_eq!(status(&s, id), TaskStatus::Open);
        assert!(
            views::task(
                s.index(),
                succ,
                crate::test_support::today(),
                crate::test_support::now()
            )
            .is_none()
        );
        assert_eq!(s.index().tasks.len(), 1);
        assert_eq!(map_of(&mut s, id).await["status"], "iterative");
    }

    #[tokio::test]
    async fn undo_reverts_uncomplete_including_the_removed_successor() {
        let mut s = mem_store(TZ).await;
        let id = s.add_task(repeating("r")).await.unwrap();
        let succ = s.complete(id).await.unwrap().unwrap();
        let completed = s.index().clone();
        s.uncomplete(id).await.unwrap();
        assert_eq!(status(&s, succ), TaskStatus::Deleted);
        assert!(s.undo().await.unwrap());
        assert_eq!(*s.index(), completed);
        assert_eq!(status(&s, id), TaskStatus::Completed);
        assert_eq!(status(&s, succ), TaskStatus::Open);
        // A later uncomplete and complete still behave.
        s.uncomplete(id).await.unwrap();
        assert_eq!(s.complete(id).await.unwrap(), Some(succ));
    }

    #[tokio::test]
    async fn deleted_successor_is_not_recreated_by_another_complete_or_undo() {
        let mut s = mem_store(TZ).await;
        let id = s.add_task(repeating("r")).await.unwrap();
        let succ = s.complete(id).await.unwrap().unwrap();
        s.delete_task(succ).await.unwrap();
        let n = s.index().tasks.len();
        // Completing the already completed task finds no live successor and makes none.
        assert_eq!(s.complete(id).await.unwrap(), None);
        assert_eq!(s.index().tasks.len(), n);
        assert_eq!(status(&s, succ), TaskStatus::Deleted);
        // That did nothing, and neither does its undo.
        assert!(!s.undo().await.unwrap());
        assert_eq!(status(&s, succ), TaskStatus::Deleted);
        // Undoing the delete brings back that same successor, not a copy.
        assert!(s.undo().await.unwrap());
        assert_eq!(s.index().tasks.len(), n);
        assert_eq!(status(&s, succ), TaskStatus::Open);
    }

    #[tokio::test]
    async fn expired_successor_is_created_again() {
        let mut s = mem_store(TZ).await;
        let id = s.add_task(repeating("r")).await.unwrap();
        let first = s.complete(id).await.unwrap().unwrap();
        s.uncomplete(id).await.unwrap();
        assert_eq!(status(&s, first), TaskStatus::Deleted);
        expire(&mut s, first).await;
        assert_eq!(s.complete(id).await.unwrap(), Some(first));
        assert_eq!(status(&s, first), TaskStatus::Open);
        assert_eq!(open_instances(&s), vec![first]);
    }

    // ---- subtask mirror and Taskwarrior end/start ----

    fn dep(c: TaskId) -> String {
        format!("dep_{}", c.0)
    }

    /// Writes (or removes, with `None`) one raw key, as another client would.
    async fn set_raw(s: &mut Store<InMemoryStorage>, id: TaskId, k: &str, v: Option<&str>) {
        let mut ops = taskchampion::Operations::new();
        let mut d = s.load_data(id.0).await.unwrap().unwrap();
        d.update(k, v.map(str::to_string), &mut ops);
        s.replica.commit_operations(ops).await.unwrap();
        s.refresh().await.unwrap();
    }

    #[tokio::test]
    async fn an_add_with_an_id_can_be_repeated() {
        let mut s = mem_store(TZ).await;
        let id = TaskId(Uuid::new_v4());
        assert_eq!(s.add_task_as(id, new("a")).await, Ok(id));
        assert_eq!(s.add_task_as(id, new("a")).await, Ok(id));
        assert_eq!(s.index().tasks.len(), 1);
        // Deleted meanwhile: it stays deleted.
        s.delete_task(id).await.unwrap();
        assert_eq!(s.add_task_as(id, new("a")).await, Ok(id));
        assert_eq!(s.index().task(id).unwrap().status, TaskStatus::Deleted);
    }

    #[tokio::test]
    async fn add_subtask_mirrors_dependency() {
        let mut s = mem_store(TZ).await;
        let p = s.add_task(new("p")).await.unwrap();
        let c = s.add_task(sub(p, "c")).await.unwrap();
        let m = map_of(&mut s, p).await;
        assert_eq!(m.get(&dep(c)).map(String::as_str), Some("x"));
        assert_eq!(m["depends"], c.0.to_string());
        let c2 = s.add_task(sub(p, "c2")).await.unwrap();
        let m = map_of(&mut s, p).await;
        assert_eq!(m["depends"], format!("{},{}", c.0, c2.0));
        assert!(m.contains_key(&dep(c2)));
    }

    #[tokio::test]
    async fn outdent_and_delete_remove_mirror() {
        let mut s = mem_store(TZ).await;
        let p = s.add_task(new("p")).await.unwrap();
        let c = s.add_task(sub(p, "c")).await.unwrap();
        s.move_task(c, move_to(ListKey::MyTasks, None, None))
            .await
            .unwrap();
        let m = map_of(&mut s, p).await;
        assert!(!m.contains_key(&dep(c)) && !m.contains_key("depends"));
        s.move_task(c, move_to(ListKey::MyTasks, Some(p), None))
            .await
            .unwrap();
        assert!(map_of(&mut s, p).await.contains_key(&dep(c)));
        s.delete_task(c).await.unwrap();
        let m = map_of(&mut s, p).await;
        assert!(!m.contains_key(&dep(c)) && !m.contains_key("depends"));
    }

    #[tokio::test]
    async fn outdent_keeps_other_dependencies() {
        let mut s = mem_store(TZ).await;
        let p = s.add_task(new("p")).await.unwrap();
        let c = s.add_task(sub(p, "c")).await.unwrap();
        set_raw(&mut s, p, "dep_other", Some("x")).await;
        set_raw(&mut s, p, "depends", Some(&format!("other,{}", c.0))).await;
        s.move_task(c, move_to(ListKey::MyTasks, None, None))
            .await
            .unwrap();
        let m = map_of(&mut s, p).await;
        assert_eq!(m["depends"], "other");
        assert!(m.contains_key("dep_other"));
    }

    #[tokio::test]
    async fn user_removed_mirror_not_readded() {
        let mut s = mem_store(TZ).await;
        let p = s.add_task(new("p")).await.unwrap();
        let c = s.add_task(sub(p, "c")).await.unwrap();
        set_raw(&mut s, p, &dep(c), None).await;
        set_raw(&mut s, p, "depends", None).await;
        s.update_task(
            p,
            TaskPatch {
                title: Some("renamed".into()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        let m = map_of(&mut s, p).await;
        assert!(!m.contains_key(&dep(c)) && !m.contains_key("depends"));
    }

    #[tokio::test]
    async fn plain_dependency_is_not_a_subtask() {
        let mut s = mem_store(TZ).await;
        let b = put_raw(&mut s, &[("description", "b"), ("status", "pending")]).await;
        let dkey = dep(b);
        let b_str = b.0.to_string();
        put_raw(
            &mut s,
            &[
                ("description", "a"),
                ("status", "pending"),
                (dkey.as_str(), "x"),
                ("depends", b_str.as_str()),
            ],
        )
        .await;
        let mut titles = open_titles(&s, &ListKey::MyTasks);
        titles.sort();
        assert_eq!(titles, ["a", "b"]);
        assert_eq!(
            sub_titles(&s, &ListKey::MyTasks),
            vec![Vec::<String>::new(); 2]
        );
    }

    #[tokio::test]
    async fn complete_sets_end_and_clears_start() {
        let mut s = mem_store(TZ).await;
        let id = put_raw(
            &mut s,
            &[
                ("description", "t"),
                ("status", "pending"),
                ("start", "1700000000"),
            ],
        )
        .await;
        s.complete(id).await.unwrap();
        let m = map_of(&mut s, id).await;
        assert!(m.contains_key("end") && !m.contains_key("start"));
    }

    #[tokio::test]
    async fn complete_repeating_clears_start() {
        let mut s = mem_store(TZ).await;
        let due = secs(2099, 1, 5, 12);
        let id = put_raw(
            &mut s,
            &[
                ("description", "r"),
                ("status", "iterative"),
                ("iter", "FREQ=DAILY;INTERVAL=1"),
                ("iter_type", "fixed+"),
                ("due", &due),
                ("start", "1700000000"),
            ],
        )
        .await;
        s.complete(id).await.unwrap();
        let m = map_of(&mut s, id).await;
        assert!(m.contains_key("end") && !m.contains_key("start"));
    }

    #[tokio::test]
    async fn delete_sets_end_only_when_missing() {
        let mut s = mem_store(TZ).await;
        let id = s.add_task(new("t")).await.unwrap();
        s.delete_task(id).await.unwrap();
        let m = map_of(&mut s, id).await;
        assert_eq!(m["status"], "deleted");
        assert!(m.contains_key("end"));
        let done = put_raw(
            &mut s,
            &[
                ("description", "d"),
                ("status", "completed"),
                ("end", "1700000000"),
            ],
        )
        .await;
        s.delete_task(done).await.unwrap();
        assert_eq!(map_of(&mut s, done).await["end"], "1700000000");
    }

    #[tokio::test]
    async fn move_carries_mirror() {
        let mut s = mem_store(TZ).await;
        let l = s.create_list("Work").await.unwrap();
        let p = s.add_task(new("p")).await.unwrap();
        let c = s.add_task(sub(p, "c")).await.unwrap();
        s.move_task(p, move_to(l, None, None)).await.unwrap();
        let m = map_of(&mut s, p).await;
        assert_eq!(m.get(&dep(c)).map(String::as_str), Some("x"));
        assert_eq!(m["depends"], c.0.to_string());
    }

    #[tokio::test]
    async fn delete_completed_removes_mirror() {
        let mut s = mem_store(TZ).await;
        let p = s.add_task(new("p")).await.unwrap();
        let c = s.add_task(sub(p, "c")).await.unwrap();
        let c2 = s.add_task(sub(p, "c2")).await.unwrap();
        set_raw(&mut s, p, "dep_other", Some("x")).await;
        let d = map_of(&mut s, p).await["depends"].clone();
        set_raw(&mut s, p, "depends", Some(&format!("other,{d}"))).await;
        s.complete(c).await.unwrap();
        s.complete(c2).await.unwrap();
        assert_eq!(s.delete_completed(&ListKey::MyTasks).await.unwrap(), 2);
        let m = map_of(&mut s, p).await;
        assert!(!m.contains_key(&dep(c)) && !m.contains_key(&dep(c2)));
        assert_eq!(m["depends"], "other");
        assert!(m.contains_key("dep_other"));
    }

    #[tokio::test]
    async fn move_between_parents_moves_mirror_in_one_undo() {
        let mut s = mem_store(TZ).await;
        let p1 = s.add_task(new("p1")).await.unwrap();
        let p2 = s.add_task(new("p2")).await.unwrap();
        let c = s.add_task(sub(p1, "c")).await.unwrap();
        s.move_task(c, move_to(ListKey::MyTasks, Some(p2), None))
            .await
            .unwrap();
        let m1 = map_of(&mut s, p1).await;
        assert!(!m1.contains_key(&dep(c)) && !m1.contains_key("depends"));
        let m2 = map_of(&mut s, p2).await;
        assert_eq!(m2.get(&dep(c)).map(String::as_str), Some("x"));
        assert_eq!(m2["depends"], c.0.to_string());
        assert!(s.undo().await.unwrap());
        assert!(map_of(&mut s, p1).await.contains_key(&dep(c)));
        assert!(!map_of(&mut s, p2).await.contains_key(&dep(c)));
    }
}
