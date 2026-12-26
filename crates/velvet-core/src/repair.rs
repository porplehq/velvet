//! Bringing back a Taskwarrior that can't sync any more, because the server of
//! its account was restored from a backup or emptied.
//!
//! A copy of its database takes part as one more device of the account, so
//! nothing is lost on either side ([`crate::restore`]). Taskwarrior then
//! downloads everything into a new database, which takes the old one's place.
//! The old one is kept beside it, and until then nothing of Taskwarrior's is
//! changed: stopped anywhere, it can be done again.

use crate::error::{Result, VelvetError};
use crate::store::Store;
use crate::sync::{SyncConfig, SyncOutcome};
use chrono_tz::Tz;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use taskchampion::SqliteStorage;
use taskchampion::storage::{AccessMode, Storage};
use uuid::Uuid;

const DATABASE: &str = "taskchampion.sqlite3";
/// The old database gets this name, with the time.
const KEPT: &str = "taskchampion.sqlite3.before-repair-";
/// Our folder in Taskwarrior's, with a name of its own. It is there only while
/// a repair is going on, or was stopped.
const WORK: &str = "velvet-repair-";

const IN_USE: &str = "Taskwarrior is running. Close it and try again.";
const CHANGED: &str =
    "Taskwarrior's tasks changed meanwhile, so its database was left as it is. Try again.";

/// Whether Taskwarrior needs a repair.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Need {
    /// It never synced: an ordinary sync works.
    NeverSynced,
    /// The server knows its last sync: an ordinary sync works.
    Nothing,
    /// It does.
    Repair,
    /// It does, but the account never had any of its tasks: they may be another
    /// account's.
    OtherTasks,
}

/// Removes the folder when dropped.
struct Work(PathBuf);

