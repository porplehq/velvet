//! Multi-replica tests on the session route of a real velvet-server, one per
//! test, with seeded accounts. Skipped locally when the binary is missing
//! (`cargo build -p velvet-server`).
#![cfg(all(not(target_arch = "wasm32"), feature = "native"))]

use chrono::NaiveDate;
use taskchampion::SqliteStorage;
use taskchampion::storage::AccessMode;
use tempfile::TempDir;
use velvet_core::store::Store;
use velvet_core::sync::SyncConfig;
use velvet_core::test_support::{Account, spawn_velvet_server};
use velvet_core::views::{list_view, lists};
use velvet_core::{
    Freq, ListKey, MoveTo, NewTask, RepeatEnd, RepeatRule, SortMode, VelvetError, When,
};
use velvet_core::{TaskId, TaskPatch};

const TZ: chrono_tz::Tz = chrono_tz::UTC;

struct Device {
    store: Store<SqliteStorage>,
    cfg: SyncConfig,
    _dir: TempDir,
}

impl Device {
    async fn new(key: &Account) -> Device {
        let dir = TempDir::new().unwrap();
        let storage = SqliteStorage::new(dir.path(), AccessMode::ReadWrite, true)
            .await
            .unwrap();
        Device {
            store: Store::open(storage, TZ).await.unwrap(),
            cfg: key.config(false),
            _dir: dir,
        }
    }
    async fn sync(&mut self) {
        self.store.sync(&self.cfg).await.unwrap();
    }
}