impl Drop for Work {
    fn drop(&mut self) {
        // If it stays, the next repair removes it.
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub struct Repair {
    /// Taskwarrior's `data.location`.
    dir: PathBuf,
    /// Its database as it was read.
    before: Vec<u8>,
    // Closed before `work` is removed.
    copy: Store<SqliteStorage>,
    work: Work,
    /// What the account has after [`Repair::send`].
    all: HashSet<Uuid>,
}

impl Repair {
    /// Copies the database in `dir`. If a repair was stopped while it swapped
    /// the two databases, the old one is put back first: Taskwarrior may have
    /// made an empty one since.
    pub async fn begin(dir: &Path, tz: Tz) -> Result<Repair> {
        let database = dir.join(DATABASE);
        let left = files_named(dir, WORK)?;
        if !left.is_empty()
            && let Some(old) = files_named(dir, KEPT)?.last()
            && (!database.exists() || is_empty(dir).await?)
        {
            rename(old, &database)?;
        }
        if !database.exists() {
            return Err(VelvetError::InvalidInput(format!(
                "Taskwarrior has no tasks in {}.",
                dir.display()
            )));
        }
        for old in left {
            std::fs::remove_dir_all(&old).map_err(|e| failed(&old, e))?;
        }
        check_closed(dir).await?;
        let before = std::fs::read(&database).map_err(|e| failed(&database, e))?;

        let work = Work(dir.join(format!("{WORK}{}", Uuid::new_v4())));
        create_private_dir(&work.0)?;
        let copy = work.0.join("copy");
        create_private_dir(&copy)?;
        let file = copy.join(DATABASE);
        std::fs::write(&file, &before).map_err(|e| failed(&file, e))?;
        let copy = Store::open_bare(open(&copy).await?, tz).await?;
        Ok(Repair {
            dir: dir.to_path_buf(),
            before,
            copy,
            work,
            all: HashSet::new(),
        })
    }

    /// Compares it with what `cfg`'s account has. Nothing is sent.
    pub async fn need(&mut self, cfg: &SyncConfig) -> Result<Need> {
        if !self.copy.has_synced().await? {
            return Ok(Need::NeverSynced);
        }
        let (knows_it, known) = self.copy.known_to(cfg).await?;
        if knows_it {
            return Ok(Need::Nothing);
        }
        let own = self.copy.own_records(&HashSet::new()).await?;
        if own.is_empty() || own.keys().any(|uuid| known.contains(uuid)) {
            return Ok(Need::Repair);
        }
        Ok(Need::OtherTasks)
    }

    /// Combines the copy with the account and sends what the account lacks.
    pub async fn send(&mut self, cfg: &SyncConfig) -> Result<SyncOutcome> {
        self.copy.note_stored_times().await?;
        let out = self.copy.sync_own(cfg).await?;
        self.all = self.copy.all_data().await?.into_keys().collect();
        Ok(out)
    }

    /// An empty folder for Taskwarrior to sync into, before [`Repair::finish`].
    pub fn new_database(&self) -> Result<PathBuf> {
        let new = self.work.0.join("new");
        create_private_dir(&new)?;
        Ok(new)
    }

    /// Puts the new database in the place of the old one, unless something is
    /// missing in it or the old one was changed since it was read. Returns where
    /// the old one is now.
    pub async fn finish(self) -> Result<PathBuf> {
        let new = self.work.0.join("new");
        check_closed(&new).await?;
        let mut synced = taskchampion::Replica::new(open(&new).await?);
        let there: HashSet<Uuid> = synced.all_task_uuids().await?.into_iter().collect();
        drop(synced);
        if !self.all.is_subset(&there) {
            return Err(VelvetError::Storage(
                "Taskwarrior didn't get all tasks, so its database was left as it is".into(),
            ));
        }

        let database = self.dir.join(DATABASE);
        let new = new.join(DATABASE);
        check_closed(&self.dir).await?;
        let now = std::fs::read(&database).map_err(|e| failed(&database, e))?;
        if now != self.before {
            return Err(VelvetError::InvalidInput(CHANGED.into()));
        }
        let permissions = std::fs::metadata(&database).map(|m| m.permissions());
        permissions
            .and_then(|p| std::fs::set_permissions(&new, p))
            .map_err(|e| failed(&new, e))?;
        let time = chrono::Utc::now().format("%Y%m%d-%H%M%S");
        let old = self.dir.join(format!("{KEPT}{time}"));
        if old.exists() {
            return Err(failed(&old, std::io::ErrorKind::AlreadyExists.into()));
        }
        // It may have started while the file was read.
        if is_open(&self.dir) {
            return Err(VelvetError::InvalidInput(IN_USE.into()));
        }
        rename(&database, &old)?;
        if let Err(e) = rename(&new, &database) {
            rename(&old, &database)?;
            return Err(e);
        }
        Ok(old)
    }
}

async fn open(dir: &Path) -> Result<SqliteStorage> {
    Ok(SqliteStorage::new(dir, AccessMode::ReadWrite, false).await?)
}

async fn is_empty(dir: &Path) -> Result<bool> {
    check_closed(dir).await?;
    Ok(open(dir).await?.txn().await?.is_empty().await?)
}

/// While a database is open there is a `-wal` file beside it.
fn is_open(dir: &Path) -> bool {
    dir.join(format!("{DATABASE}-wal")).exists()
}

/// Checks that nothing has the database in `dir` open, and that all of it is in
/// its one file: the last to close it sees to that and removes the `-wal`, but
/// Taskwarrior's commands that only read leave one.
async fn check_closed(dir: &Path) -> Result<()> {
    drop(open(dir).await?);
    match is_open(dir) {
        true => Err(VelvetError::InvalidInput(IN_USE.into())),
        false => Ok(()),
    }
}

/// Readable by this user only.
fn create_private_dir(dir: &Path) -> Result<()> {
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(dir).map_err(|e| failed(dir, e))
}

/// What in `dir` has a name that starts with `start`, by name.
fn files_named(dir: &Path, start: &str) -> Result<Vec<PathBuf>> {
    let entries = std::fs::read_dir(dir).map_err(|e| failed(dir, e))?;
    let mut found: Vec<PathBuf> = entries
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| {
            let name = p.file_name().and_then(|n| n.to_str());
            name.is_some_and(|n| n.starts_with(start))
        })
        .collect();
    found.sort();
    Ok(found)
}

fn rename(from: &Path, to: &Path) -> Result<()> {
    std::fs::rename(from, to).map_err(|e| failed(from, e))
}

fn failed(path: &Path, e: std::io::Error) -> VelvetError {
    VelvetError::Storage(format!("{}: {e}", path.display()))
}

/// A TaskChampion replica stands in for Taskwarrior, which is one.
/// `tool/taskwarrior/repair.sh` does the same with the real one.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{Account, VelvetServer, spawn_velvet_server};
    use chrono::{DateTime, TimeDelta, Utc};
    use std::collections::{BTreeMap, HashMap};
    use taskchampion::storage::inmemory::InMemoryStorage;
    use taskchampion::{Operation, Replica};

    const TZ: Tz = chrono_tz::UTC;
    type Records = BTreeMap<Uuid, BTreeMap<String, String>>;

    struct Tw(tempfile::TempDir);

    impl Tw {
        fn new() -> Tw {
            Tw(tempfile::tempdir().unwrap())
        }
        fn dir(&self) -> &Path {
            self.0.path()
        }
        async fn sync(&self, cfg: &SyncConfig) {
            sync_into(self.dir(), cfg).await
        }
        async fn set(&self, uuid: Uuid, at: DateTime<Utc>, properties: &[(&str, Option<&str>)]) {
            let mut r = replica(self.dir()).await;
            let ops = changes(&mut r, uuid, at, properties).await;
            r.commit_operations(ops).await.unwrap();
        }
        async fn purge(&self, uuid: Uuid) {
            let mut r = replica(self.dir()).await;
            let mut ops = Vec::new();
            r.get_task_data(uuid)
                .await
                .unwrap()
                .unwrap()
                .delete(&mut ops);
            r.commit_operations(ops).await.unwrap();
        }
        async fn records(&self) -> Records {
            let all = replica(self.dir()).await.all_task_data().await.unwrap();
            let own = |d: &taskchampion::TaskData| {
                d.iter().map(|(k, v)| (k.clone(), v.clone())).collect()
            };
            all.iter().map(|(uuid, d)| (*uuid, own(d))).collect()
        }
        fn bytes(&self) -> Vec<u8> {
            std::fs::read(self.dir().join(DATABASE)).unwrap()
        }
        fn files(&self) -> Vec<String> {
            let mut names: Vec<String> = std::fs::read_dir(self.dir())
                .unwrap()
                .map(|e| e.unwrap().file_name().into_string().unwrap())
                .collect();
            names.sort();
            names
        }
        async fn begin(&self) -> Result<Repair> {
            Repair::begin(self.dir(), TZ).await
        }
        async fn need(&self, cfg: &SyncConfig) -> Need {
            self.begin().await.unwrap().need(cfg).await.unwrap()
        }
        async fn repair(&self, cfg: &SyncConfig) -> SyncOutcome {
            let before = self.bytes();
            let mut r = self.begin().await.unwrap();
            let out = r.send(cfg).await.unwrap();
            sync_into(&r.new_database().unwrap(), cfg).await;
            let old = r.finish().await.unwrap();
            assert_eq!(std::fs::read(&old).unwrap(), before, "the old one is kept");
            let old = old.file_name().unwrap().to_str().unwrap().to_string();
            assert_eq!(self.files(), [DATABASE.to_string(), old]);
            assert_eq!(self.need(cfg).await, Need::Nothing);
            out
        }
    }

    async fn replica(dir: &Path) -> Replica<SqliteStorage> {
        let storage = SqliteStorage::new(dir, AccessMode::ReadWrite, true).await;
        Replica::new(storage.unwrap())
    }

    async fn sync_into(dir: &Path, cfg: &SyncConfig) {
        let mut server = crate::sync::connect(cfg).await.unwrap();
        let mut r = replica(dir).await;
        r.sync(&mut server, false).await.unwrap();
    }