fn new_task(list: ListKey, title: &str) -> NewTask {
    NewTask {
        list,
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

fn titles(d: &Device, list: &ListKey) -> Vec<String> {
    list_view(
        d.store.index(),
        list,
        velvet_core::test_support::today(),
        velvet_core::test_support::now(),
    )
    .unwrap()
    .open
    .iter()
    .map(|n| n.task.title.clone())
    .collect()
}

#[tokio::test]
async fn edits_to_different_fields_both_survive() {
    let Some(srv) = spawn_velvet_server() else {
        return;
    };
    let k = Account::new(&srv).await;
    let (mut a, mut b) = (Device::new(&k).await, Device::new(&k).await);
    let id = a
        .store
        .add_task(new_task(ListKey::MyTasks, "old"))
        .await
        .unwrap();
    a.sync().await;
    b.sync().await;
    a.store
        .update_task(
            id,
            TaskPatch {
                title: Some("new".into()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    b.store
        .update_task(
            id,
            TaskPatch {
                starred: Some(true),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    a.sync().await;
    b.sync().await;
    a.sync().await;
    for d in [&a, &b] {
        let t = velvet_core::views::task(
            d.store.index(),
            id,
            chrono::Utc::now().date_naive(),
            chrono::Utc::now(),
        )
        .unwrap();
        assert_eq!(t.title, "new");
        assert!(t.starred);
    }
}

#[tokio::test]
async fn offline_complete_same_repeating_instance_yields_one_successor() {
    let Some(srv) = spawn_velvet_server() else {
        return;
    };
    let k = Account::new(&srv).await;
    let (mut a, mut b) = (Device::new(&k).await, Device::new(&k).await);
    let id = a
        .store
        .add_task(NewTask {
            when: Some(When::AllDay(NaiveDate::from_ymd_opt(2099, 5, 4).unwrap())),
            repeat: Some(RepeatRule {
                freq: Freq::Daily,
                interval: 1,
                weekdays: vec![],
                monthly: None,
                end: RepeatEnd::Never,
            }),
            ..new_task(ListKey::MyTasks, "water plants")
        })
        .await
        .unwrap();
    a.sync().await;
    b.sync().await;
    let sa = a.store.complete(id).await.unwrap().unwrap();
    let sb = b.store.complete(id).await.unwrap().unwrap();
    assert_eq!(sa, sb);
    a.sync().await;
    b.sync().await;
    a.sync().await;
    for d in [&a, &b] {
        let v = list_view(
            d.store.index(),
            &ListKey::MyTasks,
            velvet_core::test_support::today(),
            velvet_core::test_support::now(),
        )
        .unwrap();
        assert_eq!(v.open.len(), 1);
        assert_eq!(v.open[0].task.id, sa);
    }
}

#[tokio::test]
async fn concurrent_reorder_keeps_all_tasks() {
    let Some(srv) = spawn_velvet_server() else {
        return;
    };
    let k = Account::new(&srv).await;
    let (mut a, mut b) = (Device::new(&k).await, Device::new(&k).await);
    let mut ids: Vec<TaskId> = vec![];
    for t in ["t1", "t2", "t3", "t4"] {
        let after = ids.last().copied();
        let id = a
            .store
            .add_task(new_task(ListKey::MyTasks, t))
            .await
            .unwrap();
        a.store
            .move_task(
                id,
                MoveTo {
                    list: ListKey::MyTasks,
                    parent: None,
                    after,
                },
            )
            .await
            .unwrap();
        ids.push(id);
    }
    a.sync().await;
    b.sync().await;
    let top = || MoveTo {
        list: ListKey::MyTasks,
        parent: None,
        after: None,
    };
    a.store.move_task(ids[2], top()).await.unwrap();
    b.store.move_task(ids[3], top()).await.unwrap();
    a.sync().await;
    b.sync().await;
    a.sync().await;
    let (ta, tb) = (titles(&a, &ListKey::MyTasks), titles(&b, &ListKey::MyTasks));
    assert_eq!(ta, tb);
    let mut sorted = ta.clone();
    sorted.sort();
    assert_eq!(sorted, ["t1", "t2", "t3", "t4"]);
}

#[tokio::test]
async fn rename_with_offline_add_surfaces_old_name() {
    let Some(srv) = spawn_velvet_server() else {
        return;
    };
    let k = Account::new(&srv).await;
    let (mut a, mut b) = (Device::new(&k).await, Device::new(&k).await);
    let work = a.store.create_list("Work").await.unwrap();
    a.sync().await;
    b.sync().await;
    a.store.rename_list(&work, "Job").await.unwrap();
    let id = b
        .store
        .add_task(new_task(ListKey::Named("Work".into()), "offline task"))
        .await
        .unwrap();
    a.sync().await;
    b.sync().await;
    a.sync().await;
    for d in [&a, &b] {
        let names: Vec<String> = lists(
            d.store.index(),
            velvet_core::test_support::today(),
            velvet_core::test_support::now(),
        )
        .into_iter()
        .map(|l| l.name)
        .collect();
        assert!(names.contains(&"Job".to_string()), "{names:?}");
        assert!(names.contains(&"Work".to_string()), "{names:?}");
        let t = velvet_core::views::task(
            d.store.index(),
            id,
            chrono::Utc::now().date_naive(),
            chrono::Utc::now(),
        )
        .unwrap();
        assert_eq!(t.title, "offline task");
        assert_eq!(titles(d, &ListKey::Named("Work".into())), ["offline task"]);
    }
}

#[tokio::test]
async fn concurrent_same_list_name_collapses() {
    let Some(srv) = spawn_velvet_server() else {
        return;
    };
    let k = Account::new(&srv).await;
    let (mut a, mut b) = (Device::new(&k).await, Device::new(&k).await);
    // A has one list before "Shopping", B has three, so the two "Shopping"
    // records get different orders; the sorts differ too.
    a.store.create_list("Pre").await.unwrap();
    let sa = a.store.create_list("Shopping").await.unwrap();
    a.store.set_list_sort(&sa, SortMode::Title).await.unwrap();
    b.store.create_list("E1").await.unwrap();
    b.store.create_list("E2").await.unwrap();
    b.store.create_list("E3").await.unwrap();
    let sb = b.store.create_list("Shopping").await.unwrap();
    b.store
        .set_list_sort(&sb, SortMode::Deadline)
        .await
        .unwrap();
    a.sync().await;
    b.sync().await;
    a.sync().await;
    for d in [&a, &b] {
        let shopping: Vec<_> = d
            .store
            .index()
            .lists
            .values()
            .filter(|l| l.name == "Shopping")
            .collect();
        assert_eq!(shopping.len(), 2, "both records exist after the sync");
        assert_ne!(shopping[0].sort, shopping[1].sort);
        assert_ne!(shopping[0].order, shopping[1].order);
        let winner = shopping.iter().min_by_key(|l| l.uuid).unwrap();
        let e3 = d
            .store
            .index()
            .lists
            .values()
            .find(|l| l.name == "E3")
            .unwrap();
        // The premise: E3 sorts strictly between the two "Shopping" orders.
        let (lo, hi) = (
            shopping.iter().map(|l| &l.order).min().unwrap(),
            shopping.iter().map(|l| &l.order).max().unwrap(),
        );
        assert!(
            lo < &e3.order && &e3.order < hi,
            "{lo:?} {:?} {hi:?}",
            e3.order
        );

        let all = lists(
            d.store.index(),
            velvet_core::test_support::today(),
            velvet_core::test_support::now(),
        );
        let mine: Vec<_> = all.iter().filter(|l| l.name == "Shopping").collect();
        assert_eq!(mine.len(), 1);
        // The lowest uuid supplies the sort ...
        assert_eq!(mine[0].sort, winner.sort);
        // ... and the order: Shopping lands before E3 exactly when the winner's order does.
        let pos = |n: &str| all.iter().position(|l| l.name == n).unwrap();
        assert_eq!(pos("Shopping") < pos("E3"), winner.order < e3.order);
    }
}

#[tokio::test]
async fn sync_errors_are_typed_and_harmless() {
    let Some(srv) = spawn_velvet_server() else {
        return;
    };
    let k = Account::new(&srv).await;
    let mut a = Device::new(&k).await;
    a.store.create_list("Work").await.unwrap();
    a.sync().await;

    let mut b = Device::new(&k).await;
    let before = b.store.index().clone();

    // Unreachable server.
    let mut dead = k.clone();
    dead.server = velvet_core::sync::ServerUrl::parse("http://127.0.0.1:9").unwrap();
    let err = b.store.sync(&dead.config(false)).await.unwrap_err();
    assert!(matches!(err, VelvetError::SyncUnreachable(_)), "{err:?}");
    assert_eq!(*b.store.index(), before);

    // Wrong secret on a client id that has data.
    let mut wrong = k.clone();
    wrong.key = velvet_core::key::EncryptionKey::generate();
    let err = b.store.sync(&wrong.config(false)).await.unwrap_err();
    assert!(matches!(err, VelvetError::SyncRejected(_)), "{err:?}");
    assert_eq!(*b.store.index(), before);

    // A correct sync still works.
    let out = b.store.sync(&k.config(false)).await.unwrap();
    assert!(out.changed);
    assert_eq!(
        lists(
            b.store.index(),
            velvet_core::test_support::today(),
            velvet_core::test_support::now()
        )
        .len(),
        2
    );
    // Nothing new: unchanged.
    assert!(!b.store.sync(&k.config(false)).await.unwrap().changed);
}

#[tokio::test]
async fn sync_complete_uncomplete_repeating_converges() {
    let Some(srv) = spawn_velvet_server() else {
        return;
    };
    let k = Account::new(&srv).await;
    let (mut a, mut b) = (Device::new(&k).await, Device::new(&k).await);
    let id = a
        .store
        .add_task(NewTask {
            when: Some(When::AllDay(NaiveDate::from_ymd_opt(2099, 5, 4).unwrap())),
            repeat: Some(RepeatRule {
                freq: Freq::Daily,
                interval: 1,
                weekdays: vec![],
                monthly: None,
                end: RepeatEnd::Never,
            }),
            ..new_task(ListKey::MyTasks, "water plants")
        })
        .await
        .unwrap();
    a.sync().await;
    b.sync().await;
    // Both complete it offline; A then changes its mind.
    let succ = a.store.complete(id).await.unwrap().unwrap();
    assert_eq!(b.store.complete(id).await.unwrap(), Some(succ));
    a.store.uncomplete(id).await.unwrap();
    a.sync().await;
    b.sync().await;
    a.sync().await;
    b.sync().await;

    // Far-future "today" so a surviving successor is visible.
    let today = velvet_core::test_support::today();
    let open_ids = |d: &Device| -> Vec<TaskId> {
        let mut v: Vec<TaskId> = list_view(
            d.store.index(),
            &ListKey::MyTasks,
            today,
            velvet_core::test_support::now(),
        )
        .unwrap()
        .open
        .iter()
        .map(|n| n.task.id)
        .collect();
        v.sort_by_key(|t| t.0);
        v
    };
    let (oa, ob) = (open_ids(&a), open_ids(&b));
    assert_eq!(oa, ob, "replicas disagree");
    // Exactly one open instance of the series, whichever way the race went.
    assert_eq!(oa.len(), 1, "open instances: {oa:?}");
    let st = |d: &Device, t: TaskId| d.store.index().task(t).map(|r| r.status);
    assert_eq!(st(&a, id), st(&b, id));
    assert_eq!(st(&a, succ), st(&b, succ));
}

#[tokio::test]
async fn probe_new_key_is_empty_and_uploads_nothing() {
    let Some(srv) = spawn_velvet_server() else {
        return;
    };
    let k = Account::new(&srv).await;
    for _ in 0..2 {
        let p = velvet_core::join::probe_remote(&k.config(false))
            .await
            .unwrap();
        assert!(!p.has_data);
        assert!(p.record_uuids.is_empty());
        assert!(p.meta.is_none());
    }
    // Nothing was uploaded: a new device's first sync pulls nothing and,
    // having only its default meta, sees no change.
    let mut d = Device::new(&k).await;
    let out = d.store.sync(&d.cfg).await.unwrap();
    assert!(!out.changed);
    // The probe did not leave a version behind that a device's own
    // state differs from: the server has only this device's meta.
    let p = velvet_core::join::probe_remote(&k.config(false))
        .await
        .unwrap();
    assert!(!p.has_data);
    assert!(p.record_uuids.is_empty(), "meta is excluded from the uuids");
}

#[tokio::test]
async fn probe_sees_tasks_and_deletes() {
    let Some(srv) = spawn_velvet_server() else {
        return;
    };
    let k = Account::new(&srv).await;
    let mut a = Device::new(&k).await;
    let id = a
        .store
        .add_task(new_task(ListKey::MyTasks, "t"))
        .await
        .unwrap();
    a.sync().await;
    let p = velvet_core::join::probe_remote(&k.config(false))
        .await
        .unwrap();
    assert!(p.has_data);
    assert_eq!((p.tasks, p.lists), (1, 0));
    assert!(p.record_uuids.contains(&id.0));
    a.store.delete_task(id).await.unwrap();
    a.sync().await;
    let p = velvet_core::join::probe_remote(&k.config(false))
        .await
        .unwrap();
    assert!(!p.has_data);
    assert_eq!((p.tasks, p.lists), (0, 0));
    assert!(p.record_uuids.contains(&id.0), "deleted records are listed");
}

#[tokio::test]
async fn probe_reports_meta_and_lists() {
    let Some(srv) = spawn_velvet_server() else {
        return;
    };
    let k = Account::new(&srv).await;
    let mut a = Device::new(&k).await;
    a.store
        .rename_list(&ListKey::MyTasks, "Inbox")
        .await
        .unwrap();
    a.store.create_list("Work").await.unwrap();
    a.sync().await;
    let p = velvet_core::join::probe_remote(&k.config(false))
        .await
        .unwrap();
    assert_eq!(
        p.meta.as_ref().unwrap().my_tasks_name.as_deref(),
        Some("Inbox")
    );
    assert_eq!(p.lists, 1);
    let names: Vec<&str> = p.list_entries.iter().map(|(n, _)| n.as_str()).collect();
    assert!(names.contains(&"work"), "{names:?}");
    assert_eq!(names.len(), 1);
}

// ---- joining a key (design 5.3) ----

use std::collections::BTreeSet;
use uuid::Uuid;
use velvet_core::TaskStatus;
use velvet_core::engine::{Command, CommandOutput, Engine, EngineConfig};
use velvet_core::join::{JoinMode, probe_remote};

/// A device on the engine, which is what joining goes through.
struct J {
    engine: Engine,
    cfg: SyncConfig,
    key: Account,
    _dir: TempDir,
}

impl J {
    async fn new(key: &Account) -> J {
        let dir = TempDir::new().unwrap();
        let engine = Engine::open_sqlite(dir.path().to_path_buf(), EngineConfig { tz: TZ })
            .await
            .unwrap();
        J {
            engine,
            cfg: key.config(false),
            key: key.clone(),
            _dir: dir,
        }
    }
    async fn add(&self, list: ListKey, title: &str) -> TaskId {
        match self
            .engine
            .exec(Command::AddTask(new_task(list, title)))
            .await
            .unwrap()
        {
            CommandOutput::Task(id) => id,
            other => panic!("{other:?}"),
        }
    }
    async fn run(&self, cmd: Command) {
        self.engine.exec(cmd).await.unwrap();
    }
    async fn create_list(&self, name: &str) {
        self.run(Command::CreateList { name: name.into() }).await;
    }
    async fn sync(&self) {
        self.engine.sync(self.cfg.clone()).await.unwrap();
    }
    async fn join(
        &self,
        mode: Option<JoinMode>,
        last: Option<Uuid>,
    ) -> velvet_core::Result<velvet_core::sync::SyncOutcome> {
        self.engine.join(self.cfg.clone(), last, mode).await
    }
    async fn check(&self, last: Option<Uuid>) -> velvet_core::join::JoinCheck {
        self.engine
            .check_join(self.cfg.clone(), last)
            .await
            .unwrap()
    }
    /// Ids of the live tasks.
    fn ids(&self) -> BTreeSet<Uuid> {
        self.engine
            .snapshot()
            .tasks
            .iter()
            .filter(|(_, t)| t.status != TaskStatus::Deleted)
            .map(|(id, _)| id.0)
            .collect()
    }
    /// List names in display order, My Tasks first.
    fn names(&self) -> Vec<String> {
        lists(
            &self.engine.snapshot(),
            velvet_core::test_support::today(),
            velvet_core::test_support::now(),
        )
        .into_iter()
        .map(|l| l.name)
        .collect()
    }
    fn my_tasks(&self) -> (String, SortMode) {
        let l = lists(
            &self.engine.snapshot(),
            velvet_core::test_support::today(),
            velvet_core::test_support::now(),
        )
        .into_iter()
        .find(|l| l.key == ListKey::MyTasks)
        .unwrap();
        (l.name, l.sort)
    }
    fn live_list_records(&self) -> BTreeSet<Uuid> {
        self.engine
            .snapshot()
            .lists
            .values()
            .filter(|l| !l.deleted)
            .map(|l| l.uuid)
            .collect()
    }
}

fn ids_of(v: &[TaskId]) -> BTreeSet<Uuid> {
    v.iter().map(|t| t.0).collect()
}

async fn remote_uuids(k: &Account) -> std::collections::HashSet<Uuid> {
    probe_remote(&k.config(false)).await.unwrap().record_uuids
}

#[tokio::test]
async fn new_key_with_local_tasks_uploads() {
    let Some(srv) = spawn_velvet_server() else {
        return;
    };
    let k = Account::new(&srv).await;
    let a = J::new(&k).await;
    a.run(Command::RenameList {
        list: ListKey::MyTasks,
        name: "Inbox".into(),
    })
    .await;
    a.create_list("Work").await;
    a.create_list("Errands").await;
    let t1 = a.add(ListKey::MyTasks, "one").await;
    let t2 = a.add(ListKey::Named("Work".into()), "two").await;
    let check = a.check(None).await;
    assert!(!check.ask && !check.same_account);
    assert_eq!(check.remote_tasks, 0);
    assert_eq!(check.local_tasks, 2);
    a.join(None, None).await.unwrap();

    let b = J::new(&k).await;
    assert!(!b.check(None).await.ask);
    b.join(None, None).await.unwrap();
    assert_eq!(b.ids(), ids_of(&[t1, t2]));
    assert_eq!(b.ids(), a.ids());
    assert_eq!(b.names(), a.names());
    assert_eq!(b.names(), ["Inbox", "Work", "Errands"]);
    assert_eq!(b.live_list_records(), a.live_list_records());
}

#[tokio::test]
async fn join_asks_only_when_both_sides_have_data() {
    let Some(srv) = spawn_velvet_server() else {
        return;
    };
    // (local data, server data) -> ask
    for (local, server) in [(false, false), (true, false), (false, true), (true, true)] {
        let k = Account::new(&srv).await;
        if server {
            let s = J::new(&k).await;
            s.add(ListKey::MyTasks, "on server").await;
            s.sync().await;
        }
        let d = J::new(&k).await;
        if local {
            d.add(ListKey::MyTasks, "local").await;
        }
        let c = d.check(None).await;
        assert_eq!(c.ask, local && server, "local={local} server={server}");
        // The same account never asks, even with data on both sides.
        let c = d.check(Some(k.client_id)).await;
        assert!(!c.ask && c.same_account, "local={local} server={server}");
    }
}

/// The account in the merge tests: My Tasks renamed "Inbox" with sort Date,
/// lists Errands then Work, a task in each.
async fn account_with_layout(k: &Account) -> (J, Vec<TaskId>) {
    let a = J::new(k).await;
    a.run(Command::RenameList {
        list: ListKey::MyTasks,
        name: "Inbox".into(),
    })
    .await;
    a.run(Command::SetListSort {
        list: ListKey::MyTasks,
        sort: SortMode::Date,
    })
    .await;
    a.create_list("Work").await;
    a.create_list("Errands").await;
    a.run(Command::MoveList {
        list: ListKey::Named("Errands".into()),
        to_index: 1,
    })
    .await;
    let ids = vec![
        a.add(ListKey::MyTasks, "a inbox").await,
        a.add(ListKey::Named("Work".into()), "a work").await,
        a.add(ListKey::Named("Errands".into()), "a errand").await,
    ];
    a.sync().await;
    (a, ids)
}

/// B's offline data: "work" (lowercase), "Home", a task in each and one in My Tasks.
async fn offline_device(k: &Account) -> (J, Vec<TaskId>) {
    let b = J::new(k).await;
    b.create_list("work").await;
    b.create_list("Home").await;
    let ids = vec![
        b.add(ListKey::MyTasks, "b inbox").await,
        b.add(ListKey::Named("work".into()), "b work").await,
        b.add(ListKey::Named("Home".into()), "b home").await,
    ];
    (b, ids)
}

async fn assert_merged(a: &J, b: &J, expect: &BTreeSet<Uuid>) {
    for d in [a, b] {
        assert_eq!(&d.ids(), expect);
        assert_eq!(d.names(), ["Inbox", "Errands", "Work", "Home"]);
        assert_eq!(d.my_tasks(), ("Inbox".to_string(), SortMode::Date));
        let live = d.engine.snapshot();
        let names: Vec<String> = live
            .lists
            .values()
            .filter(|l| !l.deleted)
            .map(|l| l.name.to_lowercase())
            .collect();
        assert_eq!(
            names.iter().filter(|n| *n == "work").count(),
            1,
            "one Work record: {names:?}"
        );
    }
    assert_eq!(a.live_list_records(), b.live_list_records());
}

#[tokio::test]
async fn merge_combines_lists_and_keeps_account_layout() {
    let Some(srv) = spawn_velvet_server() else {
        return;
    };
    let k = Account::new(&srv).await;
    let (a, a_ids) = account_with_layout(&k).await;
    let a_work = a
        .engine
        .snapshot()
        .lists
        .values()
        .find(|l| l.name == "Work")
        .unwrap()
        .uuid;
    let (b, b_ids) = offline_device(&k).await;
    assert!(b.check(None).await.ask);
    b.join(Some(JoinMode::Merge), None).await.unwrap();
    for _ in 0..3 {
        a.sync().await;
        b.sync().await;
    }
    let expect: BTreeSet<Uuid> = ids_of(&a_ids).union(&ids_of(&b_ids)).copied().collect();
    assert_merged(&a, &b, &expect).await;
    assert!(a.live_list_records().contains(&a_work));
}

#[tokio::test]
async fn merge_retry_after_failure_converges() {
    let Some(srv) = spawn_velvet_server() else {
        return;
    };
    let k = Account::new(&srv).await;
    let (a, a_ids) = account_with_layout(&k).await;
    let a_work = a
        .engine
        .snapshot()
        .lists
        .values()
        .find(|l| l.name == "Work")
        .unwrap()
        .uuid;
    let (b, b_ids) = offline_device(&k).await;
    let before = b.ids();
    // The first attempt cannot reach the server.
    let mut dead = k.clone();
    dead.server = velvet_core::sync::ServerUrl::parse("http://127.0.0.1:9").unwrap();
    let err = b
        .engine
        .join(dead.config(false), None, Some(JoinMode::Merge))
        .await
        .unwrap_err();
    assert!(matches!(err, VelvetError::SyncUnreachable(_)), "{err:?}");
    assert_eq!(b.ids(), before, "nothing was lost");
    b.join(Some(JoinMode::Merge), None).await.unwrap();
    // A repeat after a success is a plain, harmless retry as well.
    b.join(Some(JoinMode::Merge), None).await.unwrap();
    for _ in 0..3 {
        a.sync().await;
        b.sync().await;
    }
    let expect: BTreeSet<Uuid> = ids_of(&a_ids).union(&ids_of(&b_ids)).copied().collect();
    assert_merged(&a, &b, &expect).await;
    assert!(a.live_list_records().contains(&a_work));
    assert!(remote_uuids(&k).await.contains(&a_work));
}

#[tokio::test]
async fn keep_remote_discards_without_traces() {
    let Some(srv) = spawn_velvet_server() else {
        return;
    };
    let k = Account::new(&srv).await;
    let (a, a_ids) = account_with_layout(&k).await;
    let (b, _) = offline_device(&k).await;
    let b_old: BTreeSet<Uuid> = b.ids();
    let b_old_lists = b.live_list_records();
    b.join(Some(JoinMode::KeepRemote), None).await.unwrap();
    assert_eq!(b.ids(), ids_of(&a_ids));
    assert_eq!(b.names(), ["Inbox", "Errands", "Work"]);
    assert_eq!(b.my_tasks(), ("Inbox".to_string(), SortMode::Date));
    a.sync().await;
    assert_eq!(a.ids(), ids_of(&a_ids));
    let remote = remote_uuids(&k).await;
    for old in b_old.iter().chain(b_old_lists.iter()) {
        assert!(!remote.contains(old), "{old} leaked to the server");
    }
}

#[tokio::test]
async fn rejoin_same_account_is_plain_sync() {
    let Some(srv) = spawn_velvet_server() else {
        return;
    };
    let k = Account::new(&srv).await;
    let a = J::new(&k).await;
    a.create_list("Work").await;
    let t1 = a.add(ListKey::Named("Work".into()), "one").await;
    a.sync().await;
    let lists_before = a.live_list_records();
    // Sync is "turned off": the device just stops syncing and keeps working.
    let t2 = a.add(ListKey::MyTasks, "two").await;
    let c = a.check(Some(k.client_id)).await;
    assert!(!c.ask && c.same_account);
    a.join(None, Some(k.client_id)).await.unwrap();
    assert_eq!(a.ids(), ids_of(&[t1, t2]));
    assert_eq!(a.live_list_records(), lists_before);
    let remote = remote_uuids(&k).await;
    assert!(remote.contains(&t1.0) && remote.contains(&t2.0));
}

#[tokio::test]
async fn switch_account_merge_uploads_everything() {
    let Some(srv) = spawn_velvet_server() else {
        return;
    };
    let x = Account::new(&srv).await;
    let y = Account::new(&srv).await;
    let a = J::new(&x).await;
    let mine = [
        a.add(ListKey::MyTasks, "1").await,
        a.add(ListKey::MyTasks, "2").await,
        a.add(ListKey::MyTasks, "3").await,
    ];
    a.sync().await;
    let (yd, y_ids) = account_with_layout(&y).await;
    // Join Y with the cfg of Y.
    let a_on_y = J {
        cfg: y.config(false),
        key: y.clone(),
        ..a
    };
    let c = a_on_y.check(Some(x.client_id)).await;
    assert!(c.ask && !c.same_account);
    a_on_y
        .join(Some(JoinMode::Merge), Some(x.client_id))
        .await
        .unwrap();
    let remote = remote_uuids(&y).await;
    for t in &mine {
        assert!(remote.contains(&t.0), "{t:?} missing on Y");
    }
    let expect: BTreeSet<Uuid> = ids_of(&mine).union(&ids_of(&y_ids)).copied().collect();
    assert_eq!(a_on_y.ids(), expect);
    yd.sync().await;
    assert_eq!(yd.ids(), expect);
    assert_eq!(a_on_y.key.client_id, y.client_id);
}

#[tokio::test]
async fn switch_account_does_not_upload_trashed_tasks() {
    let Some(srv) = spawn_velvet_server() else {
        return;
    };
    let x = Account::new(&srv).await;
    let y = Account::new(&srv).await;
    let a = J::new(&x).await;
    let kept = a.add(ListKey::MyTasks, "kept").await;
    let trashed = a.add(ListKey::MyTasks, "trashed").await;
    a.sync().await;
    a.run(Command::DeleteTask { id: trashed }).await;
    let (_yd, _) = account_with_layout(&y).await;
    let a_on_y = J {
        cfg: y.config(false),
        key: y.clone(),
        ..a
    };
    a_on_y
        .join(Some(JoinMode::Merge), Some(x.client_id))
        .await
        .unwrap();
    let remote = remote_uuids(&y).await;
    assert!(remote.contains(&kept.0));
    assert!(!remote.contains(&trashed.0), "trashed task uploaded");
}

#[tokio::test]
async fn fresh_join_keeps_account_meta() {
    let Some(srv) = spawn_velvet_server() else {
        return;
    };
    let k = Account::new(&srv).await;
    let a = J::new(&k).await;
    a.run(Command::RenameList {
        list: ListKey::MyTasks,
        name: "Inbox".into(),
    })
    .await;
    a.sync().await;
    // B's default meta is written after A's; it must still not win.
    tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
    let b = J::new(&k).await;
    b.join(None, None).await.unwrap();
    assert_eq!(b.my_tasks().0, "Inbox");
    a.sync().await;
    b.sync().await;
    a.sync().await;
    assert_eq!(a.my_tasks().0, "Inbox");
    assert_eq!(b.my_tasks().0, "Inbox");
}

#[tokio::test]
async fn join_without_mode_when_asking_is_invalid_input() {
    let Some(srv) = spawn_velvet_server() else {
        return;
    };
    let k = Account::new(&srv).await;
    let (_a, _) = account_with_layout(&k).await;
    let (b, _) = offline_device(&k).await;
    let before = b.ids();
    let err = b.join(None, None).await.unwrap_err();
    assert!(
        matches!(&err, VelvetError::InvalidInput(m) if m == "choose how to join"),
        "{err:?}"
    );
    assert_eq!(b.ids(), before);
}

/// A device synced to account X with three tasks, now pointed at Y.
async fn device_on_x_pointed_at_y(x: &Account, y: &Account) -> (J, Vec<TaskId>) {
    let a = J::new(x).await;
    let mine = vec![
        a.add(ListKey::MyTasks, "1").await,
        a.add(ListKey::MyTasks, "2").await,
        a.add(ListKey::MyTasks, "3").await,
    ];
    a.sync().await;
    (
        J {
            cfg: y.config(false),
            key: y.clone(),
            ..a
        },
        mine,
    )
}

#[tokio::test]
async fn keep_remote_after_switching_account_takes_the_new_account() {
    let Some(srv) = spawn_velvet_server() else {
        return;
    };
    let (x, y) = (Account::new(&srv).await, Account::new(&srv).await);
    let (_yd, y_ids) = account_with_layout(&y).await;
    let (a, mine) = device_on_x_pointed_at_y(&x, &y).await;
    a.join(Some(JoinMode::KeepRemote), Some(x.client_id))
        .await
        .unwrap();
    assert_eq!(a.ids(), ids_of(&y_ids));
    assert_eq!(a.my_tasks().0, "Inbox");
    // None of this device's old records reached Y.
    let remote = remote_uuids(&y).await;
    for t in &mine {
        assert!(!remote.contains(&t.0));
    }
}

#[tokio::test]
async fn no_own_data_after_switching_account_keeps_unsynced_edits_only() {
    let Some(srv) = spawn_velvet_server() else {
        return;
    };
    for (pending, filled) in [(true, false), (false, false), (true, true), (false, true)] {
        let (x, y) = (Account::new(&srv).await, Account::new(&srv).await);
        if filled {
            let other = J::new(&y).await;
            other.add(ListKey::MyTasks, "theirs").await;
            other.sync().await;
        }
        let a = J::new(&x).await;
        let t = a.add(ListKey::MyTasks, "gone").await;
        if !pending {
            a.run(Command::DeleteTask { id: t }).await;
        }
        a.sync().await;
        if pending {
            // Deleted after the last sync: an unsynced operation, but no data.
            a.run(Command::DeleteTask { id: t }).await;
        }
        // An unsynced live task is kept. Trashed ones go to an empty account, as
        // deleted, and never to one with other tasks.
        let live = if pending && !filled {
            Some(a.add(ListKey::MyTasks, "live").await)
        } else {
            None
        };
        let a = J {
            cfg: y.config(false),
            key: y.clone(),
            ..a
        };
        assert!(!a.check(Some(x.client_id)).await.ask);
        a.join(None, Some(x.client_id)).await.unwrap();
        let remote = remote_uuids(&y).await;
        assert_eq!(remote.contains(&t.0), !filled, "pending={pending}");
        let fresh = J::new(&y).await;
        fresh.sync().await;
        assert!(!fresh.ids().contains(&t.0), "pending={pending}");
        if let Some(live) = live {
            assert!(remote.contains(&live.0), "unsynced live task lost");
        }
    }
}

/// Starred's sort lives on the settings record, so every device gets it, and
/// each mode's order and headings follow. Undo goes back to the order before.
#[tokio::test]
async fn starred_sort_syncs_between_devices() {
    let Some(srv) = spawn_velvet_server() else {
        return;
    };
    let k = Account::new(&srv).await;
    let (a, b) = (J::new(&k).await, J::new(&k).await);
    let starred = |d: &J| {
        velvet_core::views::starred(
            &d.engine.snapshot(),
            velvet_core::test_support::today(),
            velvet_core::test_support::now(),
        )
    };
    let early = velvet_core::test_support::today() - chrono::Duration::days(2);
    for (title, deadline) in [("b", None), ("a", Some(early))] {
        a.run(Command::AddTask(NewTask {
            starred: true,
            deadline,
            ..new_task(ListKey::MyTasks, title)
        }))
        .await;
    }
    a.sync().await;
    b.sync().await;
    assert_eq!(starred(&b).sort, SortMode::StarredRecently);

    for sort in [SortMode::Title, SortMode::Deadline, SortMode::Date] {
        a.run(Command::SetStarredSort { sort }).await;
        a.sync().await;
        b.sync().await;
        let v = starred(&b);
        assert_eq!(v.sort, sort);
        assert_eq!(v, starred(&a), "{sort:?}");
    }
    let v = starred(&b);
    assert_eq!(v.open[0].heading, Some(velvet_core::Heading::NoDate));

    b.run(Command::SetStarredSort {
        sort: SortMode::Deadline,
    })
    .await;
    b.sync().await;
    a.sync().await;
    let v = starred(&a);
    assert_eq!(v.sort, SortMode::Deadline);
    let titles: Vec<_> = v.open.iter().map(|n| n.task.title.as_str()).collect();
    assert_eq!(titles, ["a", "b"]);
    assert_eq!(v.open[0].heading, Some(velvet_core::Heading::Past));
    assert_eq!(v.open[1].heading, Some(velvet_core::Heading::NoDeadline));

    // My order isn't a Starred sort.
    let err = a
        .engine
        .exec(Command::SetStarredSort {
            sort: SortMode::MyOrder,
        })
        .await
        .unwrap_err();
    assert!(matches!(err, VelvetError::InvalidInput(_)), "{err:?}");

    // Undo, as after a list's sort.
    a.run(Command::SetStarredSort {
        sort: SortMode::Title,
    })
    .await;
    assert_eq!(
        a.engine.exec(Command::Undo).await.unwrap(),
        CommandOutput::Undone(true)
    );
    a.sync().await;
    b.sync().await;
    assert_eq!(starred(&b).sort, SortMode::Deadline);
}

#[tokio::test]
async fn tags_changed_on_two_devices_are_both_kept() {
    let Some(srv) = spawn_velvet_server() else {
        return;
    };
    let k = Account::new(&srv).await;
    let (mut a, mut b) = (Device::new(&k).await, Device::new(&k).await);
    let task = NewTask {
        tags: vec!["old".into(), "stays".into()],
        ..new_task(ListKey::MyTasks, "t")
    };
    let id = a.store.add_task(task).await.unwrap();
    a.sync().await;
    b.sync().await;
    let patch = |add: &str, remove: &[&str]| TaskPatch {
        add_tags: vec![add.into()],
        remove_tags: remove.iter().map(|t| t.to_string()).collect(),
        ..Default::default()
    };
    a.store
        .update_task(id, patch("from-a", &["old"]))
        .await
        .unwrap();
    b.store.update_task(id, patch("from-b", &[])).await.unwrap();
    a.sync().await;
    b.sync().await;
    a.sync().await;
    for d in [&a, &b] {
        let tags = &d.store.index().task(id).unwrap().tags;
        assert_eq!(tags, &["from-a", "from-b", "stays"]);
    }
}

/// Both import, the second before it has synced and after changes in the other
/// app: what was done to the tasks on the first stays. (Without those changes
/// both write the same values, which is no conflict.)
#[tokio::test]
async fn importing_on_two_devices_undoes_nothing() {
    use velvet_core::import::{ImportOptions, ImportSource};
    let Some(srv) = spawn_velvet_server() else {
        return;
    };
    const FILE: &str = include_str!("fixtures/microsoft_todo_small.json");
    let import = async |d: &mut Device, file: &str| {
        let options = ImportOptions { completed: false };
        let source = ImportSource::MicrosoftToDo;
        let done = d.store.import_tasks(source, file, options, true).await;
        assert_eq!(done.unwrap().tasks, 6);
    };
    let find = |d: &Device, title: &str| {
        let mut tasks = d.store.index().tasks.values();
        tasks.find(|t| t.title == title).unwrap().clone()
    };
    let k = Account::new(&srv).await;
    let (mut a, mut b) = (Device::new(&k).await, Device::new(&k).await);
    import(&mut a, FILE).await;
    a.sync().await;
    let [ferns, plumber, bins, kitchen] =
        ["Water the ferns", "Call the plumber", "Bins out", "Kitchen"].map(|t| find(&a, t).id);
    a.store.complete(plumber).await.unwrap();
    a.store.delete_task(kitchen).await.unwrap();
    let next = a.store.complete(bins).await.unwrap().unwrap();
    let patch = TaskPatch {
        title: Some("Edited".into()),
        priority: Some(None),
        ..Default::default()
    };
    a.store.update_task(ferns, patch).await.unwrap();
    let home = ListKey::Named("Home".into());
    a.store.rename_list(&home, "House").await.unwrap();
    let wanted = a.store.index().clone();
    a.sync().await;

    let changed = FILE
        .replace("Water the ferns", "Water the plants")
        .replace(r#""displayName": "Home""#, r#""displayName": "Household""#);
    import(&mut b, &changed).await;
    for _ in 0..2 {
        b.sync().await;
        a.sync().await;
    }
    for d in [&a, &b] {
        let index = d.store.index();
        assert_eq!(index.tasks, wanted.tasks);
        assert_eq!(index.lists, wanted.lists);
        assert_eq!(
            index.task(next).unwrap().list,
            ListKey::Named("House".into())
        );
    }
}