    async fn changes<S: taskchampion::storage::Storage>(
        r: &mut Replica<S>,
        uuid: Uuid,
        at: DateTime<Utc>,
        properties: &[(&str, Option<&str>)],
    ) -> Vec<Operation> {
        let mut had: HashMap<String, String> = HashMap::new();
        let mut ops = Vec::new();
        match r.get_task_data(uuid).await.unwrap() {
            Some(d) => had.extend(d.iter().map(|(k, v)| (k.clone(), v.clone()))),
            None => ops.push(Operation::Create { uuid }),
        }
        let modified = at.timestamp().to_string();
        let all = properties.iter().copied();
        for (k, v) in all.chain([("modified", Some(modified.as_str()))]) {
            ops.push(Operation::Update {
                uuid,
                property: k.into(),
                old_value: had.get(k).cloned(),
                value: v.map(String::from),
                timestamp: at,
            });
        }
        ops
    }

    /// A Velvet device.
    struct Velvet(Store<InMemoryStorage>);

    impl Velvet {
        async fn new(cfg: &SyncConfig) -> Velvet {
            let mut s = Store::open_bare(InMemoryStorage::new(), TZ).await.unwrap();
            s.sync(cfg).await.unwrap();
            while s.can_read_earlier() {
                s.read_earlier(100).await;
            }
            Velvet(s)
        }
        async fn set(
            &mut self,
            uuid: Uuid,
            at: DateTime<Utc>,
            properties: &[(&str, Option<&str>)],
        ) {
            let had = self.0.export_all().await.unwrap();
            let mut like = Replica::new(InMemoryStorage::new());
            let mut ops = Vec::new();
            for (uuid, map) in had {
                ops.push(Operation::Create { uuid });
                ops.extend(map.into_iter().map(|(property, v)| Operation::Update {
                    uuid,
                    property,
                    old_value: None,
                    value: Some(v),
                    timestamp: at,
                }));
            }
            like.commit_operations(ops).await.unwrap();
            let ops = changes(&mut like, uuid, at, properties).await;
            self.0.commit_as_is(ops).await.unwrap();
        }
        async fn sync(&mut self, cfg: &SyncConfig) {
            self.0.sync_own(cfg).await.unwrap();
        }
        async fn records(&mut self) -> Records {
            let all = self.0.export_all().await.unwrap();
            all.into_iter()
                .map(|(uuid, map)| (uuid, map.into_iter().collect()))
                .collect()
        }
    }

    /// Seconds after a time an hour ago.
    fn at(seconds: i64) -> DateTime<Utc> {
        Utc::now() - TimeDelta::hours(1) + TimeDelta::seconds(seconds)
    }

    fn task(title: &str) -> [(&str, Option<&str>); 2] {
        [("description", Some(title)), ("status", Some("pending"))]
    }

    /// An account with `n` tasks in the backup, synced by both.
    async fn start(n: usize) -> Option<(VelvetServer, SyncConfig, Tw, Velvet, Vec<Uuid>)> {
        let srv = spawn_velvet_server()?;
        let cfg = Account::new(&srv).await.config(false);
        let tw = Tw::new();
        let ids: Vec<Uuid> = (0..n).map(|_| Uuid::new_v4()).collect();
        for id in &ids {
            tw.set(*id, at(0), &task("old")).await;
        }
        tw.sync(&cfg).await;
        let velvet = Velvet::new(&cfg).await;
        Some((srv, cfg, tw, velvet, ids))
    }

    #[tokio::test]
    async fn after_a_restore_both_sides_keep_their_later_changes() {
        let Some((mut srv, cfg, tw, mut velvet, ids)) = start(6).await else {
            return;
        };
        let backup = srv.backup();
        let [here, there, del_here, del_there, purged, untimely] = ids[..] else {
            unreachable!()
        };
        // Synced by both, and lost with the server.
        let lost = Uuid::new_v4();
        tw.set(lost, at(10), &task("lost")).await;
        tw.set(untimely, at(10), &[("description", Some("tw, earlier"))])
            .await;
        tw.set(untimely, at(40), &[("zzz", Some("an attribute"))])
            .await;
        tw.sync(&cfg).await;
        velvet.sync(&cfg).await;
        srv.restore(&backup);

        // Not sent yet, on either side.
        tw.set(here, at(30), &[("description", Some("tw, later"))])
            .await;
        velvet
            .set(here, at(20), &[("description", Some("velvet, earlier"))])
            .await;
        tw.set(there, at(20), &[("description", Some("tw, earlier"))])
            .await;
        velvet
            .set(there, at(30), &[("description", Some("velvet, later"))])
            .await;
        // Later than the title from Taskwarrior, but not than its last change.
        velvet
            .set(
                untimely,
                at(25),
                &[("description", Some("velvet, in between"))],
            )
            .await;
        tw.set(del_here, at(30), &[("status", Some("deleted"))])
            .await;
        velvet
            .set(del_here, at(20), &[("description", Some("edited"))])
            .await;
        velvet
            .set(del_there, at(30), &[("status", Some("deleted"))])
            .await;
        tw.set(del_there, at(20), &[("description", Some("edited"))])
            .await;
        tw.purge(purged).await;
        let template = Uuid::new_v4();
        let recurring = [
            ("description", Some("template")),
            ("status", Some("recurring")),
            ("recur", Some("weekly")),
            ("mask", Some("-+")),
            ("wait", Some("4000000000")),
        ];
        tw.set(template, at(20), &recurring).await;

        velvet.sync(&cfg).await;
        assert_eq!(tw.need(&cfg).await, Need::Repair);
        let out = tw.repair(&cfg).await;
        assert!(out.sent);
        assert!(out.left_out > 0, "{out:?}");
        velvet.sync(&cfg).await;

        let now = tw.records().await;
        assert_eq!(now, velvet.records().await);
        let has = |uuid: Uuid, k: &str| now[&uuid].get(k).cloned().unwrap_or_default();
        assert_eq!(has(lost, "description"), "lost");
        assert_eq!(has(here, "description"), "tw, later");
        assert_eq!(has(there, "description"), "velvet, later");
        assert_eq!(has(untimely, "description"), "velvet, in between");
        assert_eq!(has(untimely, "zzz"), "an attribute");
        assert_eq!(has(del_here, "status"), "deleted");
        assert_eq!(has(del_there, "status"), "deleted");
        assert!(!now.contains_key(&purged));
        for (k, v) in recurring {
            assert_eq!(has(template, k), v.unwrap());
        }
    }

    #[tokio::test]
    async fn an_emptied_account_that_velvet_filled() {
        let Some((mut srv, cfg, tw, mut velvet, ids)) = start(2).await else {
            return;
        };
        srv.restore(&[]);
        tw.set(ids[0], at(10), &[("description", Some("new"))])
            .await;
        velvet.sync(&cfg).await;
        assert_eq!(tw.need(&cfg).await, Need::Repair);
        tw.repair(&cfg).await;
        velvet.sync(&cfg).await;
        let now = tw.records().await;
        assert_eq!(now, velvet.records().await);
        assert_eq!(now[&ids[0]]["description"], "new");
        assert!(now.contains_key(&ids[1]));
    }

    #[tokio::test]
    async fn only_taskwarrior_has_the_tasks() {
        let Some((mut srv, cfg, tw, _velvet, ids)) = start(2).await else {
            return;
        };
        srv.restore(&[]);
        let before = tw.records().await;
        assert_eq!(tw.need(&cfg).await, Need::OtherTasks);
        tw.repair(&cfg).await;
        assert_eq!(tw.records().await, before);
        assert!(before.contains_key(&ids[0]));
    }

    #[tokio::test]
    async fn when_no_repair_is_needed() {
        let Some((srv, cfg, tw, _velvet, _)) = start(1).await else {
            return;
        };
        let bytes = tw.bytes();
        assert_eq!(tw.need(&cfg).await, Need::Nothing);

        // Another account: nothing is sent or changed.
        let other = Account::new(&srv).await.config(false);
        assert_eq!(tw.need(&other).await, Need::OtherTasks);
        assert_eq!(tw.bytes(), bytes);
        assert_eq!(tw.files(), [DATABASE]);
        let mut there = Velvet::new(&other).await;
        assert!(there.records().await.is_empty());

        let never = Tw::new();
        never.set(Uuid::new_v4(), at(0), &task("new")).await;
        assert_eq!(never.need(&cfg).await, Need::NeverSynced);

        let none = Tw::new();
        let e = none.begin().await.err().unwrap().to_string();
        assert!(e.contains("has no tasks in"), "{e}");
        assert!(none.files().is_empty());
    }

    #[tokio::test]
    async fn stopped_after_any_step_it_can_be_done_again() {
        let Some((mut srv, cfg, tw, mut velvet, _)) = start(1).await else {
            return;
        };
        srv.restore(&[]);
        let unsent = Uuid::new_v4();
        tw.set(unsent, at(10), &task("unsent")).await;
        velvet.sync(&cfg).await;
        let bytes = tw.bytes();
        for step in 0..5 {
            let mut r = tw.begin().await.unwrap();
            if step > 0 {
                r.need(&cfg).await.unwrap();
            }
            if step > 1 {
                r.send(&cfg).await.unwrap();
            }
            if step > 2 {
                let new = r.new_database().unwrap();
                if step == 4 {
                    // Taskwarrior got nothing.
                    replica(&new).await;
                    let e = r.finish().await.unwrap_err().to_string();
                    assert!(e.contains("didn't get all tasks"), "{e}");
                }
            }
            assert_eq!(tw.bytes(), bytes, "step {step}");
        }
        assert_eq!(tw.files(), [DATABASE]);

        // Killed, nothing is tidied up. Here in between the two renames.
        let kept = tw.dir().join(format!("{KEPT}20260101-000000"));
        std::fs::rename(tw.dir().join(DATABASE), &kept).unwrap();
        let e = tw.begin().await.err().unwrap().to_string();
        assert!(e.contains("has no tasks in"), "not of a repair: {e}");
        std::fs::create_dir(tw.dir().join(format!("{WORK}1"))).unwrap();
        assert_eq!(tw.need(&cfg).await, Need::Repair);
        assert_eq!(tw.bytes(), bytes);
        assert_eq!(tw.files(), [DATABASE]);
        // Any command of Taskwarrior makes an empty database then.
        std::fs::rename(tw.dir().join(DATABASE), &kept).unwrap();
        std::fs::create_dir(tw.dir().join(format!("{WORK}1"))).unwrap();
        drop(replica(tw.dir()).await);
        assert_eq!(tw.need(&cfg).await, Need::Repair);
        assert_eq!(tw.bytes(), bytes);
        assert_eq!(tw.files(), [DATABASE]);

        tw.repair(&cfg).await;
        assert_eq!(tw.records().await[&unsent]["description"], "unsent");
        velvet.sync(&cfg).await;
        assert_eq!(tw.records().await, velvet.records().await);
    }

    #[tokio::test]
    async fn taskwarrior_in_use_or_changed_meanwhile() {
        let Some((mut srv, cfg, tw, mut velvet, ids)) = start(1).await else {
            return;
        };
        srv.restore(&[]);
        velvet.sync(&cfg).await;
        let running = replica(tw.dir()).await;
        let e = tw.begin().await.err().unwrap();
        assert_eq!(e.to_string(), IN_USE);
        drop(running);

        let ready = async || {
            let mut r = tw.begin().await.unwrap();
            r.send(&cfg).await.unwrap();
            sync_into(&r.new_database().unwrap(), &cfg).await;
            r
        };
        let r = ready().await;
        let running = replica(tw.dir()).await;
        assert_eq!(r.finish().await.unwrap_err().to_string(), IN_USE);
        drop(running);

        let r = ready().await;
        tw.set(ids[0], at(50), &[("description", Some("meanwhile"))])
            .await;
        assert_eq!(r.finish().await.unwrap_err().to_string(), CHANGED);
        assert_eq!(tw.files(), [DATABASE]);
        tw.repair(&cfg).await;
        assert_eq!(tw.records().await[&ids[0]]["description"], "meanwhile");
    }
}
