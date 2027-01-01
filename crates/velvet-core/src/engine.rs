//! The engine actor: one owner task holds the [`Store`], handles commands and
//! syncs strictly in arrival order, and publishes immutable [`Index`]
//! snapshots that readers clone without ever waiting on the owner.

use crate::error::{Result, VelvetError};
use crate::export::Restored;
use crate::import::{ImportOptions, ImportSource, ImportSummary};
use crate::index::Index;
use crate::join::{JoinCheck, JoinMode, RemoteSummary};
use crate::model::{ImportReport, ListKey, MoveTo, NewTask, SortMode, TaskId, TaskPatch};
use crate::store::journal::Slot as Journal;
use crate::store::{Store, has_data};
use crate::sync::{SyncConfig, SyncOutcome};
use crate::tw_json::TwImportPreview;
use chrono::{DateTime, Utc};
use chrono_tz::Tz;
use futures::channel::{mpsc, oneshot};
use std::future::Future;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use taskchampion::storage::Storage;
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum Command {
    CreateList {
        name: String,
    },
    RenameList {
        list: ListKey,
        name: String,
    },
    DeleteList {
        list: ListKey,
    },
    MoveList {
        list: ListKey,
        to_index: usize,
    },
    SetListSort {
        list: ListKey,
        sort: SortMode,
    },
    /// Renames a tag on every open and completed task: `Count` says how many.
    /// If the new name is a tag already, this is `DuplicateTagName` unless
    /// `merge` is set.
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
        sort: SortMode,
    },
    AddTask(NewTask),
    UpdateTask {
        id: TaskId,
        patch: TaskPatch,
    },
    MoveTask {
        id: TaskId,
        to: MoveTo,
    },
    Complete {
        id: TaskId,
    },
    /// [`Command::Complete`] from a reminder, which names the occurrence it was
    /// for: nothing happens once the task has moved on from that day.
    CompleteReminded {
        id: TaskId,
        fire_at: DateTime<Utc>,
    },
    Uncomplete {
        id: TaskId,
    },
    DeleteTask {
        id: TaskId,
    },
    DeleteCompleted {
        list: ListKey,
    },
    Undo,
    ImportGoogle {
        json: String,
    },
    ExportJson,
    /// Every live task in `task export` format.
    ExportTaskwarrior,
    /// What importing this Taskwarrior export would add.
    PreviewTaskwarriorImport {
        json: String,
    },
    ImportTaskwarrior {
        json: String,
    },
    /// What [`Command::ImportTasks`] would do.
    PreviewImport {
        source: ImportSource,
        data: String,
        options: ImportOptions,
    },
    /// Adds the tasks from another app that aren't here yet.
    ImportTasks {
        source: ImportSource,
        data: String,
        options: ImportOptions,
    },
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum CommandOutput {
    Done,
    List(ListKey),
    Task(TaskId),
    Successor(Option<TaskId>),
    Count(usize),
    Undone(bool),
    Import(ImportReport),
    Export(String),
    TwPreview(TwImportPreview),
    Imported(ImportSummary),
}

/// The [`VelvetError::InvalidInput`] message of a join that needs a mode:
/// both sides have data and none was given ([`Engine::check_join`] says
/// `ask`).
pub const CHOOSE_JOIN: &str = "choose how to join";

/// Whether `e` is the [`CHOOSE_JOIN`] refusal.
pub fn is_choose_join(e: &VelvetError) -> bool {
    matches!(e, VelvetError::InvalidInput(m) if m == CHOOSE_JOIN)
}

#[derive(Debug, Clone)]
pub struct EngineConfig {
    pub tz: Tz,
}

impl EngineConfig {
    /// The system time zone, or UTC when it cannot be determined.
    pub fn local() -> EngineConfig {
        let tz = iana_time_zone::get_timezone()
            .ok()
            .and_then(|name| name.parse::<Tz>().ok())
            .unwrap_or(chrono_tz::UTC);
        EngineConfig { tz }
    }
}

enum Msg {
    Exec(Command, oneshot::Sender<Result<CommandOutput>>),
    /// An add with the caller's id (see [`Engine::add_task_as`]).
    AddAs(TaskId, NewTask, oneshot::Sender<Result<TaskId>>),
    /// With `true`, of the account last synced with ([`Engine::sync_own`]).
    Sync(SyncConfig, bool, oneshot::Sender<Result<SyncOutcome>>),
    SetTz(Tz, oneshot::Sender<Result<()>>),
    /// [`Engine::clear`].
    Clear(oneshot::Sender<Result<()>>),
    /// [`Engine::restore_backup`].
    Restore(String, oneshot::Sender<Result<Restored>>),
    /// [`Engine::upload_to_server`].
    Upload(SyncConfig, oneshot::Sender<Result<SyncOutcome>>),
    /// Probes the key and counts both sides (see [`Engine::check_join`]).
    CheckJoin(SyncConfig, Option<Uuid>, oneshot::Sender<Result<JoinCheck>>),
    /// The whole join, run in the owner so no command interleaves.
    Join {
        cfg: SyncConfig,
        last: Option<Uuid>,
        mode: Option<JoinMode>,
        /// Test hook: fail with an error at the named step (always `None`
        /// outside tests).
        fail: Option<&'static str>,
        reply: oneshot::Sender<Result<SyncOutcome>>,
    },
    /// [`Engine::knows_account`].
    Knows(Uuid, Option<Uuid>, oneshot::Sender<Result<bool>>),
    /// [`Engine::everything`].
    Everything(oneshot::Sender<Result<taskchampion::Operations>>),
    /// [`Engine::finish_reading`].
    #[cfg(feature = "native")]
    FinishReading(std::time::Duration, oneshot::Sender<()>),
    #[cfg(all(test, feature = "native"))]
    LocalOps(oneshot::Sender<Result<usize>>),
}

struct Shared {
    snapshot: RwLock<Arc<Index>>,
    revision: AtomicU64,
    subscribers: Mutex<Vec<mpsc::UnboundedSender<u64>>>,
    #[cfg(all(test, feature = "native"))]
    thread: Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl Shared {
    fn new(index: Arc<Index>) -> Shared {
        Shared {
            snapshot: RwLock::new(index),
            revision: AtomicU64::new(0),
            subscribers: Mutex::new(Vec::new()),
            #[cfg(all(test, feature = "native"))]
            thread: Mutex::new(None),
        }
    }

    /// Replaces the snapshot, bumps the revision and tells subscribers.
    fn publish(&self, index: Arc<Index>) {
        *self.snapshot.write().unwrap_or_else(|e| e.into_inner()) = index;
        let rev = self.revision.fetch_add(1, Ordering::SeqCst) + 1;
        self.subscribers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|s| s.unbounded_send(rev).is_ok());
    }
}

/// Cheap, cloneable handle to the engine.
#[derive(Clone)]
pub struct Engine {
    tx: mpsc::UnboundedSender<Msg>,
    shared: Arc<Shared>,
}

fn stopped() -> VelvetError {
    VelvetError::Storage("engine stopped".into())
}

impl Engine {
    /// The current snapshot. Never waits for the owner.
    pub fn snapshot(&self) -> Arc<Index> {
        self.shared
            .snapshot
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Number of snapshots published since the engine opened.
    pub fn revision(&self) -> u64 {
        self.shared.revision.load(Ordering::SeqCst)
    }

    /// Receives the new revision after every published snapshot.
    pub fn subscribe(&self) -> mpsc::UnboundedReceiver<u64> {
        let (tx, rx) = mpsc::unbounded();
        self.shared
            .subscribers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(tx);
        rx
    }

    pub async fn exec(&self, cmd: Command) -> Result<CommandOutput> {
        let (tx, rx) = oneshot::channel();
        self.tx
            .unbounded_send(Msg::Exec(cmd, tx))
            .map_err(|_| stopped())?;
        rx.await.map_err(|_| stopped())?
    }

    /// Brings back an [`Command::ExportJson`] backup, into a device that holds
    /// no tasks or lists and never synced. Anything else is `InvalidInput`,
    /// with nothing changed.
    pub async fn restore_backup(&self, json: String) -> Result<Restored> {
        let (tx, rx) = oneshot::channel();
        self.tx
            .unbounded_send(Msg::Restore(json, tx))
            .map_err(|_| stopped())?;
        rx.await.map_err(|_| stopped())?
    }

    /// [`Command::AddTask`] with the caller's id: repeating it adds nothing.
    pub async fn add_task_as(&self, id: TaskId, t: NewTask) -> Result<TaskId> {
        let (tx, rx) = oneshot::channel();
        self.tx
            .unbounded_send(Msg::AddAs(id, t, tx))
            .map_err(|_| stopped())?;
        rx.await.map_err(|_| stopped())?
    }

    /// Refuses a server that doesn't know what this device last synced
    /// (`HistoryMismatch`, or `UnknownAccount` when the account has nothing).
    pub async fn sync(&self, cfg: SyncConfig) -> Result<SyncOutcome> {
        self.sync_as(cfg, false).await
    }

    /// Syncs with the account this device last synced with: the caller has
    /// checked that the client id is the same. If its server lost tasks or
    /// changes (it was restored from a backup, or emptied), nothing is asked:
    /// this device puts back what it has, and later changes win
    /// ([`SyncOutcome::put_back`]).
    pub async fn sync_own(&self, cfg: SyncConfig) -> Result<SyncOutcome> {
        self.sync_as(cfg, true).await
    }

    /// [`Store::everything`], to put the account back ([`crate::rotation`]).
    pub(crate) async fn everything(&self) -> Result<taskchampion::Operations> {
        let (tx, rx) = oneshot::channel();
        self.tx
            .unbounded_send(Msg::Everything(tx))
            .map_err(|_| stopped())?;
        rx.await.map_err(|_| stopped())?
    }

    /// Whether this device's tasks are `client_id`'s, now or before the
    /// account's key was replaced. A server that has the account under an
    /// earlier one was restored from a backup: see
    /// [`crate::rotation::put_back`]. `last`: the client id of the account the
    /// replica last synced with, if any.
    pub async fn knows_account(&self, client_id: Uuid, last: Option<Uuid>) -> Result<bool> {
        let (tx, rx) = oneshot::channel();
        self.tx
            .unbounded_send(Msg::Knows(client_id, last, tx))
            .map_err(|_| stopped())?;
        rx.await.map_err(|_| stopped())?
    }

    /// After a sync the engine reads the versions its journal lacks
    /// ([`Store::read_earlier`]) whenever it has nothing else to do. A process
    /// that is about to end gives it up to `limit` for that.
    #[cfg(feature = "native")]
    pub async fn finish_reading(&self, limit: std::time::Duration) {
        let (tx, rx) = oneshot::channel();
        if self
            .tx
            .unbounded_send(Msg::FinishReading(limit, tx))
            .is_ok()
        {
            let _ = rx.await;
        }
    }

    async fn sync_as(&self, cfg: SyncConfig, own: bool) -> Result<SyncOutcome> {
        let (tx, rx) = oneshot::channel();
        self.tx
            .unbounded_send(Msg::Sync(cfg, own, tx))
            .map_err(|_| stopped())?;
        rx.await.map_err(|_| stopped())?
    }

    /// Fills `cfg`'s account, which has no tasks, with all that this device has,
    /// deleted tasks included, with the times of their changes. If that fails,
    /// this device is as it was before: it can still sync its old account, and
    /// this or [`Engine::join`] goes on where it stopped, also after a restart.
    ///
    /// Nothing is ever merged into tasks from elsewhere: "has data" is
    /// `InvalidInput` ("this server already has data for your account; use join
    /// instead"), unless this device put it there in a try before. Unreachable
    /// is `SyncUnreachable`, refused is `SyncRejected`, and anything else
    /// `InvalidInput("not a sync server")`.
    pub async fn upload_to_server(&self, cfg: SyncConfig) -> Result<SyncOutcome> {
        let (tx, rx) = oneshot::channel();
        self.tx
            .unbounded_send(Msg::Upload(cfg, tx))
            .map_err(|_| stopped())?;
        rx.await.map_err(|_| stopped())?
    }

    /// Switches the time zone. Republishes only if it differs from the current one.
    pub async fn set_tz(&self, tz: Tz) -> Result<()> {
        let (tx, rx) = oneshot::channel();
        self.tx
            .unbounded_send(Msg::SetTz(tz, tx))
            .map_err(|_| stopped())?;
        rx.await.map_err(|_| stopped())?
    }

    /// Deletes the stored data and starts over empty, keeping the time zone: this
    /// device holds nothing afterwards, unsynced changes included. If the data
    /// can't be deleted, the old store stays open and the error is returned.
    /// Always publishes when it succeeds.
    pub async fn clear(&self) -> Result<()> {
        let (tx, rx) = oneshot::channel();
        self.tx
            .unbounded_send(Msg::Clear(tx))
            .map_err(|_| stopped())?;
        rx.await.map_err(|_| stopped())?
    }

    /// Whether joining `cfg` needs a question. Probes the server (nothing is
    /// uploaded) and counts what is only on this device. `last_client_id` is
    /// the client id of the account the replica last synced with, if any.
    pub async fn check_join(
        &self,
        cfg: SyncConfig,
        last_client_id: Option<Uuid>,
    ) -> Result<JoinCheck> {
        let (tx, rx) = oneshot::channel();
        self.tx
            .unbounded_send(Msg::CheckJoin(cfg, last_client_id, tx))
            .map_err(|_| stopped())?;
        rx.await.map_err(|_| stopped())?
    }

    /// Joins the sync key and syncs, in one step that no other command can
    /// interleave with. `mode` may be `None` only when [`Engine::check_join`]
    /// would say `ask == false` (else `InvalidInput(CHOOSE_JOIN)`);
    /// when no question is needed it is ignored, except that `KeepRemote`
    /// always discards this device's data. On a retry pass the same
    /// `mode` and `last_client_id` as the first call. The caller stores
    /// `last_client_id` (this key's client id) after this succeeds; the core
    /// keeps nothing. After a failure this device still has its data, its
    /// unsynced changes and its old account, and repeating the join converges.
    ///
    /// With `last_client_id == Some(cfg.client_id)` (the same account) and no
    /// `mode` this is a plain sync. With a mode, for a server whose history
    /// isn't this replica's ([`VelvetError::HistoryMismatch`]), the mode runs
    /// as it would for another account.
    ///
    /// An account without tasks is filled with this device's, as
    /// [`Engine::upload_to_server`] does it, which also goes on with an
    /// upload that stopped.
    ///
    /// `JoinMode::Rejoin` goes on with the same account after its history was
    /// replaced (a new key, or a move to another server: `HistoryMismatch`):
    /// [`Engine::sync_own`]. Neither side loses anything: what is missing there
    /// and wasn't deleted is put back. Refused before anything changes: an
    /// account with other tasks and none of those this device synced
    /// (`HistoryMismatch` with [`crate::join::OTHER_TASKS`]), unless it is known
    /// to be the same.
    pub async fn join(
        &self,
        cfg: SyncConfig,
        last_client_id: Option<Uuid>,
        mode: Option<JoinMode>,
    ) -> Result<SyncOutcome> {
        self.join_inner(cfg, last_client_id, mode, None).await
    }

    /// [`Engine::join`] with `JoinMode::Rejoin`. `put_back` counts the changes
    /// of this device that were added.
    pub async fn rejoin(&self, cfg: SyncConfig) -> Result<SyncOutcome> {
        self.join(cfg, None, Some(JoinMode::Rejoin)).await
    }

    async fn join_inner(
        &self,
        cfg: SyncConfig,
        last: Option<Uuid>,
        mode: Option<JoinMode>,
        fail: Option<&'static str>,
    ) -> Result<SyncOutcome> {
        let (tx, rx) = oneshot::channel();
        self.tx
            .unbounded_send(Msg::Join {
                cfg,
                last,
                mode,
                fail,
                reply: tx,
            })
            .map_err(|_| stopped())?;
        rx.await.map_err(|_| stopped())?
    }

    /// [`Engine::join`] that fails at the named step (tests).
    #[cfg(all(test, feature = "native"))]
    pub(crate) async fn join_failing_at(
        &self,
        cfg: SyncConfig,
        last: Option<Uuid>,
        mode: Option<JoinMode>,
        at: &'static str,
    ) -> Result<SyncOutcome> {
        self.join_inner(cfg, last, mode, Some(at)).await
    }

    /// Engine over fresh in-memory storage (tests, previews).
    pub async fn open_in_memory(cfg: EngineConfig) -> Result<Engine> {
        Self::start(
            cfg.tz,
            || async { Ok(taskchampion::storage::inmemory::InMemoryStorage::new()) },
            // Memory is replaced by the factory alone.
            || async { Ok(()) },
            Journal::Memory,
        )
        .await
    }

    /// Engine over SQLite storage in `dir`, owned by a dedicated thread.
    #[cfg(feature = "native")]
    pub async fn open_sqlite(dir: std::path::PathBuf, cfg: EngineConfig) -> Result<Engine> {
        let clear_dir = dir.clone();
        let journal = Journal::File(dir.join(JOURNAL_FILE));
        recover_sqlite_backups(&dir);
        Self::start(
            cfg.tz,
            move || {
                let dir = dir.clone();
                async move {
                    std::fs::create_dir_all(&dir).map_err(|e| {
                        VelvetError::Storage(format!("cannot create {}: {e}", dir.display()))
                    })?;
                    Ok(taskchampion::SqliteStorage::new(
                        dir,
                        taskchampion::storage::AccessMode::ReadWrite,
                        true,
                    )
                    .await?)
                }
            },
            move || delete_sqlite(clear_dir.clone()),
            journal,
        )
        .await
    }

    /// Engine over IndexedDB storage, owned by a local task.
    #[cfg(target_arch = "wasm32")]
    pub async fn open_indexeddb(db_name: &str, cfg: EngineConfig) -> Result<Engine> {
        let name = db_name.to_string();
        let clear_name = name.clone();
        let journal = Journal::Idb(format!("{name}-sync-journal"));
        idb_wipe::recover(&name).await?;
        Self::start(
            cfg.tz,
            move || {
                let name = name.clone();
                async move { Ok(taskchampion::IndexedDbStorage::new(name).await?) }
            },
            move || {
                let name = clear_name.clone();
                async move { idb_wipe::clear(&name).await }
            },
            journal,
        )
        .await
    }

    /// Spawns the owner, which creates the storage and store itself (they
    /// need not be `Send`), and waits until opening succeeded or failed.
    ///
    /// `make` opens the storage and is called again after `clear`, which deletes
    /// the stored data while no store is open on it (it does nothing for storage
    /// that `make` creates empty each time), or changes nothing if it fails.
    async fn start<S, F, Fut, C, CFut>(
        tz: Tz,
        make: F,
        clear: C,
        journal: Journal,
    ) -> Result<Engine>
    where
        S: Storage + 'static,
        F: Fn() -> Fut + MaybeSend + 'static,
        Fut: Future<Output = Result<S>> + 'static,
        C: Fn() -> CFut + MaybeSend + 'static,
        CFut: Future<Output = Result<()>> + 'static,
    {
        let (tx, rx) = mpsc::unbounded();
        let (ready_tx, ready_rx) = oneshot::channel::<Result<Arc<Shared>>>();
        #[cfg(target_arch = "wasm32")]
        wasm_bindgen_futures::spawn_local(run_owner(make, clear, journal, tz, rx, ready_tx));
        #[cfg(not(target_arch = "wasm32"))]
        let thread = spawn_thread(move || run_owner(make, clear, journal, tz, rx, ready_tx))?;
        let shared = ready_rx.await.map_err(|_| stopped())??;
        #[cfg(all(test, feature = "native"))]
        {
            *shared.thread.lock().unwrap() = Some(thread);
        }
        #[cfg(all(not(test), not(target_arch = "wasm32")))]
        drop(thread);
        Ok(Engine { tx, shared })
    }

    /// Unsynced local operations in the store.
    #[cfg(all(test, feature = "native"))]
    async fn local_operations_for_test(&self) -> usize {
        let (tx, rx) = oneshot::channel();
        self.tx.unbounded_send(Msg::LocalOps(tx)).unwrap();
        rx.await.unwrap().unwrap()
    }

    #[cfg(test)]
    fn from_parts_for_test(tx: mpsc::UnboundedSender<Msg>) -> Engine {
        Engine {
            tx,
            shared: Arc::new(Shared::new(Arc::new(Index::from_records(
                [],
                chrono_tz::UTC,
            )))),
        }
    }

    #[cfg(all(test, feature = "native"))]
    fn take_thread_for_test(&self) -> Option<std::thread::JoinHandle<()>> {
        self.shared.thread.lock().unwrap().take()
    }
}

/// `Send` on native (the owner runs on its own thread), nothing on wasm.
#[cfg(not(target_arch = "wasm32"))]
trait MaybeSend: Send {}
#[cfg(not(target_arch = "wasm32"))]
impl<T: Send> MaybeSend for T {}
#[cfg(target_arch = "wasm32")]
trait MaybeSend {}
#[cfg(target_arch = "wasm32")]
impl<T> MaybeSend for T {}

/// Runs the owner on a new thread. The future is built on that thread, so
/// it may hold non-`Send` state such as the store.
#[cfg(not(target_arch = "wasm32"))]
fn spawn_thread<Fut: Future<Output = ()>>(
    body: impl FnOnce() -> Fut + Send + 'static,
) -> Result<std::thread::JoinHandle<()>> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| VelvetError::Storage(format!("cannot start runtime: {e}")))?;
    std::thread::Builder::new()
        .name("velvet-engine".into())
        .spawn(move || rt.block_on(body()))
        .map_err(|e| VelvetError::Storage(format!("cannot start engine thread: {e}")))
}

/// Opens the store, reports the outcome, then serves messages.
async fn run_owner<S, F, Fut, C, CFut>(
    make: F,
    clear: C,
    journal: Journal,
    tz: Tz,
    rx: mpsc::UnboundedReceiver<Msg>,
    ready_tx: oneshot::Sender<Result<Arc<Shared>>>,
) where
    S: Storage,
    F: Fn() -> Fut,
    Fut: Future<Output = Result<S>>,
    C: Fn() -> CFut,
    CFut: Future<Output = Result<()>>,
{
    let store = match make().await {
        Ok(storage) => Store::open_readable(storage, tz).await,
        Err(e) => Err(e),
    };
    match store {
        Ok(mut store) => {
            store.keep_journal(journal).await;
            let shared = Arc::new(Shared::new(store.index_arc()));
            let _ = ready_tx.send(Ok(shared.clone()));
            owner_loop(store, rx, shared, &make, &clear).await;
        }
        Err(e) => {
            let _ = ready_tx.send(Err(e));
        }
    }
}

/// Handles messages in arrival order until every `Engine` handle is gone.
async fn owner_loop<S, F, Fut, C, CFut>(
    mut store: Store<S>,
    rx: mpsc::UnboundedReceiver<Msg>,
    shared: Arc<Shared>,
    make: &F,
    clear: &C,
) where
    S: Storage,
    F: Fn() -> Fut,
    Fut: Future<Output = Result<S>>,
    C: Fn() -> CFut,
    CFut: Future<Output = Result<()>>,
{
    use futures::{FutureExt, StreamExt};
    let mut rx = rx.peekable();
    // Publish only when the index really differs from the last published one,
    // so a no-op command costs subscribers nothing. `force` publishes anyway.
    let mut published = store.index_arc();
    let mut publish = |store: &Store<S>, force: bool| {
        let now = store.index_arc();
        if force || (!Arc::ptr_eq(&now, &published) && *now != *published) {
            published = now.clone();
            shared.publish(now);
        }
    };
    loop {
        // One version at a time, so that a command never waits for more.
        while store.can_read_earlier()
            && std::pin::Pin::new(&mut rx).peek().now_or_never().is_none()
        {
            store.read_earlier(1).await;
        }
        let Some(msg) = rx.next().await else {
            store.save_journal().await;
            return;
        };
        match msg {
            // Data from a newer Velvet is read, never synced.
            Msg::Sync(_, _, reply) | Msg::Upload(_, reply) if store.needs_update() => {
                let _ = reply.send(Err(VelvetError::UpdateRequired));
            }
            Msg::Join { reply, .. } if store.needs_update() => {
                let _ = reply.send(Err(VelvetError::UpdateRequired));
            }
            Msg::AddAs(_, _, reply) if store.needs_update() => {
                let _ = reply.send(Err(VelvetError::UpdateRequired));
            }
            Msg::AddAs(id, t, reply) => {
                let out = store.add_task_as(id, t).await;
                publish(&store, false);
                let _ = reply.send(out);
            }
            Msg::Exec(cmd, reply) => {
                let out = run_command(&mut store, cmd).await;
                publish(&store, false);
                let _ = reply.send(out);
            }
            Msg::Restore(json, reply) => {
                let out = store.restore_backup(&json).await;
                publish(&store, false);
                let _ = reply.send(out);
            }
            Msg::Sync(cfg, own, reply) => {
                let out = match own {
                    true => store.sync_own(&cfg).await,
                    false => store.sync(&cfg).await,
                };
                publish(&store, false);
                let _ = reply.send(out);
            }
            Msg::SetTz(tz, reply) => {
                let out = store.set_tz(tz).await;
                publish(&store, false);
                let _ = reply.send(out);
            }
            Msg::Knows(client_id, last, reply) => {
                let known = store.accounts(last).await;
                let _ = reply.send(known.map(|ids| ids.contains(&client_id)));
            }
            Msg::Everything(reply) => {
                let _ = reply.send(store.everything().await);
            }
            #[cfg(feature = "native")]
            Msg::FinishReading(limit, reply) => {
                let started = std::time::Instant::now();
                while store.can_read_earlier() && started.elapsed() < limit {
                    store.read_earlier(1).await;
                }
                store.save_journal().await;
                let _ = reply.send(());
            }
            #[cfg(all(test, feature = "native"))]
            Msg::LocalOps(reply) => {
                let _ = reply.send(store.num_local_operations().await);
            }
            Msg::Upload(cfg, reply) => {
                let out = upload_to(&mut store, &cfg).await;
                store.release_connection();
                publish(&store, false);
                let _ = reply.send(out);
            }
            Msg::CheckJoin(cfg, last, reply) => {
                let out = check_join(&mut store, &cfg, last).await;
                store.release_connection();
                let _ = reply.send(out);
            }
            Msg::Join {
                cfg,
                last,
                mode,
                fail,
                reply,
            } => {
                let out = match mode {
                    Some(JoinMode::Rejoin) => rejoin_store(&mut store, &cfg, last).await,
                    _ => join_store(&mut store, &cfg, last, mode, fail).await,
                };
                store.release_connection();
                publish(&store, false);
                let _ = reply.send(out);
            }
            Msg::Clear(reply) => {
                let (reopened, out) = clear_store(store, make, clear).await;
                match reopened {
                    Some(s) => store = s,
                    None => {
                        // No store could be reopened: stop, so callers see
                        // "engine stopped" rather than a half-working engine.
                        let _ = reply.send(out);
                        return;
                    }
                }
                publish(&store, out.is_ok());
                let _ = reply.send(out);
            }
        }
    }
}

/// Whether `cfg`'s account is the one this replica belongs to: the last one, one
/// it had before its key was replaced, or one that was one of these before its
/// key was replaced.
async fn is_own<S: Storage>(
    store: &mut Store<S>,
    cfg: &SyncConfig,
    last: Option<Uuid>,
    remote: &RemoteSummary,
) -> Result<bool> {
    store.is_own(cfg.client_id, last, &remote.renewed).await
}

async fn check_join<S: Storage>(
    store: &mut Store<S>,
    cfg: &SyncConfig,
    last: Option<Uuid>,
) -> Result<JoinCheck> {
    let remote = store.probe_remote(cfg).await?;
    let (own_has, local_tasks) = store.own_summary(&remote.record_uuids).await?;
    let same_account = is_own(store, cfg, last, &remote).await? || store.began_upload(cfg).await?;
    Ok(JoinCheck {
        ask: !same_account && remote.has_data && own_has,
        same_account,
        remote_tasks: remote.tasks,
        local_tasks,
    })
}

fn inject(fail: Option<&'static str>, at: &str) -> Result<()> {
    match fail {
        Some(f) if f == at => Err(VelvetError::Storage(format!("injected failure at {at}"))),
        _ => Ok(()),
    }
}

/// The join. Probes again, so a retry works from the server's current state.
///
/// Retries: callers pass the same `mode` and `last` again. A mode that is not
/// needed (no question) is ignored, except `KeepRemote`.
async fn join_store<S: Storage>(
    store: &mut Store<S>,
    cfg: &SyncConfig,
    last: Option<Uuid>,
    mode: Option<JoinMode>,
    fail: Option<&'static str>,
) -> Result<SyncOutcome> {
    let before = store.index_arc();
    // Same account: the replica already belongs to it, so this is a sync
    // ([`Engine::sync_own`]),
    // unless a mode is asked for (after `HistoryMismatch`, when the server's
    // history is not this replica's: then the mode runs as for another
    // account).
    if last == Some(cfg.client_id) && mode.is_none() {
        return store.sync_own(cfg).await;
    }
    let remote = store.probe_remote(cfg).await?;
    if mode.is_none() {
        if is_own(store, cfg, last, &remote).await? {
            return store.sync_own(cfg).await;
        }
        if store.began_upload(cfg).await? {
            return store.upload(cfg).await;
        }
    }
    match remote.meta.as_ref().map(|m| m.schema) {
        Some(s) if s > crate::keys::SCHEMA_VERSION => return Err(VelvetError::UpdateRequired),
        // It wouldn't open here.
        Some(2) => return Err(crate::store::schema_2_data()),
        _ => {}
    }
    let own_has = has_data(&store.own_records(&remote.record_uuids).await?);
    let empty = remote.record_uuids.is_empty() && remote.meta.is_none();
    if empty || (own_has && !remote.has_data) {
        let mut out = store.upload(cfg).await?;
        // The account's settings win, as below.
        if let Some(meta) = &remote.meta {
            store.write_meta(meta).await?;
            store.sync(cfg).await?;
            out.changed = *store.index_arc() != *before;
        }
        return Ok(out);
    }
    let changed = |store: &Store<S>| SyncOutcome {
        changed: *store.index_arc() != *before,
        sent: false,
        put_back: 0,
        left_out: 0,
    };
    // The question is only asked when both sides have data; otherwise there
    // is nothing to choose and `mode` is ignored. Except for keep-remote: what
    // is here may be older copies of the server's tasks with unsent edits,
    // which would upload.
    if mode == Some(JoinMode::KeepRemote) && remote.has_data {
        inject(fail, "after_wipe")?;
        return store.take_account(cfg).await;
    }
    if own_has && mode.is_none() {
        return Err(VelvetError::InvalidInput(CHOOSE_JOIN.into()));
    }

    let new = last.is_none() && !store.has_synced().await?;
    // There is nothing here to keep: TaskChampion then starts from the server's
    // snapshot instead of replaying every version, and this device's settings
    // are never sent. Another process (`velvet add`) may be at work.
    if new
        && remote.meta.is_some()
        && store.holds_only_settings().await?
        && store.sync_in_place_of_settings(cfg).await?.is_some()
    {
        return Ok(changed(store));
    }
    inject(fail, "before_sync")?;
    if !new || has_data(&store.all_data().await?) {
        return store.merge_into(cfg).await;
    }
    // Write the account's meta first so its fresh timestamps beat this device's
    // defaults.
    if let Some(meta) = &remote.meta {
        store.write_meta(meta).await?;
    }
    store.sync(cfg).await?;
    Ok(changed(store))
}

/// A join with `JoinMode::Rejoin` (see [`Engine::join`]).
async fn rejoin_store<S: Storage>(
    store: &mut Store<S>,
    cfg: &SyncConfig,
    last: Option<Uuid>,
) -> Result<SyncOutcome> {
    let remote = store.probe_remote(cfg).await?;
    if !is_own(store, cfg, last, &remote).await? {
        if !remote.has_data || store.began_upload(cfg).await? {
            return store.upload(cfg).await;
        }
        // The live tasks this device synced: if the account has none of them,
        // it holds other tasks.
        let ops = store.unsynced_operations().await?;
        let new = ops.iter().filter_map(|op| match op {
            taskchampion::Operation::Create { uuid } => Some(*uuid),
            _ => None,
        });
        let new: std::collections::HashSet<Uuid> = new.collect();
        let tasks = store.index_arc();
        let tasks = tasks.tasks.values();
        let live = tasks.filter(|t| t.status != crate::model::TaskStatus::Deleted);
        let mut synced = live.map(|t| t.id.0).filter(|id| !new.contains(id));
        let first = synced.next();
        if first.is_some_and(|f| {
            let mut all = std::iter::once(f).chain(synced);
            !all.any(|id| remote.record_uuids.contains(&id))
        }) {
            let other = crate::join::OTHER_TASKS;
            return Err(VelvetError::HistoryMismatch(other.into()));
        }
    }
    store.sync_own(cfg).await
}

/// What the syncs of the replica beside it brought and sent (see
/// [`crate::store::journal`]).
#[cfg(feature = "native")]
const JOURNAL_FILE: &str = "sync-journal.jsonl";

/// [`Engine::upload_to_server`].
async fn upload_to<S: Storage>(store: &mut Store<S>, cfg: &SyncConfig) -> Result<SyncOutcome> {
    use crate::sync::{ServerProbe, ServerUrl, probe, upload_refusal};
    match probe(&ServerUrl::parse(&cfg.url)?, cfg.client_id).await? {
        ServerProbe::NoData => {}
        ServerProbe::HasData if store.began_upload(cfg).await? => {}
        other => return Err(upload_refusal(other)),
    }
    store.upload(cfg).await
}

/// [`Engine::clear`]. `None`: nothing could be opened again.
async fn clear_store<S, F, Fut, C, CFut>(
    store: Store<S>,
    make: &F,
    clear: &C,
) -> (Option<Store<S>>, Result<()>)
where
    S: Storage,
    F: Fn() -> Fut,
    Fut: Future<Output = Result<S>>,
    C: Fn() -> CFut,
    CFut: Future<Output = Result<()>>,
{
    let (tz, journal) = (store.tz(), store.journal());
    // An open SQLite handle would block deleting its file.
    drop(store);
    let mut out = clear().await;
    if out.is_ok() {
        out = journal.clear().await;
    }
    let opened = match make().await {
        Ok(storage) => Store::open_readable(storage, tz).await,
        Err(e) => Err(e),
    };
    match opened {
        Ok(mut s) => {
            s.keep_journal(journal).await;
            (Some(s), out)
        }
        Err(e) => (None, out.and(Err(e))),
    }
}

async fn run_command<S: Storage>(store: &mut Store<S>, cmd: Command) -> Result<CommandOutput> {
    use CommandOutput as O;
    // Data from a newer Velvet is read, never changed: only the exports and the
    // import previews work.
    if store.needs_update()
        && !matches!(
            cmd,
            Command::ExportJson
                | Command::ExportTaskwarrior
                | Command::PreviewTaskwarriorImport { .. }
                | Command::PreviewImport { .. }
        )
    {
        return Err(VelvetError::UpdateRequired);
    }
    Ok(match cmd {
        Command::CreateList { name } => O::List(store.create_list(&name).await?),
        Command::RenameList { list, name } => O::List(store.rename_list(&list, &name).await?),
        Command::DeleteList { list } => {
            store.delete_list(&list).await?;
            O::Done
        }
        Command::MoveList { list, to_index } => {
            store.move_list(&list, to_index).await?;
            O::Done
        }
        Command::SetListSort { list, sort } => {
            store.set_list_sort(&list, sort).await?;
            O::Done
        }
        Command::SetStarredSort { sort } => {
            store.set_starred_sort(sort).await?;
            O::Done
        }
        Command::RenameTag { tag, name, merge } => {
            O::Count(store.rename_tag(&tag, &name, merge).await?)
        }
        Command::DeleteTag { tag } => O::Count(store.delete_tag(&tag).await?),
        Command::AddTask(t) => O::Task(store.add_task(t).await?),
        Command::UpdateTask { id, patch } => {
            store.update_task(id, patch).await?;
            O::Done
        }
        Command::MoveTask { id, to } => {
            store.move_task(id, to).await?;
            O::Done
        }
        Command::Complete { id } => O::Successor(store.complete(id).await?),
        Command::CompleteReminded { id, fire_at } => {
            O::Successor(store.complete_reminded(id, fire_at).await?)
        }
        Command::Uncomplete { id } => {
            store.uncomplete(id).await?;
            O::Done
        }
        Command::DeleteTask { id } => {
            store.delete_task(id).await?;
            O::Done
        }
        Command::DeleteCompleted { list } => O::Count(store.delete_completed(&list).await?),
        Command::Undo => O::Undone(store.undo().await?),
        Command::ImportGoogle { json } => O::Import(store.import_google(&json).await?),
        Command::ExportJson => O::Export(store.export_json().await?),
        Command::ExportTaskwarrior => O::Export(store.export_taskwarrior().await?),
        Command::PreviewTaskwarriorImport { json } => {
            O::TwPreview(store.import_taskwarrior(&json, false).await?)
        }
        Command::ImportTaskwarrior { json } => {
            O::TwPreview(store.import_taskwarrior(&json, true).await?)
        }
        Command::PreviewImport {
            source,
            data,
            options,
        } => O::Imported(store.import_tasks(source, &data, options, false).await?),
        Command::ImportTasks {
            source,
            data,
            options,
        } => O::Imported(store.import_tasks(source, &data, options, true).await?),
    })
}

#[cfg(feature = "native")]
const SQLITE_FILES: [&str; 4] = [
    "taskchampion.sqlite3",
    "taskchampion.sqlite3-wal",
    "taskchampion.sqlite3-shm",
    "taskchampion.sqlite3-journal",
];
#[cfg(feature = "native")]
const BACKUP_SUFFIX: &str = ".prio-wipe-bak";

/// Every file [`Engine::open_sqlite`] may keep in its directory: the SQLite
/// database (first) and its auxiliary files, and the sync journal with its
/// temporary file; and what Velvet 0.14 left of a wipe or noted about an upload.
/// For removing a device's data (`velvet logout --remove-data`) without listing
/// them anywhere else.
#[cfg(feature = "native")]
pub fn sqlite_data_files() -> Vec<String> {
    SQLITE_FILES
        .iter()
        .map(|f| f.to_string())
        .chain(SQLITE_FILES.iter().map(|f| format!("{f}{BACKUP_SUFFIX}")))
        .chain([
            WIPE_MARKER.to_string(),
            "upload-pending.json".to_string(),
            "upload-pending.json.tmp".to_string(),
            JOURNAL_FILE.to_string(),
            // Written aside when it is made shorter.
            JOURNAL_FILE.replace("jsonl", "tmp"),
        ])
        .collect()
}

/// Deletes all of them, the database first: while that is there, nothing was
/// deleted. (SQLite ignores and removes a `-wal` without its database.)
#[cfg(feature = "native")]
async fn delete_sqlite(dir: std::path::PathBuf) -> Result<()> {
    let mut out = Ok(());
    for (n, name) in sqlite_data_files().iter().enumerate() {
        let path = dir.join(name);
        if let Err(e) = fs_retry(|| std::fs::remove_file(&path)).await {
            let e = VelvetError::Storage(format!("cannot delete {}: {e}", path.display()));
            if n == 0 {
                return Err(e);
            }
            out = out.and(Err(e));
        }
    }
    out
}

/// Runs `op`, retrying briefly: a dropped store's connection may close a
/// moment later, and Windows refuses to delete an open file.
#[cfg(feature = "native")]
async fn fs_retry(op: impl Fn() -> std::io::Result<()>) -> std::io::Result<()> {
    let mut attempts = 0;
    loop {
        match op() {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) if attempts >= 40 => return Err(e),
            Err(_) => {
                attempts += 1;
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            }
        }
    }
}

// Up to 0.14.0 a join could move the database aside and put it back if it failed.
// What is left of one that was stopped in the middle is settled when it is
// opened. Remove this after 0.15.0: `recover_sqlite_backups`,
// `restore_sqlite_backups`, `BACKUP_SUFFIX`, `WIPE_MARKER` and their tests.

/// Existed while a wipe was in progress and not yet committed. Its removal was
/// the commit point: with the marker present the backups are the original data,
/// without it any `*.prio-wipe-bak` is stale and must never be restored.
#[cfg(feature = "native")]
const WIPE_MARKER: &str = "taskchampion.prio-wipe-pending";

/// Moves the backups back over whatever is there. The wipe renamed the auxiliary
/// files first and the main database last, so:
/// - main backup present: every original file was moved aside, so all files
///   not backed up are new and are discarded, and every backup is restored;
/// - main backup absent: the main database was never moved and is still the
///   original; only the auxiliary backups that exist are put back.
#[cfg(feature = "native")]
fn restore_sqlite_backups(dir: &std::path::Path) -> std::io::Result<()> {
    let backup = |name: &str| dir.join(format!("{name}{BACKUP_SUFFIX}"));
    let remove = |path: &std::path::Path| match std::fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    };
    let all_moved = backup(SQLITE_FILES[0]).exists();
    // Auxiliary files first, main database last.
    for name in SQLITE_FILES.into_iter().rev() {
        let (path, bak) = (dir.join(name), backup(name));
        if bak.exists() {
            remove(&path)?;
            std::fs::rename(&bak, &path)?;
        } else if all_moved {
            remove(&path)?;
        }
    }
    Ok(())
}

/// Settles what a crash during a wipe left behind. With the marker present
/// the wipe never committed, so the backups are the data: they are restored
/// and the marker removed. Without it, any backup is stale (a commit that
/// could not delete it) and is deleted, never restored.
#[cfg(feature = "native")]
fn recover_sqlite_backups(dir: &std::path::Path) {
    let marker = dir.join(WIPE_MARKER);
    if marker.exists() {
        match restore_sqlite_backups(dir) {
            Ok(()) => {
                let _ = std::fs::remove_file(&marker);
            }
            // Keep the marker so the next start tries again.
            Err(e) => eprintln!(
                "velvet: cannot restore wipe backups in {}: {e}",
                dir.display()
            ),
        }
        return;
    }
    for name in SQLITE_FILES {
        let bak = dir.join(format!("{name}{BACKUP_SUFFIX}"));
        if bak.exists() {
            eprintln!("velvet: removing stale wipe backup {}", bak.display());
            let _ = std::fs::remove_file(&bak);
        }
    }
}

/// Clears the IndexedDB database, and settles what a wipe of 0.14.0 left when it
/// was stopped in the middle, as [`recover_sqlite_backups`] does: it copied the
/// data into a backup database `<name>-wipe-bak`, whose `pending` flag was
/// written in the same transaction as the copy, before it cleared the main
/// database. A flagged backup is the data; an unflagged one is stale.
///
/// Remove `recover` after 0.15.0, with all but `clear`, `open` and `fail`.
///
/// TaskChampion's storage never closes its connection when dropped, so the
/// main database is never deleted, only cleared. The backup is ours: every
/// connection to it is closed here.
#[cfg(target_arch = "wasm32")]
mod idb_wipe {
    use crate::error::{Result, VelvetError};
    use wasm_bindgen::JsValue;

    const FLAG_STORE: &str = "velvet_wipe_flag";

    /// `(store name, [(key, value)])` for every object store.
    pub(super) type Dump = Vec<(String, Vec<(JsValue, JsValue)>)>;

    fn backup_name(name: &str) -> String {
        format!("{name}-wipe-bak")
    }

    fn fail(what: &str) -> impl Fn(idb::Error) -> VelvetError + '_ {
        move |e| VelvetError::Storage(format!("IndexedDB {what}: {e}"))
    }

    async fn open(name: &str) -> Result<idb::Database> {
        let f = fail("open");
        idb::Factory::new()
            .map_err(&f)?
            .open(name, None)
            .map_err(&f)?
            .await
            .map_err(&f)
    }

    async fn delete(name: &str) -> Result<()> {
        let f = fail("delete");
        idb::Factory::new()
            .map_err(&f)?
            .delete(name)
            .map_err(&f)?
            .await
            .map_err(&f)
    }

    /// The backup database, if it exists. (Opening a missing database creates
    /// an empty one, which is removed again.)
    async fn open_backup(name: &str) -> Result<Option<idb::Database>> {
        let db = open(&backup_name(name)).await?;
        if db.store_names().is_empty() {
            db.close();
            delete(&backup_name(name)).await?;
            return Ok(None);
        }
        Ok(Some(db))
    }

    async fn flagged(db: &idb::Database) -> Result<bool> {
        let f = fail("read flag");
        if !db.store_names().iter().any(|n| n == FLAG_STORE) {
            return Ok(false);
        }
        let tx = db
            .transaction(&[FLAG_STORE], idb::TransactionMode::ReadOnly)
            .map_err(&f)?;
        let keys = tx
            .object_store(FLAG_STORE)
            .map_err(&f)?
            .get_all_keys(None, None)
            .map_err(&f)?
            .await
            .map_err(&f)?;
        tx.await.map_err(&f)?;
        Ok(!keys.is_empty())
    }

    /// Every record of every object store except `skip`.
    pub(super) async fn dump(db: &idb::Database, skip: Option<&str>) -> Result<Dump> {
        let f = fail("read");
        let names: Vec<String> = db
            .store_names()
            .into_iter()
            .filter(|n| Some(n.as_str()) != skip)
            .collect();
        if names.is_empty() {
            return Ok(Vec::new());
        }
        let tx = db
            .transaction(&names, idb::TransactionMode::ReadOnly)
            .map_err(&f)?;
        let mut out = Vec::new();
        for n in &names {
            let store = tx.object_store(n).map_err(&f)?;
            let keys = store
                .get_all_keys(None, None)
                .map_err(&f)?
                .await
                .map_err(&f)?;
            let vals = store.get_all(None, None).map_err(&f)?.await.map_err(&f)?;
            out.push((n.clone(), keys.into_iter().zip(vals).collect()));
        }
        tx.await.map_err(&f)?;
        Ok(out)
    }

    /// Writes `dump` into `db` in place of what is there, in one transaction.
    pub(super) async fn fill(db: &idb::Database, dump: &Dump) -> Result<()> {
        let f = fail("write");
        let names: Vec<String> = dump.iter().map(|(n, _)| n.clone()).collect();
        if names.is_empty() {
            return Ok(());
        }
        let tx = db
            .transaction(&names, idb::TransactionMode::ReadWrite)
            .map_err(&f)?;
        for (n, rows) in dump {
            let store = tx.object_store(n).map_err(&f)?;
            store.clear().map_err(&f)?;
            for (k, v) in rows {
                store.put(v, Some(k)).map_err(&f)?;
            }
        }
        tx.await.map_err(&f)?;
        Ok(())
    }

    /// Empties every object store of the main database.
    pub(super) async fn clear(name: &str) -> Result<()> {
        let f = fail("clear");
        let db = open(name).await?;
        let wiped = async {
            let stores = db.store_names();
            if stores.is_empty() {
                return Ok(());
            }
            let tx = db.transaction(&stores, idb::TransactionMode::ReadWrite)?;
            for store in &stores {
                tx.object_store(store)?.clear()?;
            }
            tx.await?;
            Ok(())
        }
        .await;
        db.close();
        wiped.map_err(&f)
    }

    /// Puts a flagged backup back into the main database and removes it; an
    /// unflagged or missing one is just removed (the main database was never
    /// cleared).
    pub(super) async fn recover(name: &str) -> Result<()> {
        let Some(bak) = open_backup(name).await? else {
            return Ok(());
        };
        let data = match flagged(&bak).await {
            Ok(true) => dump(&bak, Some(FLAG_STORE)).await.map(Some),
            Ok(false) => Ok(None),
            Err(e) => Err(e),
        };
        bak.close();
        if let Some(data) = data? {
            let main = open(name).await?;
            let filled = fill(&main, &data).await;
            main.close();
            filled?;
        }
        delete(&backup_name(name)).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ListKey, NewTask};
    use futures::StreamExt;
    use futures::future::join_all;
    #[cfg(feature = "native")]
    use std::time::{Duration, Instant};

    fn cfg() -> EngineConfig {
        EngineConfig { tz: chrono_tz::UTC }
    }

    fn new_task(title: &str) -> NewTask {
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

    #[test]
    fn engine_is_send_sync_clone() {
        fn check<T: Clone + Send + Sync>() {}
        check::<Engine>();
    }

    #[tokio::test]
    async fn concurrent_execs_are_serialized() {
        let e = Engine::open_in_memory(cfg()).await.unwrap();
        let results =
            join_all((0..50).map(|i| e.exec(Command::AddTask(new_task(&format!("t{i}")))))).await;
        assert!(results.iter().all(|r| r.is_ok()));
        assert_eq!(e.snapshot().tasks.len(), 50);
        assert_eq!(e.revision(), 50);
    }

    #[tokio::test]
    async fn set_tz_rebuilds_views() {
        let e = Engine::open_in_memory(cfg()).await.unwrap();
        let kiritimati: Tz = "Pacific/Kiritimati".parse().unwrap();
        let today = chrono::Utc::now().with_timezone(&kiritimati).date_naive();
        let mut t = new_task("dated");
        t.when = Some(crate::When::AllDay(today));
        e.exec(Command::AddTask(t)).await.unwrap();
        let before = e.revision();
        assert_eq!(e.snapshot().tz, chrono_tz::UTC);
        e.set_tz(kiritimati).await.unwrap();
        assert_eq!(e.snapshot().tz, kiritimati);
        assert_eq!(e.revision(), before + 1);
        e.set_tz(kiritimati).await.unwrap();
        assert_eq!(e.revision(), before + 1, "same zone does not republish");
    }

    #[cfg(feature = "native")]
    #[tokio::test]
    async fn failed_open_is_a_typed_error() {
        // A plain file where the data directory should be.
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("not-a-dir");
        std::fs::write(&file, b"x").unwrap();
        let err = Engine::open_sqlite(file, cfg()).await.err().unwrap();
        assert!(matches!(err, VelvetError::Storage(_)), "{err:?}");
    }

    #[tokio::test]
    async fn sync_and_set_tz_after_stop_give_the_stopped_error() {
        let (tx, rx) = futures::channel::mpsc::unbounded();
        drop(rx);
        let e = Engine::from_parts_for_test(tx);
        let stopped: Result<()> = Err(VelvetError::Storage("engine stopped".into()));
        let server = crate::sync::ServerUrl::parse("http://127.0.0.1:9").unwrap();
        let k = crate::test_support::PlainClient::new(server.as_str());
        assert_eq!(e.sync(k.config(false)).await.map(|_| ()), stopped);
        assert_eq!(e.set_tz(chrono_tz::Asia::Tokyo).await, stopped);
    }

    #[cfg(feature = "native")]
    #[tokio::test]
    async fn sync_publishes_only_when_it_changed_something() {
        let Some(srv) = crate::test_support::spawn_velvet_server() else {
            return;
        };
        let k = crate::test_support::Account::new(&srv).await;
        let a = Engine::open_in_memory(cfg()).await.unwrap();
        let b = Engine::open_in_memory(cfg()).await.unwrap();
        a.exec(Command::AddTask(new_task("from a"))).await.unwrap();
        let out = a.sync(k.config(false)).await.unwrap();
        // Its own add went up; nothing came down.
        assert!(out.sent && !out.changed, "{out:?}");
        // Nothing new for `a`: no publish, nothing sent.
        let rev = a.revision();
        let out = a.sync(k.config(false)).await.unwrap();
        assert!(!out.changed && !out.sent, "{out:?}");
        assert_eq!(a.revision(), rev);
        // `b` pulls the task: one publish, and the snapshot has it.
        let mut rx = b.subscribe();
        let before = b.revision();
        // (A new device also sends the meta record it made when it opened.)
        assert!(b.sync(k.config(false)).await.unwrap().changed);
        assert_eq!(b.revision(), before + 1);
        assert_eq!(rx.next().await, Some(before + 1));
        assert!(b.snapshot().tasks.values().any(|t| t.title == "from a"));
        // Syncing again changes nothing, sends nothing and publishes nothing.
        let out = b.sync(k.config(false)).await.unwrap();
        assert!(!out.changed && !out.sent, "{out:?}");
        assert_eq!(b.revision(), before + 1);
    }

    #[tokio::test]
    async fn after_set_tz_reminders_and_new_tasks_use_the_new_zone() {
        use chrono::{NaiveDate, NaiveTime, TimeZone, Utc};
        let e = Engine::open_in_memory(cfg()).await.unwrap();
        let day = NaiveDate::from_ymd_opt(2026, 12, 10).unwrap();
        let nine = NaiveTime::from_hms_opt(9, 0, 0);
        let (from, to) = (
            Utc.with_ymd_and_hms(2026, 12, 8, 0, 0, 0).unwrap(),
            Utc.with_ymd_and_hms(2026, 12, 12, 0, 0, 0).unwrap(),
        );
        let mut early = new_task("before the change");
        early.when = Some(crate::When::AllDay(day));
        e.exec(Command::AddTask(early)).await.unwrap();
        let fire = |e: &Engine| {
            crate::views::reminders(&e.snapshot(), from, to, nine)
                .into_iter()
                .map(|r| (r.title, r.fire_at))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            fire(&e),
            [(
                "before the change".to_string(),
                Utc.with_ymd_and_hms(2026, 12, 10, 9, 0, 0).unwrap()
            )]
        );

        let tokyo = chrono_tz::Asia::Tokyo;
        e.set_tz(tokyo).await.unwrap();
        // The all-day task now fires at 09:00 Tokyo time (00:00 UTC), same date.
        assert_eq!(
            fire(&e),
            [(
                "before the change".to_string(),
                Utc.with_ymd_and_hms(2026, 12, 10, 0, 0, 0).unwrap()
            )]
        );
        // A task created afterwards with a date-only `when` is stored against
        // local noon in the new zone, and reads back as the same date.
        let mut late = new_task("after the change");
        late.when = Some(crate::When::AllDay(day));
        let CommandOutput::Task(id) = e.exec(Command::AddTask(late)).await.unwrap() else {
            panic!("expected a task id")
        };
        let t = e.snapshot().task(id).unwrap().clone();
        assert_eq!(t.when, Some(crate::When::AllDay(day)));
        let CommandOutput::Export(out) = e.exec(Command::ExportJson).await.unwrap() else {
            panic!("expected an export")
        };
        let v: serde_json::Value = serde_json::from_str(&out).unwrap();
        let rec = v["records"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["uuid"] == id.to_string().as_str())
            .unwrap();
        let scheduled = crate::keys::decode_ts(rec["data"]["scheduled"].as_str().unwrap());
        assert_eq!(
            scheduled,
            Some(Utc.with_ymd_and_hms(2026, 12, 9, 15, 0, 0).unwrap()),
            "local midnight in Tokyo, not midnight UTC"
        );
        assert_eq!(fire(&e).len(), 2);
    }

    #[tokio::test]
    async fn noop_command_does_not_publish() {
        let e = Engine::open_in_memory(cfg()).await.unwrap();
        let rename = || Command::RenameList {
            list: ListKey::MyTasks,
            name: "Inbox".into(),
        };
        e.exec(rename()).await.unwrap();
        let before = e.revision();
        e.exec(rename()).await.unwrap();
        assert_eq!(e.revision(), before);
    }

    #[tokio::test]
    async fn import_then_export_through_engine() {
        let e = Engine::open_in_memory(cfg()).await.unwrap();
        let json = include_str!("../tests/fixtures/google_takeout_small.json").to_string();
        let CommandOutput::Import(r) = e.exec(Command::ImportGoogle { json }).await.unwrap() else {
            panic!("expected an import report")
        };
        assert_eq!(r.tasks_created, 5);
        assert_eq!(e.snapshot().tasks.len(), 5);
        assert_eq!(e.revision(), 1, "import publishes");
        let CommandOutput::Export(out) = e.exec(Command::ExportJson).await.unwrap() else {
            panic!("expected an export")
        };
        assert_eq!(e.revision(), 1, "export does not publish");
        let v: serde_json::Value = serde_json::from_str(&out).unwrap();
        // meta + 1 list + 5 tasks
        assert_eq!(v["records"].as_array().unwrap().len(), 7);
        let bad = e
            .exec(Command::ImportGoogle {
                json: "nope".into(),
            })
            .await;
        assert!(matches!(bad, Err(VelvetError::InvalidInput(_))));
        assert_eq!(e.revision(), 1);
    }

    #[tokio::test]
    async fn subscribers_get_revisions() {
        let e = Engine::open_in_memory(cfg()).await.unwrap();
        let mut rx = e.subscribe();
        e.exec(Command::CreateList { name: "A".into() })
            .await
            .unwrap();
        // A failed command publishes nothing.
        assert!(
            e.exec(Command::CreateList { name: "a".into() })
                .await
                .is_err()
        );
        e.exec(Command::AddTask(new_task("x"))).await.unwrap();
        // Export never publishes.
        let _ = e.exec(Command::ExportJson).await;
        // Undo that reverts something publishes; one with nothing to undo does not.
        assert_eq!(
            e.exec(Command::Undo).await.unwrap(),
            CommandOutput::Undone(true)
        );
        assert_eq!(
            e.exec(Command::Undo).await.unwrap(),
            CommandOutput::Undone(true)
        );
        assert_eq!(
            e.exec(Command::Undo).await.unwrap(),
            CommandOutput::Undone(false)
        );
        assert_eq!(rx.next().await, Some(1));
        assert_eq!(rx.next().await, Some(2));
        assert_eq!(rx.next().await, Some(3));
        assert_eq!(rx.next().await, Some(4));
        assert_eq!(e.revision(), 4);
        assert!(rx.try_recv().is_err(), "no further revisions");
        // Dropped subscribers are pruned without disturbing others.
        let rx2 = e.subscribe();
        drop(rx2);
        e.exec(Command::CreateList { name: "B".into() })
            .await
            .unwrap();
        assert_eq!(rx.next().await, Some(5));
    }

    #[cfg(feature = "native")]
    #[tokio::test]
    async fn snapshot_readable_during_sync() {
        use std::net::TcpListener;
        // The test's "server" is a bare local listener; a proxy in the
        // environment would intercept the connection and the test would hang.
        if ["HTTP_PROXY", "HTTPS_PROXY", "http_proxy", "https_proxy"]
            .iter()
            .any(|v| std::env::var_os(v).is_some_and(|p| !p.is_empty()))
        {
            eprintln!("HTTP(S)_PROXY is set; skipping the slow-sync test");
            return;
        }
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let e = Engine::open_in_memory(cfg()).await.unwrap();
        e.exec(Command::AddTask(new_task("before"))).await.unwrap();
        let sync_cfg = crate::test_support::PlainClient::new(&url).config(false);
        let mut fut = std::pin::pin!(e.sync(sync_cfg));
        assert!(futures::poll!(fut.as_mut()).is_pending());
        // Wait until the owner is really talking to the listener. Generous: on
        // a loaded CI runner the sync thread can take seconds to connect.
        let deadline = Instant::now() + Duration::from_secs(30);
        let _conn = loop {
            match listener.accept() {
                Ok(c) => break c,
                Err(_) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(10))
                }
                Err(e) => panic!("sync never connected: {e}"),
            }
        };
        assert!(futures::poll!(fut.as_mut()).is_pending());
        let start = Instant::now();
        let snap = e.snapshot();
        assert!(start.elapsed() < Duration::from_millis(50));
        assert_eq!(snap.tasks.len(), 1);
        assert_eq!(e.revision(), 1);
    }

    #[cfg(feature = "native")]
    #[tokio::test]
    async fn dropped_engine_stops_thread() {
        let dir = std::env::temp_dir().join(format!("velvet-engine-{}", uuid::Uuid::new_v4()));
        let e = Engine::open_sqlite(dir.clone(), cfg()).await.unwrap();
        e.exec(Command::AddTask(new_task("persisted")))
            .await
            .unwrap();
        let handle = e
            .take_thread_for_test()
            .expect("sqlite engine has a thread");
        let clone = e.clone();
        drop(e);
        std::thread::sleep(Duration::from_millis(100));
        assert!(!handle.is_finished(), "a clone is still alive");
        drop(clone);
        let deadline = Instant::now() + Duration::from_secs(2);
        while !handle.is_finished() {
            assert!(Instant::now() < deadline, "owner thread did not stop");
            std::thread::sleep(Duration::from_millis(10));
        }
        handle.join().unwrap();
        // Data survives a reopen.
        let e = Engine::open_sqlite(dir.clone(), cfg()).await.unwrap();
        assert_eq!(e.snapshot().tasks.len(), 1);
        drop(e);
        std::fs::remove_dir_all(dir).ok();
    }

    #[tokio::test]
    async fn wipe_empties_store() {
        let e = Engine::open_in_memory(cfg()).await.unwrap();
        e.exec(Command::AddTask(new_task("x"))).await.unwrap();
        e.exec(Command::CreateList { name: "L".into() })
            .await
            .unwrap();
        let tz: Tz = "Pacific/Kiritimati".parse().unwrap();
        e.set_tz(tz).await.unwrap();
        let before = e.revision();
        e.clear().await.unwrap();
        let snap = e.snapshot();
        assert!(snap.tasks.is_empty() && snap.lists.is_empty());
        assert_eq!(snap.meta, crate::MetaRecord::default());
        assert_eq!(snap.tz, tz, "the zone survives a wipe");
        assert_eq!(e.revision(), before + 1);
        // An already empty store still publishes.
        e.clear().await.unwrap();
        assert_eq!(e.revision(), before + 2);
        // Still usable.
        e.exec(Command::AddTask(new_task("again"))).await.unwrap();
        assert_eq!(e.snapshot().tasks.len(), 1);
    }

    #[cfg(feature = "native")]
    #[tokio::test]
    async fn wipe_sqlite_deletes_file() {
        let dir = std::env::temp_dir().join(format!("prio-wipe-{}", uuid::Uuid::new_v4()));
        let e = Engine::open_sqlite(dir.clone(), cfg()).await.unwrap();
        e.exec(Command::AddTask(new_task("x"))).await.unwrap();
        let file = dir.join("taskchampion.sqlite3");
        assert!(file.exists());
        e.clear().await.unwrap();
        assert!(e.snapshot().tasks.is_empty());
        // A fresh database was created in its place.
        assert!(file.exists());
        let leftovers: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|f| f.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(BACKUP_SUFFIX))
            .collect();
        assert!(leftovers.is_empty(), "backups removed: {leftovers:?}");
        // And it persists: reopen sees no tasks, new work is stored.
        e.exec(Command::AddTask(new_task("y"))).await.unwrap();
        let h = e.take_thread_for_test().unwrap();
        drop(e);
        h.join().unwrap();
        let e = Engine::open_sqlite(dir.clone(), cfg()).await.unwrap();
        let titles: Vec<_> = e
            .snapshot()
            .tasks
            .values()
            .map(|t| t.title.clone())
            .collect();
        assert_eq!(titles, vec!["y".to_string()]);
        drop(e);
        std::fs::remove_dir_all(dir).ok();
    }

    /// Another program holds the file: nothing is deleted.
    #[cfg(windows)]
    #[tokio::test]
    async fn a_failed_clear_keeps_the_old_store() {
        use std::os::windows::fs::OpenOptionsExt;
        let (dir, e) = device(true).await;
        let dir = dir.unwrap();
        add(&e, "keep").await;
        let file = dir.path().join(SQLITE_FILES[0]);
        // Shared for reading and writing, not for deleting.
        let share = std::fs::OpenOptions::new().read(true).share_mode(3).clone();
        let held = share.open(&file).unwrap();
        let err = e.clear().await.unwrap_err();
        assert!(err.to_string().contains("cannot delete"), "{err}");
        assert_eq!(titles_of(&e), ["keep"]);
        add(&e, "more").await;
        drop(held);
        close_engine(e).await;
        let open = || Engine::open_sqlite(dir.path().to_path_buf(), cfg());
        let e = open().await.unwrap();
        assert_eq!(titles_of(&e), ["keep", "more"]);
        e.clear().await.unwrap();
        assert!(e.snapshot().tasks.is_empty());
        close_engine(e).await;
    }

    /// The same for any storage that says it can't.
    #[cfg(feature = "native")]
    #[tokio::test]
    async fn a_store_that_cant_be_cleared_stays_open() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().to_path_buf();
        let e = Engine::start(
            chrono_tz::UTC,
            move || {
                let mode = taskchampion::storage::AccessMode::ReadWrite;
                let open = taskchampion::SqliteStorage::new(dir.clone(), mode, true);
                async move { Ok(open.await?) }
            },
            || async { Err(VelvetError::Storage("nope".into())) },
            Journal::Memory,
        )
        .await
        .unwrap();
        add(&e, "keep").await;
        let rev = e.revision();
        assert_eq!(
            e.clear().await.unwrap_err(),
            VelvetError::Storage("nope".into())
        );
        assert_eq!(e.revision(), rev, "a failed clear does not publish");
        add(&e, "more").await;
        assert_eq!(titles_of(&e), ["keep", "more"]);
        close_engine(e).await;
    }

    /// Signing out with "remove data" leaves nothing of a task in any file,
    /// also not what 0.14.0 left there.
    #[cfg(feature = "native")]
    #[tokio::test]
    async fn clear_leaves_no_trace_of_a_task() {
        let Some(srv) = crate::test_support::spawn_velvet_server() else {
            return;
        };
        let (dir, e) = device(true).await;
        let dir = dir.unwrap();
        let id = add(&e, "SECRET-TITLE").await;
        e.sync(Account::new(&srv).await.config(false))
            .await
            .unwrap();
        for name in sqlite_data_files() {
            let path = dir.path().join(name);
            if !path.exists() {
                std::fs::write(path, "SECRET-TITLE").unwrap();
            }
        }
        std::fs::remove_file(dir.path().join(WIPE_MARKER)).unwrap();
        e.clear().await.unwrap();
        for file in std::fs::read_dir(dir.path()).unwrap() {
            let path = file.unwrap().path();
            let text = String::from_utf8_lossy(&std::fs::read(&path).unwrap()).into_owned();
            for trace in ["SECRET-TITLE".to_string(), id.0.to_string()] {
                assert!(!text.contains(&trace), "{trace} in {}", path.display());
            }
        }
        close_engine(e).await;
    }

    #[cfg(feature = "native")]
    async fn close_engine(e: Engine) {
        let h = e.take_thread_for_test().unwrap();
        drop(e);
        h.join().unwrap();
    }

    /// An engine over a sqlite store whose settings say schema 4 (a newer
    /// Velvet wrote them), with one task in it.
    #[cfg(feature = "native")]
    async fn newer_schema_engine() -> (std::path::PathBuf, Engine) {
        let dir = std::env::temp_dir().join(format!("velvet-newer-{}", uuid::Uuid::new_v4()));
        let e = Engine::open_sqlite(dir.clone(), cfg()).await.unwrap();
        e.exec(Command::AddTask(new_task("kept"))).await.unwrap();
        close_engine(e).await;
        let storage = taskchampion::SqliteStorage::new(
            dir.clone(),
            taskchampion::storage::AccessMode::ReadWrite,
            true,
        )
        .await
        .unwrap();
        let mut replica = taskchampion::Replica::new(storage);
        let mut ops = taskchampion::Operations::new();
        let mut data = replica
            .get_task_data(crate::keys::META_UUID)
            .await
            .unwrap()
            .unwrap();
        data.update(crate::keys::SCHEMA, Some("4".into()), &mut ops);
        replica.commit_operations(ops).await.unwrap();
        drop(replica);
        let e = Engine::open_sqlite(dir.clone(), cfg()).await.unwrap();
        (dir, e)
    }

    #[tokio::test]
    #[cfg(feature = "native")]
    async fn newer_schema_stops() {
        let (dir, e) = newer_schema_engine().await;
        // Reads keep working.
        assert_eq!(titles_of(&e), vec!["kept".to_string()]);
        assert!(matches!(
            e.exec(Command::ExportJson).await,
            Ok(CommandOutput::Export(_))
        ));
        assert!(matches!(
            e.exec(Command::ExportTaskwarrior).await,
            Ok(CommandOutput::Export(_))
        ));
        assert!(matches!(
            e.exec(Command::PreviewTaskwarriorImport { json: "[]".into() })
                .await,
            Ok(CommandOutput::TwPreview(_))
        ));
        let (source, data) = (ImportSource::MicrosoftToDo, r#"{"lists":[]}"#.to_string());
        let options = ImportOptions::default();
        assert!(matches!(
            e.exec(Command::PreviewImport {
                source,
                data,
                options
            })
            .await,
            Ok(CommandOutput::Imported(_))
        ));
        // Writes and syncs say the same thing.
        let stop = |r: Result<CommandOutput>| {
            assert_eq!(r.unwrap_err(), VelvetError::UpdateRequired);
        };
        stop(e.exec(Command::AddTask(new_task("no"))).await);
        stop(e.exec(Command::Undo).await);
        stop(
            e.exec(Command::ImportTaskwarrior { json: "[]".into() })
                .await,
        );
        stop(e.exec(Command::CreateList { name: "no".into() }).await);
        let cfg = SyncConfig {
            // Never reached: the refusal comes first.
            url: "http://127.0.0.1:1".into(),
            client_id: Uuid::new_v4(),
            secret: vec![1; 32],
            avoid_snapshots: false,
        };
        assert_eq!(
            e.sync(cfg.clone()).await.unwrap_err().to_string(),
            "Update Velvet to keep syncing"
        );
        assert_eq!(
            e.upload_to_server(cfg.clone()).await.unwrap_err(),
            VelvetError::UpdateRequired
        );
        assert_eq!(
            e.join(cfg.clone(), None, None).await.unwrap_err(),
            VelvetError::UpdateRequired
        );
        assert_eq!(titles_of(&e), vec!["kept".to_string()]);
        close_engine(e).await;
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(feature = "native")]
    fn titles_of(e: &Engine) -> Vec<String> {
        let mut t: Vec<_> = e
            .snapshot()
            .tasks
            .values()
            .map(|t| t.title.clone())
            .collect();
        t.sort();
        t
    }

    #[cfg(feature = "native")]
    fn wipe_dir() -> std::path::PathBuf {
        std::env::temp_dir().join(format!("prio-wipe3-{}", uuid::Uuid::new_v4()))
    }

    #[cfg(feature = "native")]
    #[tokio::test]
    async fn sqlite_stale_backup_after_a_committed_wipe_is_never_restored() {
        let dir = wipe_dir();
        let e = Engine::open_sqlite(dir.clone(), cfg()).await.unwrap();
        e.exec(Command::AddTask(new_task("old"))).await.unwrap();
        e.clear().await.unwrap();
        e.exec(Command::AddTask(new_task("after"))).await.unwrap();
        assert!(!dir.join(WIPE_MARKER).exists(), "commit removed the marker");
        close_engine(e).await;
        // A backup the commit could not delete (e.g. held by a scanner).
        for name in SQLITE_FILES {
            std::fs::write(dir.join(format!("{name}{BACKUP_SUFFIX}")), b"stale").unwrap();
        }
        let e = Engine::open_sqlite(dir.clone(), cfg()).await.unwrap();
        assert_eq!(titles_of(&e), vec!["after".to_string()]);
        assert!(
            !dir.join(format!("taskchampion.sqlite3{BACKUP_SUFFIX}"))
                .exists()
        );
        close_engine(e).await;
        std::fs::remove_dir_all(dir).ok();
    }

    #[cfg(feature = "native")]
    #[tokio::test]
    async fn sqlite_crash_mid_rebuild_restores_the_original() {
        let dir = wipe_dir();
        let e = Engine::open_sqlite(dir.clone(), cfg()).await.unwrap();
        e.exec(Command::AddTask(new_task("kept"))).await.unwrap();
        close_engine(e).await;
        let main = dir.join("taskchampion.sqlite3");
        let bak = dir.join(format!("taskchampion.sqlite3{BACKUP_SUFFIX}"));
        let marker = dir.join(WIPE_MARKER);

        // Crash right after the database was moved aside.
        std::fs::write(&marker, b"").unwrap();
        std::fs::rename(&main, &bak).unwrap();
        let e = Engine::open_sqlite(dir.clone(), cfg()).await.unwrap();
        assert_eq!(titles_of(&e), vec!["kept".to_string()]);
        assert!(!bak.exists() && !marker.exists());
        close_engine(e).await;

        // Crash mid-rebuild: a new, partly imported database and the backup.
        let original = dir.join("original.copy");
        std::fs::copy(&main, &original).unwrap();
        let e = Engine::open_sqlite(dir.clone(), cfg()).await.unwrap();
        e.exec(Command::AddTask(new_task("half-imported")))
            .await
            .unwrap();
        close_engine(e).await;
        std::fs::write(&marker, b"").unwrap();
        std::fs::rename(&original, &bak).unwrap();
        let e = Engine::open_sqlite(dir.clone(), cfg()).await.unwrap();
        assert_eq!(titles_of(&e), vec!["kept".to_string()]);
        assert!(!bak.exists() && !marker.exists() && main.exists());
        close_engine(e).await;
        std::fs::remove_dir_all(dir).ok();
    }

    #[cfg(feature = "native")]
    #[tokio::test]
    async fn sqlite_crash_mid_begin_puts_back_what_was_moved() {
        let dir = wipe_dir();
        let e = Engine::open_sqlite(dir.clone(), cfg()).await.unwrap();
        e.exec(Command::AddTask(new_task("kept"))).await.unwrap();
        close_engine(e).await;
        // Begin moves auxiliary files first and the main database last, so a
        // crash in between leaves the marker, an auxiliary backup and the
        // untouched main database.
        let wal_bak = dir.join(format!("taskchampion.sqlite3-wal{BACKUP_SUFFIX}"));
        std::fs::write(&wal_bak, b"").unwrap();
        let marker = dir.join(WIPE_MARKER);
        std::fs::write(&marker, b"").unwrap();
        let e = Engine::open_sqlite(dir.clone(), cfg()).await.unwrap();
        assert_eq!(titles_of(&e), vec!["kept".to_string()]);
        assert!(!wal_bak.exists() && !marker.exists());
        close_engine(e).await;
        std::fs::remove_dir_all(dir).ok();
    }

    #[tokio::test]
    async fn stopped_owner_gives_error() {
        let (tx, rx) = futures::channel::mpsc::unbounded();
        drop(rx);
        let e = Engine::from_parts_for_test(tx);
        assert_eq!(
            e.exec(Command::Undo).await,
            Err(crate::VelvetError::Storage("engine stopped".into()))
        );
    }

    #[test]
    fn local_config_has_a_zone() {
        let _ = EngineConfig::local().tz;
    }

    // ---- joining: retries after a failure at each step ----

    #[cfg(feature = "native")]
    use crate::join::{JoinMode, probe_remote};
    #[cfg(feature = "native")]
    use crate::test_support::{Account, VelvetServer};
    #[cfg(feature = "native")]
    use std::collections::BTreeSet;

    #[cfg(feature = "native")]
    async fn add(e: &Engine, title: &str) -> TaskId {
        let CommandOutput::Task(id) = e.exec(Command::AddTask(new_task(title))).await.unwrap()
        else {
            panic!()
        };
        id
    }

    #[cfg(feature = "native")]
    fn live_ids(e: &Engine) -> BTreeSet<uuid::Uuid> {
        e.snapshot()
            .tasks
            .iter()
            .filter(|(_, t)| t.status != crate::model::TaskStatus::Deleted)
            .map(|(id, _)| id.0)
            .collect()
    }

    /// An account with two tasks and a renamed My Tasks, plus a device on it.
    #[cfg(feature = "native")]
    async fn account(srv: &VelvetServer) -> (Account, Engine, Vec<TaskId>) {
        let k = Account::new(srv).await;
        let s = Engine::open_in_memory(cfg()).await.unwrap();
        s.exec(Command::RenameList {
            list: ListKey::MyTasks,
            name: "Server".into(),
        })
        .await
        .unwrap();
        let ids = vec![add(&s, "s1").await, add(&s, "s2").await];
        s.sync(k.config(false)).await.unwrap();
        (k, s, ids)
    }

    #[cfg(feature = "native")]
    /// The temp dir comes first so a `let (dir, engine)` drops the engine
    /// (closing its files) before the dir is removed.
    async fn device(sqlite: bool) -> (Option<tempfile::TempDir>, Engine) {
        if sqlite {
            let dir = tempfile::Builder::new()
                .prefix("velvet-join-")
                .tempdir()
                .unwrap();
            let engine = Engine::open_sqlite(dir.path().to_path_buf(), cfg())
                .await
                .unwrap();
            (Some(dir), engine)
        } else {
            (None, Engine::open_in_memory(cfg()).await.unwrap())
        }
    }

    #[cfg(feature = "native")]
    fn assert_clean(dir: &Option<tempfile::TempDir>) {
        if let Some(dir) = dir {
            let names: Vec<_> = std::fs::read_dir(dir.path())
                .unwrap()
                .map(|f| f.unwrap().file_name().to_string_lossy().into_owned())
                .collect();
            assert!(
                !names
                    .iter()
                    .any(|n| n.ends_with(BACKUP_SUFFIX) || n == WIPE_MARKER),
                "{names:?}"
            );
        }
    }

    /// An account that only ever had Velvet 0.7's (schema 2) data: joining it
    /// is refused, and neither side changes.
    #[cfg(feature = "native")]
    #[tokio::test]
    async fn joining_an_account_with_only_schema_2_data_is_refused() {
        use taskchampion::storage::inmemory::InMemoryStorage;
        use taskchampion::{Operations, TaskData};
        let Some(srv) = crate::test_support::spawn_velvet_server() else {
            return;
        };
        let k = Account::new(&srv).await;
        let mut old = Store::open_bare(InMemoryStorage::new(), chrono_tz::UTC)
            .await
            .unwrap();
        let mut ops = Operations::new();
        for (uuid, props) in [
            (
                crate::keys::META_UUID,
                [
                    ("status", crate::keys::STATUS_META),
                    (crate::keys::SCHEMA_2, "2"),
                ],
            ),
            (
                uuid::Uuid::from_u128(1),
                [("status", "pending"), ("description", "from 0.7")],
            ),
        ] {
            let mut data = TaskData::create(uuid, &mut ops);
            for (key, value) in props {
                data.update(key, Some(value.into()), &mut ops);
            }
        }
        old.commit_as_is(ops).await.unwrap();
        old.sync(&k.config(false)).await.unwrap();
        let server = probe_remote(&k.config(false)).await.unwrap();

        for mode in [None, Some(JoinMode::Merge), Some(JoinMode::KeepRemote)] {
            let (dir, b) = device(true).await;
            if mode.is_some() {
                add(&b, "mine").await;
            }
            let before = b.snapshot();
            let err = b.join(k.config(false), None, mode).await.unwrap_err();
            assert_eq!(err, crate::store::schema_2_data(), "{mode:?}");
            assert_eq!(b.snapshot(), before, "{mode:?}");
            assert_eq!(
                probe_remote(&k.config(false)).await.unwrap(),
                server,
                "{mode:?}"
            );
            assert_clean(&dir);
            // And it opens again.
            drop(b);
            let path = dir.as_ref().unwrap().path().to_path_buf();
            let b = Engine::open_sqlite(path, cfg()).await.unwrap();
            assert_eq!(b.snapshot(), before, "{mode:?}");
        }
    }

    #[cfg(feature = "native")]
    #[tokio::test]
    async fn keep_remote_retry_converges() {
        let Some(srv) = crate::test_support::spawn_velvet_server() else {
            return;
        };
        for sqlite in [false, true] {
            let (k, s, s_ids) = account(&srv).await;
            let (_dir, b) = device(sqlite).await;
            add(&b, "mine").await;
            // This device's data is only discarded once the account's is here.
            let err = b
                .join_failing_at(
                    k.config(false),
                    None,
                    Some(JoinMode::KeepRemote),
                    "after_wipe",
                )
                .await
                .unwrap_err();
            assert!(err.to_string().contains("injected"));
            assert_eq!(live_ids(&b).len(), 1);
            b.join(k.config(false), None, Some(JoinMode::KeepRemote))
                .await
                .unwrap();
            assert_eq!(live_ids(&b), s_ids.iter().map(|t| t.0).collect());
            assert_eq!(b.snapshot().meta.my_tasks_name.as_deref(), Some("Server"));
            // Retrying a join that already succeeded, with `last` not stored:
            // an edit made since is kept.
            let other = Account::new(&srv).await.client_id;
            let id = s_ids[0];
            b.exec(Command::UpdateTask {
                id,
                patch: crate::TaskPatch {
                    title: Some("edited".into()),
                    ..Default::default()
                },
            })
            .await
            .unwrap();
            b.join(k.config(false), Some(other), None).await.unwrap();
            s.sync(k.config(false)).await.unwrap();
            assert_eq!(s.snapshot().tasks[&id].title, "edited");
        }
    }

    /// How many versions the account has on the server.
    #[cfg(feature = "native")]
    async fn versions(k: &Account) -> usize {
        use taskchampion::server::GetVersionResult;
        let mut server = crate::sync::connect(&k.config(false)).await.unwrap();
        let (mut parent, mut n) = (uuid::Uuid::nil(), 0);
        while let GetVersionResult::Version { version_id, .. } =
            server.get_child_version(parent).await.unwrap()
        {
            (parent, n) = (version_id, n + 1);
        }
        n
    }

    /// A new device takes the account as it is: it pulls into an empty
    /// replica, so TaskChampion can start from the server's snapshot, and
    /// has nothing of its own to send, its default settings included.
    #[cfg(feature = "native")]
    #[tokio::test]
    async fn a_new_device_only_takes() {
        let Some(srv) = crate::test_support::spawn_velvet_server() else {
            return;
        };
        for sqlite in [false, true] {
            let (k, s, s_ids) = account(&srv).await;
            let before = versions(&k).await;
            let (dir, b) = device(sqlite).await;
            // Settings alone are not data of its own.
            b.exec(Command::RenameList {
                list: ListKey::MyTasks,
                name: "Mine".into(),
            })
            .await
            .unwrap();
            assert!(b.join(k.config(false), None, None).await.unwrap().changed);
            assert_eq!(live_ids(&b), s_ids.iter().map(|t| t.0).collect());
            assert_eq!(b.snapshot().meta, s.snapshot().meta);
            assert_eq!(versions(&k).await, before, "sqlite={sqlite}");
            assert_clean(&dir);
            // It works as any other device from here on.
            let mine = add(&b, "from b").await;
            assert!(b.sync(k.config(false)).await.unwrap().sent);
            s.sync(k.config(false)).await.unwrap();
            assert!(live_ids(&s).contains(&mine.0));
        }
    }

    /// A deleted task is still a record of this device: it goes along.
    #[cfg(feature = "native")]
    #[tokio::test]
    async fn a_device_with_only_trash_keeps_it() {
        let Some(srv) = crate::test_support::spawn_velvet_server() else {
            return;
        };
        let (k, s, s_ids) = account(&srv).await;
        let (_dir, b) = device(true).await;
        let gone = add(&b, "gone").await;
        b.exec(Command::DeleteTask { id: gone }).await.unwrap();
        b.join(k.config(false), None, None).await.unwrap();
        assert_eq!(live_ids(&b), s_ids.iter().map(|t| t.0).collect());
        s.sync(k.config(false)).await.unwrap();
        assert!(s.snapshot().tasks.contains_key(&gone));
    }

    /// The sign-in also asks a device whose tasks are all on the server
    /// already (an older key's copy of them). "Keep the server's" then
    /// discards its unsent edits too, instead of uploading its copies.
    #[cfg(feature = "native")]
    #[tokio::test]
    async fn keep_remote_discards_edits_to_tasks_the_server_has() {
        let Some(srv) = crate::test_support::spawn_velvet_server() else {
            return;
        };
        for sqlite in [false, true] {
            let (k, s, s_ids) = account(&srv).await;
            let (_dir, b) = device(sqlite).await;
            b.join(k.config(false), None, None).await.unwrap();
            let id = s_ids[0];
            let title = |e: &Engine| e.snapshot().tasks[&id].title.clone();
            let before = title(&s);
            b.exec(Command::UpdateTask {
                id,
                patch: crate::TaskPatch {
                    title: Some("old copy".into()),
                    ..Default::default()
                },
            })
            .await
            .unwrap();
            let last = Some(Uuid::new_v4());
            b.join(k.config(false), last, Some(JoinMode::KeepRemote))
                .await
                .unwrap();
            assert_eq!(title(&b), before, "sqlite={sqlite}");
            s.sync(k.config(false)).await.unwrap();
            assert_eq!(title(&s), before, "sqlite={sqlite}");
        }
    }

    #[cfg(feature = "native")]
    #[tokio::test]
    async fn merge_retry_after_failed_sync_step_converges() {
        let Some(srv) = crate::test_support::spawn_velvet_server() else {
            return;
        };
        let (k, s, s_ids) = account(&srv).await;
        let (_dir, b) = device(true).await;
        let mine = add(&b, "mine").await;
        b.exec(Command::CreateList {
            name: "Home".into(),
        })
        .await
        .unwrap();
        // The probe succeeds, the fix-up commits, then the sync step fails.
        let err = b
            .join_failing_at(k.config(false), None, Some(JoinMode::Merge), "before_sync")
            .await
            .unwrap_err();
        assert!(err.to_string().contains("injected"));
        assert!(live_ids(&b).contains(&mine.0));
        b.join(k.config(false), None, Some(JoinMode::Merge))
            .await
            .unwrap();
        s.sync(k.config(false)).await.unwrap();
        let expect: BTreeSet<_> = s_ids.iter().map(|t| t.0).chain([mine.0]).collect();
        assert_eq!(live_ids(&b), expect);
        assert_eq!(live_ids(&s), expect);
        assert_eq!(b.snapshot().meta.my_tasks_name.as_deref(), Some("Server"));
    }

    #[cfg(feature = "native")]
    fn api(a: &Account) -> crate::account::AccountApi<crate::account::ReqwestHttp> {
        crate::account::AccountApi::new(
            a.server.clone(),
            crate::account::ReqwestHttp::new().unwrap(),
        )
    }

    #[cfg(feature = "native")]
    async fn retitle(e: &Engine, id: TaskId, title: &str) {
        e.exec(Command::UpdateTask {
            id,
            patch: crate::TaskPatch {
                title: Some(title.into()),
                ..Default::default()
            },
        })
        .await
        .unwrap();
    }

    #[cfg(feature = "native")]
    fn title(e: &Engine, id: TaskId) -> String {
        e.snapshot().tasks[&id].title.clone()
    }

    /// `modified` has one-second resolution: edits that must be ordered are
    /// a second apart.
    #[cfg(feature = "native")]
    async fn tick() {
        tokio::time::sleep(Duration::from_millis(1100)).await;
    }

    #[cfg(feature = "native")]
    #[tokio::test]
    async fn rejoin_after_rotation_keeps_unsynced_edits() {
        let Some(srv) = crate::test_support::spawn_velvet_server() else {
            return;
        };
        let a = Account::new(&srv).await;
        let b = a.device().await;
        let ea = Engine::open_in_memory(cfg()).await.unwrap();
        let (dir, eb) = device(true).await;
        let shared = add(&ea, "shared").await;
        let other = add(&ea, "other").await;
        ea.sync(a.config(false)).await.unwrap();
        eb.sync(b.config(false)).await.unwrap();
        tick().await;
        // B, offline: an edit that never synced.
        retitle(&eb, shared, "from B").await;

        // A replaces the key: uploads to the pending id, then commits.
        let pending = api(&a).rotate_begin(&a.session, &a.password).await.unwrap();
        let new_key = crate::key::EncryptionKey::generate();
        let up = SyncConfig::session(
            &a.server,
            &a.session,
            pending,
            &new_key,
            crate::key::KeyFormat::Raw,
            false,
        );
        ea.upload_to_server(up).await.unwrap();
        let (client_id, format) = api(&a)
            .rotate_commit(&a.session, &a.password)
            .await
            .unwrap();
        assert_eq!(client_id, pending);
        let rotated = Account {
            client_id,
            key: new_key,
            format,
            ..a.clone()
        };

        // The old id was emptied on purpose: nothing goes there again.
        let e = eb.sync_own(b.config(false)).await.unwrap_err();
        assert_eq!(e, VelvetError::SignedOut);
        // B's session was revoked: it signs in again and rejoins.
        let b2 = rotated.device().await;
        let old = SyncConfig {
            client_id: a.client_id,
            ..b2.config(false)
        };
        let e = eb.sync_own(old).await.unwrap_err();
        assert_eq!(e.kind(), "sync_rejected", "{e:?}");
        let out = eb.rejoin(b2.config(false)).await.unwrap();
        assert_eq!(out.put_back, 1);
        assert_eq!(title(&eb, shared), "from B");
        assert_eq!(title(&eb, other), "other");
        assert_eq!(eb.local_operations_for_test().await, 0);
        assert_clean(&dir);
        // B's edit is on the server: A gets it.
        ea.sync(rotated.config(false)).await.unwrap();
        assert_eq!(title(&ea, shared), "from B");
        assert_eq!(live_ids(&ea), live_ids(&eb));
        // And B keeps syncing normally.
        retitle(&eb, other, "later").await;
        eb.sync(b2.config(false)).await.unwrap();
        ea.sync(rotated.config(false)).await.unwrap();
        assert_eq!(title(&ea, other), "later");
    }

    /// Rejoin combines with the same tasks only: an account holding none of
    /// the tasks this device synced (another account, or one deleted and
    /// recreated) is refused, and the replica stays as it was.
    #[cfg(feature = "native")]
    #[tokio::test]
    async fn rejoin_refuses_an_account_with_other_tasks() {
        let Some(srv) = crate::test_support::spawn_velvet_server() else {
            return;
        };
        let mine = Account::new(&srv).await;
        let (dir, e) = device(true).await;
        let synced = add(&e, "synced").await;
        e.sync(mine.config(false)).await.unwrap();
        tick().await;
        // Offline: an edit and a new task.
        retitle(&e, synced, "edited").await;
        add(&e, "offline").await;
        let ids = live_ids(&e);
        let ops = e.local_operations_for_test().await;
        assert!(ops > 0);

        let other = Account::new(&srv).await;
        let o = Engine::open_in_memory(cfg()).await.unwrap();
        add(&o, "someone else's").await;
        o.sync(other.config(false)).await.unwrap();
        let server_before = probe_remote(&other.config(false)).await.unwrap();

        for refused in [
            e.rejoin(other.config(false)).await.unwrap_err(),
            e.join(other.config(false), None, Some(JoinMode::Rejoin))
                .await
                .unwrap_err(),
        ] {
            assert!(crate::join::is_other_tasks(&refused), "{refused:?}");
            assert_eq!(live_ids(&e), ids);
            assert_eq!(title(&e, synced), "edited");
            assert_eq!(e.local_operations_for_test().await, ops);
            assert_clean(&dir);
        }
        assert_eq!(
            probe_remote(&other.config(false)).await.unwrap(),
            server_before
        );
        // Still syncs its own account, the edits included.
        e.sync(mine.config(false)).await.unwrap();
        assert_eq!(e.local_operations_for_test().await, 0);

        // A device with no synced task (only offline ones) rejoins.
        let (_d2, fresh) = device(true).await;
        let new = add(&fresh, "new here").await;
        fresh.rejoin(other.config(false)).await.unwrap();
        assert!(live_ids(&fresh).contains(&new.0));
        assert_eq!(live_ids(&fresh).len(), 2);
    }

    #[cfg(feature = "native")]
    #[tokio::test]
    async fn history_mismatch_then_rejoin() {
        use crate::test_support::spawn_velvet_server;
        let (Some(s1), Some(s2)) = (spawn_velvet_server(), spawn_velvet_server()) else {
            return;
        };
        let a = Account::new(&s1).await;
        let b = a.device().await;
        let ea = Engine::open_in_memory(cfg()).await.unwrap();
        let (dir, eb) = device(true).await;
        let by_b = add(&ea, "B edits").await;
        let by_a = add(&ea, "A edits").await;
        let gone = add(&ea, "gone").await;
        ea.sync(a.config(false)).await.unwrap();
        eb.sync(b.config(false)).await.unwrap();
        ea.exec(Command::DeleteTask { id: gone }).await.unwrap();
        ea.sync(a.config(false)).await.unwrap();
        eb.sync(b.config(false)).await.unwrap();
        assert!(!live_ids(&eb).contains(&gone.0));
        tick().await;
        retitle(&eb, by_b, "from B").await; // offline
        tick().await;
        retitle(&ea, by_a, "from A").await; // newer, then A moves

        // A's move flow: upload to an account with the same key on server 2.
        let a2 = a.on(&s2).await;
        ea.upload_to_server(a2.config(false)).await.unwrap();

        let b2 = a2.device().await;
        let err = eb.sync(b2.config(false)).await.unwrap_err();
        assert!(matches!(err, VelvetError::HistoryMismatch(_)), "{err:?}");
        let out = eb
            .join(b2.config(false), Some(a.client_id), Some(JoinMode::Rejoin))
            .await
            .unwrap();
        assert!(out.sent);
        assert_eq!(title(&eb, by_b), "from B");
        assert_eq!(title(&eb, by_a), "from A");
        let expect = BTreeSet::from([by_a.0, by_b.0]);
        assert_eq!(live_ids(&eb), expect);
        assert_clean(&dir);
        ea.sync(a2.config(false)).await.unwrap();
        assert_eq!(title(&ea, by_b), "from B");
        assert_eq!(title(&ea, by_a), "from A");
        // No delete came back.
        assert_eq!(live_ids(&ea), expect);
    }

    #[cfg(feature = "native")]
    #[tokio::test]
    async fn clear_empties_the_replica() {
        use crate::test_support::{Fault, fault_proxy, spawn_velvet_server};
        let Some(srv) = spawn_velvet_server() else {
            return;
        };
        for sqlite in [false, true] {
            let (dir, e) = device(sqlite).await;
            add(&e, "one").await;
            add(&e, "two").await;
            // An upload whose answer is lost.
            let target = Account::new(&srv).await;
            let proxy = fault_proxy(&srv.url);
            let via = crate::sync::ServerUrl::parse(&proxy.url).unwrap();
            proxy.fail("add-version", Fault::LoseReply);
            let up = || {
                SyncConfig::session(
                    &via,
                    &target.session,
                    target.client_id,
                    &target.key,
                    target.format,
                    false,
                )
            };
            e.upload_to_server(up()).await.unwrap_err();
            proxy.heal();
            assert!(e.check_join(up(), None).await.unwrap().same_account);
            let before = e.revision();
            e.clear().await.unwrap();
            assert!(e.snapshot().tasks.is_empty(), "sqlite: {sqlite}");
            assert!(e.revision() > before, "sqlite: {sqlite}");
            assert_clean(&dir);
            // Still usable, and what comes next isn't that upload's.
            add(&e, "again").await;
            assert_eq!(e.snapshot().tasks.len(), 1);
            let check = e.check_join(up(), None).await.unwrap();
            assert!(check.ask && !check.same_account, "sqlite: {sqlite}");
            if let Some(dir) = &dir {
                close_engine(e).await;
                let e = Engine::open_sqlite(dir.path().to_path_buf(), cfg())
                    .await
                    .unwrap();
                assert_eq!(e.snapshot().tasks.len(), 1);
                close_engine(e).await;
            }
        }
    }

    /// A failed upload changes nothing on the device, not even what is unsent,
    /// and holds no session.
    #[cfg(feature = "native")]
    #[tokio::test]
    async fn a_failed_upload_leaves_the_device_as_it_was() {
        use crate::test_support::{Fault, fault_proxy, spawn_velvet_server};
        let Some(srv) = spawn_velvet_server() else {
            return;
        };
        let (a, b) = (Account::new(&srv).await, Account::new(&srv).await);
        let (dir, e) = device(true).await;
        add(&e, "one").await;
        e.sync(a.config(false)).await.unwrap();
        for unsent in [false, true] {
            if unsent {
                add(&e, "two").await;
            }
            let (ops, before) = (e.local_operations_for_test().await, e.snapshot());
            assert_eq!(ops > 0, unsent);
            let proxy = fault_proxy(&srv.url);
            proxy.fail("add-version", Fault::Refuse);
            let to = SyncConfig::session(
                &crate::sync::ServerUrl::parse(&proxy.url).unwrap(),
                &b.session,
                b.client_id,
                &b.key,
                b.format,
                false,
            );
            e.upload_to_server(to.clone()).await.unwrap_err();
            let last = Some(a.client_id);
            e.join(to.clone(), last, None).await.unwrap_err();
            e.rejoin(to).await.unwrap_err();
            assert_eq!(e.local_operations_for_test().await, ops);
            assert_eq!(*e.snapshot(), *before);
            assert_clean(&dir);
            let journal = dir.as_ref().unwrap().path().join(JOURNAL_FILE);
            let journal = std::fs::read_to_string(journal).unwrap();
            assert!(!journal.contains(b.session.as_str()));
            e.sync(a.config(false)).await.unwrap();
        }
    }

    #[cfg(feature = "native")]
    #[tokio::test]
    async fn rejoin_fills_an_empty_account() {
        let Some(srv) = crate::test_support::spawn_velvet_server() else {
            return;
        };
        let a = Account::new(&srv).await;
        let (dir, e) = device(true).await;
        add(&e, "one").await;
        e.sync(a.config(false)).await.unwrap();
        let empty = Account::new(&srv).await;
        e.rejoin(empty.config(false)).await.unwrap();
        let there = probe_remote(&empty.config(false)).await.unwrap();
        assert_eq!(there.record_uuids, live_ids(&e).into_iter().collect());
        assert_clean(&dir);
    }

    // ---- a server that lost what was synced ----

    /// An account whose server was restored to before its key was replaced:
    /// `a` and `c` have the new key, `b` is on the restored server with the old
    /// one and wrote to it since.
    #[cfg(feature = "native")]
    struct RestoredKey {
        _srv: (VelvetServer, VelvetServer, Option<tempfile::TempDir>),
        /// The account on the restored server, under the old key.
        old: Account,
        /// What `a` and `c` have.
        new: Account,
        a: Engine,
        b: Engine,
        c: Engine,
    }

    #[cfg(feature = "native")]
    async fn restored_key() -> Option<RestoredKey> {
        let mut srv = crate::test_support::spawn_velvet_server()?;
        let k = Account::new(&srv).await;
        let (dir_a, a) = device(true).await;
        let b = Engine::open_in_memory(cfg()).await.unwrap();
        let c = Engine::open_in_memory(cfg()).await.unwrap();
        let gone = add(&a, "T1").await;
        let both = add(&a, "T2").await;
        a.sync(k.config(false)).await.unwrap();
        b.sync(k.config(false)).await.unwrap();
        let backup = srv.backup();
        // Has the account as it is now, and gets the tasks as of now.
        let mut restored = crate::test_support::spawn_velvet_server_with_accounts_of(&srv)?;
        restored.restore(&backup);

        a.exec(Command::DeleteTask { id: gone }).await.unwrap();
        let new = replace_key(&a, &k).await;
        // `c` joins only now.
        c.join(new.config(false), None, None).await.unwrap();
        retitle(&a, both, "T2 by a").await;
        add(&a, "T3").await;
        a.sync(new.config(false)).await.unwrap();
        add(&c, "from c").await;
        c.sync(new.config(false)).await.unwrap();

        let old = k.moved_to(&restored);
        tick().await;
        retitle(&b, both, "T2 by b").await;
        add(&b, "from b").await;
        b.sync_own(old.config(false)).await.unwrap();
        let new = new.moved_to(&restored);
        let _srv = (srv, restored, dir_a);
        Some(RestoredKey {
            _srv,
            old,
            new,
            a,
            b,
            c,
        })
    }

    /// Replaces the key of `k` on `e`.
    #[cfg(feature = "native")]
    async fn replace_key(e: &Engine, k: &Account) -> Account {
        let cfg = k.config(false);
        let p = crate::rotation::prepare(e, &api(k), &k.session, &k.password, &cfg).await;
        let p = p.unwrap().pending;
        let done = api(k).rotate_commit(&k.session, &k.password).await;
        let (client_id, format) = done.unwrap();
        let new = Account {
            client_id,
            key: p.key,
            format,
            ..k.clone()
        };
        e.rejoin(new.config(false)).await.unwrap();
        new
    }

    /// Signs in with the password, as an app does: puts the account back when
    /// the server has it as it was before this device's key, then joins.
    #[cfg(feature = "native")]
    async fn signs_in(e: &Engine, has: &Account) -> Result<Account> {
        let signed = has.device().await;
        let me = api(&signed).me(&signed.session).await?;
        let mut now = Account {
            client_id: me.client_id,
            ..signed
        };
        let last = Some(has.client_id);
        if me.client_id != has.client_id && e.knows_account(me.client_id, last).await? {
            let refused = VelvetError::SyncRejected("no".into());
            let (api_now, id) = (api(&now), has.client_id);
            let why =
                crate::problem::why_sync_failed(e, &api_now, &now.session, id, (&refused).into());
            let why = why.await;
            assert!(why.restored && why.account_now == Some(me.client_id));
            let (api, cfg) = (api(&now), now.config(false));
            let done = crate::rotation::put_back(
                e,
                &api,
                &now.session,
                &now.password,
                &cfg,
                has.client_id,
            )
            .await?;
            (now.client_id, now.format) = done;
        }
        e.join(now.config(false), Some(has.client_id), None).await?;
        Ok(now)
    }

    #[cfg(feature = "native")]
    fn live_titles(e: &Engine) -> Vec<String> {
        let all = e.snapshot();
        let live = all.tasks.values();
        let live = live.filter(|t| t.status != crate::model::TaskStatus::Deleted);
        let mut titles: Vec<_> = live.map(|t| t.title.clone()).collect();
        titles.sort();
        titles
    }

    /// The account goes on under the new key, with everything from both sides,
    /// whoever comes back first and in whichever way.
    #[cfg(feature = "native")]
    #[tokio::test]
    async fn a_restore_to_before_a_new_key() {
        for (c_first, b_rejoins) in [(false, true), (true, false)] {
            let Some(RestoredKey {
                _srv,
                old,
                new,
                a,
                b,
                c,
            }) = restored_key().await
            else {
                return;
            };
            // Never had the newer key, so it can't tell, and nothing happens.
            assert!(!b.knows_account(new.client_id, None).await.unwrap());
            for e in [&a, &c] {
                assert!(e.knows_account(old.client_id, None).await.unwrap());
            }
            let (first, then) = if c_first { (&c, &a) } else { (&a, &c) };
            let now = signs_in(first, &new).await.unwrap();
            assert!(![old.client_id, new.client_id].contains(&now.client_id));
            // It knows both, whichever a backup has.
            for id in [old.client_id, new.client_id] {
                let last = Some(now.client_id);
                assert!(first.knows_account(id, last).await.unwrap());
            }
            // The next one finds it done.
            assert_eq!(signs_in(then, &new).await.unwrap().client_id, now.client_id);
            // Signed out by it, and has to enter the current key.
            let e = b.sync_own(old.config(false)).await.unwrap_err();
            assert_eq!(e, VelvetError::SignedOut);
            let with_new = now.device().await.config(false);
            match b_rejoins {
                true => assert!(b.rejoin(with_new.clone()).await.unwrap().put_back > 0),
                false => {
                    let last = Some(old.client_id);
                    assert!(!b.check_join(with_new.clone(), last).await.unwrap().ask);
                    b.join(with_new.clone(), last, None).await.unwrap();
                }
            }
            for e in [&a, &c, &b] {
                e.sync_own(with_new.clone()).await.unwrap();
            }
            a.sync_own(with_new.clone()).await.unwrap();
            let n = Engine::open_in_memory(cfg()).await.unwrap();
            n.join(with_new, None, None).await.unwrap();
            for e in [&a, &b, &c, &n] {
                assert_eq!(live_titles(e), ["T2 by b", "T3", "from b", "from c"]);
            }
        }
    }

    /// The next key change is a normal one. But an account that got a copy of the
    /// tasks is another one.
    #[cfg(feature = "native")]
    #[tokio::test]
    async fn a_new_key_after_a_restore_is_a_normal_one() {
        let Some(RestoredKey {
            _srv, new, a, c, ..
        }) = restored_key().await
        else {
            return;
        };
        let now = signs_in(&a, &new).await.unwrap();
        signs_in(&c, &new).await.unwrap();
        a.sync_own(now.config(false)).await.unwrap();
        let t3 = a
            .snapshot()
            .tasks
            .values()
            .find(|t| t.title == "T3")
            .unwrap()
            .id;
        a.exec(Command::DeleteTask { id: t3 }).await.unwrap();
        let next = replace_key(&a, &now).await;
        c.rejoin(next.device().await.config(false)).await.unwrap();
        assert_eq!(live_titles(&c), live_titles(&a));
        assert!(!live_titles(&c).contains(&"T3".to_string()));

        let other = Account::new(&_srv.1).await;
        a.upload_to_server(other.config(false)).await.unwrap();
        let check = c.check_join(other.device().await.config(false), Some(next.client_id));
        assert!(!check.await.unwrap().same_account);
    }

    /// What `b` sent to the restored server is only on `b`, which doesn't know
    /// that. It isn't taken for deleted, whatever happened to the key since.
    #[cfg(feature = "native")]
    #[tokio::test]
    async fn new_keys_after_a_restore() {
        let Some(RestoredKey {
            _srv,
            old,
            new,
            a,
            b,
            c,
        }) = restored_key().await
        else {
            return;
        };
        let mut now = signs_in(&a, &new).await.unwrap();
        for _ in 0..2 {
            now = replace_key(&a, &now).await;
        }
        let with_new = now.device().await.config(false);
        let last = Some(old.client_id);
        b.join(with_new.clone(), last, None).await.unwrap();
        c.rejoin(with_new.clone()).await.unwrap();
        for e in [&a, &b, &c] {
            e.sync_own(with_new.clone()).await.unwrap();
            assert_eq!(live_titles(e), ["T2 by b", "T3", "from b", "from c"]);
        }
    }

    /// A device that was away for three new keys: its changes are kept, and what
    /// was deleted meanwhile stays deleted, also if Taskwarrior purged it.
    #[cfg(feature = "native")]
    #[tokio::test]
    async fn a_device_that_missed_three_new_keys() {
        let Some(srv) = crate::test_support::spawn_velvet_server() else {
            return;
        };
        let first = Account::new(&srv).await;
        let (_dir, b) = device(true).await;
        let a = Engine::open_in_memory(cfg()).await.unwrap();
        let mut ids = Vec::new();
        for t in ["edited", "purged", "gone 1", "gone 2", "gone 3"] {
            ids.push(add(&a, t).await);
        }
        a.sync(first.config(false)).await.unwrap();
        b.sync(first.config(false)).await.unwrap();
        a.exec(Command::DeleteTask { id: ids[1] }).await.unwrap();
        a.sync(first.config(false)).await.unwrap();
        purge(&first, ids[1]).await;
        tick().await;
        retitle(&b, ids[0], "edited by b").await;
        add(&b, "from b").await;
        let mut now = first.clone();
        for gone in &ids[2..] {
            a.exec(Command::DeleteTask { id: *gone }).await.unwrap();
            now = replace_key(&a, &now).await;
        }
        let with_new = now.device().await.config(false);
        let n = Engine::open_in_memory(cfg()).await.unwrap();
        n.join(with_new.clone(), None, None).await.unwrap();
        let out = b.rejoin(with_new.clone()).await.unwrap();
        assert_eq!((out.put_back, out.left_out), (2, 0));
        for e in [&a, &n, &b] {
            e.sync_own(with_new.clone()).await.unwrap();
            assert_eq!(live_titles(e), ["edited by b", "from b"]);
        }
    }

    /// As Taskwarrior does it: the record goes, and nothing says when.
    #[cfg(feature = "native")]
    async fn purge(k: &Account, id: TaskId) {
        use taskchampion::{Operations, Replica, storage::inmemory::InMemoryStorage};
        let mut tw = Replica::new(InMemoryStorage::new());
        let server = &mut crate::sync::connect(&k.config(false)).await.unwrap();
        tw.sync(server, true).await.unwrap();
        let mut ops = Operations::new();
        let mut data = tw.get_task_data(id.0).await.unwrap().unwrap();
        data.delete(&mut ops);
        tw.commit_operations(ops).await.unwrap();
        tw.sync(server, true).await.unwrap();
    }

    /// Stopped at each step, by a failure or for good: signing in again ends it.
    #[cfg(feature = "native")]
    #[tokio::test]
    async fn a_put_back_that_stops_starts_over() {
        use crate::test_support::{Fault, fault_proxy};
        for (route, fault) in [
            ("rotate/begin", Fault::Refuse),
            ("add-version", Fault::Refuse),
            ("rotate/commit", Fault::Refuse),
            ("rotate/commit", Fault::LoseReply),
        ] {
            let Some(RestoredKey {
                _srv,
                old,
                new,
                a,
                b,
                ..
            }) = restored_key().await
            else {
                return;
            };
            let before = live_titles(&a);
            let proxy = fault_proxy(&_srv.1.url);
            proxy.fail(route, fault);
            let through = Account {
                server: crate::sync::ServerUrl::parse(&proxy.url).unwrap(),
                ..new.clone()
            };
            let first = signs_in(&a, &through).await;
            assert_eq!(first.is_ok(), matches!(fault, Fault::LoseReply), "{route}");
            assert_eq!(live_titles(&a), before);
            if first.is_err() {
                // The other device isn't held up.
                b.sync_own(old.config(false)).await.unwrap();
            }
            proxy.heal();
            let now = signs_in(&a, first.as_ref().unwrap_or(&new)).await.unwrap();
            b.rejoin(now.device().await.config(false)).await.unwrap();
            a.sync_own(now.config(false)).await.unwrap();
            assert_eq!(live_titles(&a), live_titles(&b), "{route}");
            assert_eq!(live_titles(&a), ["T2 by b", "T3", "from b"], "{route}");
        }
    }

    /// Two devices put it back at once: the later one goes through, and the
    /// other combines when it signs in again.
    #[cfg(feature = "native")]
    #[tokio::test]
    async fn two_devices_put_it_back_at_once() {
        let Some(RestoredKey {
            _srv,
            old,
            new,
            a,
            c,
            ..
        }) = restored_key().await
        else {
            return;
        };
        let (at_a, at_c) = (old.device().await, old.device().await);
        let begun = api(&at_a).rotate_begin(&at_a.session, &old.password).await;
        let up = |id| {
            SyncConfig::session(
                &new.server,
                &at_a.session,
                id,
                &new.key,
                crate::key::KeyFormat::Raw,
                false,
            )
        };
        let begun = begun.unwrap();
        let before = &[new.client_id];
        let upload = async || crate::rotation::upload_own(&a, before, &up(begun)).await;
        upload().await.unwrap();
        // The other one begins before this one commits.
        let theirs = api(&at_c).rotate_begin(&at_c.session, &old.password).await;
        theirs.unwrap();
        assert_eq!(upload().await.unwrap_err().kind(), "sync_rejected");
        let pending = crate::rotation::PendingKey {
            client_id: begun,
            old_client_id: old.client_id,
            key: new.key.clone(),
        };
        let lost =
            crate::rotation::commit(&api(&at_a), &at_a.session, &old.password, &pending).await;
        assert!(
            matches!(lost, crate::rotation::Committed::Dropped(_)),
            "{lost:?}"
        );
        // Still there: the first one's failure didn't drop it.
        let e = api(&at_c).rotate_commit(&at_c.session, &old.password).await;
        assert!(format!("{:?}", e.unwrap_err()).contains("rotation_incomplete"));
        let now = signs_in(&c, &new).await.unwrap();
        signs_in(&a, &new).await.unwrap();
        c.sync_own(now.config(false)).await.unwrap();
        assert_eq!(live_titles(&a), live_titles(&c));
        assert_eq!(live_titles(&a), ["T2 by a", "T3", "from c"]);
    }

    /// A key is only replaced with all that is known about the account: when a
    /// part of its history can't be read, the old key stays in use.
    #[cfg(feature = "native")]
    #[tokio::test]
    async fn a_new_key_needs_the_whole_history() {
        use crate::test_support::{Fault, fault_proxy};
        let Some(srv) = crate::test_support::spawn_velvet_server() else {
            return;
        };
        let k = Account::new(&srv).await;
        let a = Engine::open_in_memory(cfg()).await.unwrap();
        // Enough for a snapshot, so that the tasks can be had without it.
        for n in 0..27 {
            add(&a, &format!("T{n}")).await;
            a.sync(k.config(false)).await.unwrap();
        }
        let proxy = fault_proxy(&srv.url);
        let through = Account {
            server: crate::sync::ServerUrl::parse(&proxy.url).unwrap(),
            ..k.clone()
        };
        proxy.fail("get-child-version/00000000-", Fault::Refuse);
        let old = through.config(false);
        let e = crate::rotation::prepare(&a, &api(&through), &k.session, &k.password, &old)
            .await
            .unwrap_err();
        assert_eq!(e.stage, crate::rotation::PrepareStage::Read);
        assert!(!e.stage.begun(), "nobody else was held up");
        // A version that can't be decrypted: trying again won't help.
        for fault in [Fault::GarbleFirst, Fault::GarbleLast] {
            proxy.heal();
            proxy.fail("get-child-version/00000000-", fault);
            let e = crate::rotation::prepare(&a, &api(&through), &k.session, &k.password, &old)
                .await
                .unwrap_err();
            assert!(!e.stage.begun());
            let says = "Part of this account's history on the server can't be read, so its key can't be replaced. Your old key keeps working.";
            assert_eq!(e.error.to_string(), says);
        }
        add(&a, "after").await;
        a.sync(k.config(false)).await.unwrap();
        proxy.heal();
        // What another device sends until the server refuses it is in it too.
        let b = Engine::open_in_memory(cfg()).await.unwrap();
        b.sync(k.config(false)).await.unwrap();
        add(&b, "just before").await;
        let (reached, is_reached) = oneshot::channel();
        let (go, goes) = std::sync::mpsc::channel();
        proxy.before("rotate/begin", move || {
            reached.send(()).unwrap();
            goes.recv().unwrap();
        });
        futures::join!(replace_key(&a, &through), async {
            is_reached.await.unwrap();
            b.sync(k.config(false)).await.unwrap();
            go.send(()).unwrap();
        });
        assert_eq!(live_titles(&a).len(), 29);
    }

    /// Requests that fail while the key is replaced cost nothing: a change
    /// that another device made offline still counts as later than the one
    /// before it, though the task was changed otherwise since.
    #[cfg(feature = "native")]
    #[tokio::test]
    async fn failed_requests_during_a_new_key_cost_nothing() {
        let Some(srv) = crate::test_support::spawn_velvet_server() else {
            return;
        };
        let k = Account::new(&srv).await;
        let a = Engine::open_in_memory(cfg()).await.unwrap();
        let b = Engine::open_in_memory(cfg()).await.unwrap();
        let id = add(&a, "before").await;
        a.sync(k.config(false)).await.unwrap();
        b.sync(k.config(false)).await.unwrap();
        tick().await;
        retitle(&b, id, "by b").await;
        tick().await;
        let star = crate::TaskPatch {
            starred: Some(true),
            ..Default::default()
        };
        let star = Command::UpdateTask { id, patch: star };
        a.exec(star).await.unwrap();
        for n in 0..27 {
            add(&a, &format!("T{n}")).await;
            a.sync(k.config(false)).await.unwrap();
        }
        let proxy = crate::test_support::fault_proxy(&srv.url);
        let through = Account {
            server: crate::sync::ServerUrl::parse(&proxy.url).unwrap(),
            ..k.clone()
        };
        for _ in 0..2 {
            proxy.refuse_once("get-child-version/00000000-");
        }
        let now = replace_key(&a, &through).await;
        assert!(proxy.refused());
        let with_new = now.device().await.config(false);
        let last = Some(k.client_id);
        b.join(with_new.clone(), last, None).await.unwrap();
        a.sync_own(with_new).await.unwrap();
        assert_eq!(
            (title(&a, id), title(&b, id)),
            ("by b".into(), "by b".into())
        );
    }

    /// Two accounts that share tasks, by a merge or an upload, are still two:
    /// a new key of one doesn't make the other's devices take it for theirs.
    #[cfg(feature = "native")]
    #[tokio::test]
    async fn a_merge_doesnt_make_two_accounts_one() {
        for merge in [true, false] {
            let Some(srv) = crate::test_support::spawn_velvet_server() else {
                return;
            };
            let (x, y) = (Account::new(&srv).await, Account::new(&srv).await);
            let open = || Engine::open_in_memory(cfg());
            let (of_x, (_dir, moves)) = (open().await.unwrap(), device(true).await);
            add(&of_x, "x").await;
            of_x.sync(x.config(false)).await.unwrap();
            let x = replace_key(&of_x, &x).await;
            moves.join(x.config(false), None, None).await.unwrap();
            if merge {
                let of_y = open().await.unwrap();
                add(&of_y, "y").await;
                of_y.sync(y.config(false)).await.unwrap();
                let (last, mode) = (Some(x.client_id), Some(JoinMode::Merge));
                moves.join(y.config(false), last, mode).await.unwrap();
            } else {
                moves.upload_to_server(y.config(false)).await.unwrap();
            }
            let y = replace_key(&moves, &y).await;
            let before = live_titles(&of_x);
            let last = Some(x.client_id);
            add(&of_x, "x, later").await;
            let check = of_x.check_join(y.config(false), last).await.unwrap();
            assert!(check.ask && !check.same_account, "merge: {merge}");
            let e = of_x.join(y.config(false), last, None).await;
            assert!(is_choose_join(&e.unwrap_err()));
            assert_eq!(live_titles(&of_x).len(), before.len() + 1);
            // Nor the other way round.
            assert!(!moves.knows_account(x.client_id, None).await.unwrap());
        }
    }

    /// Without its journal, a device reads the versions again after a sync.
    #[cfg(feature = "native")]
    #[tokio::test]
    async fn a_lost_journal_is_read_again() {
        let Some(srv) = crate::test_support::spawn_velvet_server() else {
            return;
        };
        let k = Account::new(&srv).await;
        let (dir, a) = device(true).await;
        let path = dir.as_ref().unwrap().path().to_path_buf();
        for n in 0..5 {
            add(&a, &format!("T{n}")).await;
            a.sync(k.config(false)).await.unwrap();
        }
        let thread = a.take_thread_for_test();
        drop(a);
        thread.unwrap().join().unwrap();
        std::fs::remove_file(path.join(JOURNAL_FILE)).unwrap();
        let a = Engine::open_sqlite(path.clone(), cfg()).await.unwrap();
        assert!(!a.knows_account(k.client_id, None).await.unwrap());
        a.sync(k.config(false)).await.unwrap();
        a.finish_reading(Duration::from_secs(10)).await;
        assert!(a.knows_account(k.client_id, None).await.unwrap());
        let read = std::fs::read_to_string(path.join(JOURNAL_FILE)).unwrap();
        assert!(read.contains(&uuid::Uuid::nil().to_string()), "{read}");
    }

    /// Over the real server and every native storage; the cases are in
    /// `store::restore_tests`.
    #[cfg(feature = "native")]
    #[tokio::test]
    async fn sync_own_puts_back_what_the_server_lost() {
        for sqlite in [false, true] {
            for emptied in [false, true] {
                let Some(mut srv) = crate::test_support::spawn_velvet_server() else {
                    return;
                };
                let k = Account::new(&srv).await;
                let (dir_a, a) = device(sqlite).await;
                let (_dir_b, b) = device(sqlite).await;
                add(&a, "T1").await;
                a.sync(k.config(false)).await.unwrap();
                let backup = srv.backup();
                add(&a, "T2").await;
                a.sync(k.config(false)).await.unwrap();
                b.sync(k.config(false)).await.unwrap();
                add(&a, "T3").await;
                srv.restore(if emptied { &[] } else { &backup });

                // An ordinary sync refuses and changes nothing.
                let e = b.sync(k.config(false)).await.unwrap_err();
                let kind = ["history_mismatch", "unknown_account"][usize::from(emptied)];
                assert_eq!(e.kind(), kind);
                // Opened again in between: what it knows is on the disk.
                let b = match &_dir_b {
                    Some(dir) => {
                        let thread = b.take_thread_for_test();
                        drop(b);
                        thread.unwrap().join().unwrap();
                        assert!(dir.path().join(JOURNAL_FILE).exists());
                        Engine::open_sqlite(dir.path().to_path_buf(), cfg())
                            .await
                            .unwrap()
                    }
                    None => b,
                };
                let out = b.sync_own(k.config(false)).await.unwrap();
                assert_eq!((out.put_back, out.sent), (1 + usize::from(emptied), true));
                // As a device that signed in again: nothing is asked.
                let check = a.check_join(k.config(false), Some(k.client_id)).await;
                assert!(!check.unwrap().ask);
                let out = a.join(k.config(false), Some(k.client_id), None).await;
                assert_eq!(out.unwrap().put_back, 1);
                assert_eq!(b.sync_own(k.config(false)).await.unwrap().put_back, 0);
                assert_eq!(live_ids(&a), live_ids(&b));
                assert_eq!(live_ids(&a).len(), 3);
                assert_clean(&dir_a);
                // A new device gets it all.
                let c = Engine::open_in_memory(cfg()).await.unwrap();
                c.join(k.config(false), None, None).await.unwrap();
                assert_eq!(live_ids(&c), live_ids(&a));
            }
        }
    }

    /// An account that was deleted, or got a new key, isn't filled again: its
    /// devices are signed out, or it has another client id, and that asks.
    #[cfg(feature = "native")]
    #[tokio::test]
    async fn an_account_emptied_on_purpose_stays_empty() {
        let Some(srv) = crate::test_support::spawn_velvet_server() else {
            return;
        };
        let k = Account::new(&srv).await;
        let a = Engine::open_in_memory(cfg()).await.unwrap();
        add(&a, "T1").await;
        a.sync(k.config(false)).await.unwrap();
        srv.admin(&["delete", &k.email, "--yes"]);
        let e = a.sync_own(k.config(false)).await.unwrap_err();
        assert_eq!(e, VelvetError::SignedOut);
        // The same address again is another account: with tasks of its own it
        // is a question.
        let again = k.on(&srv).await;
        assert_ne!(again.client_id, k.client_id);
        let other = Engine::open_in_memory(cfg()).await.unwrap();
        add(&other, "other").await;
        other.sync(again.config(false)).await.unwrap();
        let check = a.check_join(again.config(false), Some(k.client_id)).await;
        assert!(check.unwrap().ask);
        let out = a.join(again.config(false), Some(k.client_id), None).await;
        assert_eq!(out, Err(VelvetError::InvalidInput(CHOOSE_JOIN.into())));
    }

    /// A replica that starts over leaves no journal of the old one behind.
    #[cfg(feature = "native")]
    #[tokio::test]
    async fn a_wipe_starts_a_new_journal() {
        let Some(srv) = crate::test_support::spawn_velvet_server() else {
            return;
        };
        let k = Account::new(&srv).await;
        let (dir, a) = device(true).await;
        let journal = dir.as_ref().unwrap().path().join(JOURNAL_FILE);
        add(&a, "T1").await;
        a.sync(k.config(false)).await.unwrap();
        assert!(std::fs::metadata(&journal).unwrap().len() > 0);
        a.clear().await.unwrap();
        assert!(!journal.exists());
        a.sync(k.config(false)).await.unwrap();
        assert_eq!(live_ids(&a).len(), 1);
        assert!(journal.exists());
        assert!(sqlite_data_files().contains(&JOURNAL_FILE.to_string()));
    }
}

#[cfg(all(test, target_arch = "wasm32"))]
mod wasm_tests {
    use super::*;
    use wasm_bindgen_test::*;

    wasm_bindgen_test_configure!(run_in_browser);

    #[wasm_bindgen_test]
    async fn wipe_indexeddb_deletes_and_recreates() {
        let name = format!("prio-wipe-{}", uuid::Uuid::new_v4());
        let cfg = || EngineConfig { tz: chrono_tz::UTC };
        let task = |t: &str| {
            Command::AddTask(NewTask {
                list: crate::ListKey::MyTasks,
                parent: None,
                title: t.into(),
                details: String::new(),
                when: None,
                deadline: None,
                starred: false,
                repeat: None,
                nag: None,
                priority: None,
                tags: vec![],
            })
        };
        let e = Engine::open_indexeddb(&name, cfg()).await.unwrap();
        e.exec(task("a")).await.unwrap();
        e.exec(task("b")).await.unwrap();
        e.clear().await.unwrap();
        assert!(e.snapshot().tasks.is_empty());
        e.exec(task("c")).await.unwrap();
        drop(e);
        let e = Engine::open_indexeddb(&name, cfg()).await.unwrap();
        let titles: Vec<_> = e
            .snapshot()
            .tasks
            .values()
            .map(|t| t.title.clone())
            .collect();
        assert_eq!(titles, vec!["c".to_string()]);
    }

    /// The journal in IndexedDB: kept when the page is opened again, added to,
    /// and gone with the tasks.
    #[wasm_bindgen_test]
    async fn the_journal_is_kept_in_indexeddb() {
        use crate::store::journal::{Entry, Slot};
        let name = format!("velvet-journal-{}", uuid::Uuid::new_v4());
        // The version `n + 1`, which goes on from `n`.
        let entry = |n: u128| {
            let id = uuid::Uuid::from_u128;
            Entry::new(None, id(n), vec![id(n + 1)], std::iter::empty())
        };
        for n in 0..3 {
            Slot::Idb(name.clone()).add(&[entry(n)]).await.unwrap();
        }
        let read = Slot::Idb(name.clone()).read().await.unwrap();
        assert_eq!(read, [entry(0), entry(1), entry(2)]);
        // Many are put together, without losing a version.
        let slot = Slot::Idb(name.clone());
        let many: Vec<_> = (3..503).map(entry).collect();
        slot.add(&many).await.unwrap();
        let read = slot.read().await.unwrap();
        assert_eq!((read.len(), read[0].versions.len()), (1, 503));
        slot.clear().await.unwrap();
        assert!(Slot::Idb(name).read().await.unwrap().is_empty());
    }

    async fn indexeddb_with_tasks(name: &str, titles: &[&str]) {
        let e = Engine::open_indexeddb(name, EngineConfig { tz: chrono_tz::UTC })
            .await
            .unwrap();
        for t in titles {
            e.exec(Command::AddTask(NewTask {
                list: crate::ListKey::MyTasks,
                parent: None,
                title: (*t).into(),
                details: String::new(),
                when: None,
                deadline: None,
                starred: false,
                repeat: None,
                nag: None,
                priority: None,
                tags: vec![],
            }))
            .await
            .unwrap();
        }
    }

    async fn indexeddb_titles(name: &str) -> Vec<String> {
        let e = Engine::open_indexeddb(name, EngineConfig { tz: chrono_tz::UTC })
            .await
            .unwrap();
        let mut v: Vec<_> = e
            .snapshot()
            .tasks
            .values()
            .map(|t| t.title.clone())
            .collect();
        v.sort();
        v
    }

    /// Copies the database `name` as 0.14.0 did when it began a wipe; `flag`
    /// until it was done.
    async fn backup_of_0_14(name: &str, flag: bool) {
        let factory = || idb::Factory::new().unwrap();
        let main = factory().open(name, None).unwrap().await.unwrap();
        let data = idb_wipe::dump(&main, None).await.unwrap();
        main.close();
        let stores: Vec<String> = data.iter().map(|(n, _)| n.clone()).collect();
        let bak = format!("{name}-wipe-bak");
        let mut req = factory().open(&bak, Some(1)).unwrap();
        req.on_upgrade_needed(move |ev| {
            use idb::event::DatabaseEvent;
            let db = ev.database().unwrap();
            for n in stores
                .iter()
                .map(String::as_str)
                .chain(["velvet_wipe_flag"])
            {
                db.create_object_store(n, idb::ObjectStoreParams::new())
                    .unwrap();
            }
        });
        let bak = req.await.unwrap();
        idb_wipe::fill(&bak, &data).await.unwrap();
        if flag {
            let (stores, mode) = (["velvet_wipe_flag"], idb::TransactionMode::ReadWrite);
            let tx = bak.transaction(&stores, mode).unwrap();
            let store = tx.object_store("velvet_wipe_flag").unwrap();
            let key = wasm_bindgen::JsValue::from_str("pending");
            store.put(&wasm_bindgen::JsValue::TRUE, Some(&key)).unwrap();
            tx.await.unwrap();
        }
        bak.close();
    }

    #[wasm_bindgen_test]
    async fn a_wipe_that_0_14_didnt_finish_is_undone_at_open() {
        let name = format!("velvet-wipe-crash-{}", uuid::Uuid::new_v4());
        indexeddb_with_tasks(&name, &["a", "b"]).await;
        backup_of_0_14(&name, true).await;
        // Before it cleared the main database, and after.
        assert_eq!(indexeddb_titles(&name).await, ["a", "b"]);
        backup_of_0_14(&name, true).await;
        idb_wipe::clear(&name).await.unwrap();
        assert_eq!(indexeddb_titles(&name).await, ["a", "b"]);
        // And the backup is gone.
        idb_wipe::clear(&name).await.unwrap();
        assert!(indexeddb_titles(&name).await.is_empty());
    }

    /// It was done, only its backup was still there.
    #[wasm_bindgen_test]
    async fn a_wipe_that_0_14_finished_is_not_undone() {
        let name = format!("velvet-wipe-commit-{}", uuid::Uuid::new_v4());
        indexeddb_with_tasks(&name, &["a", "b"]).await;
        backup_of_0_14(&name, false).await;
        idb_wipe::clear(&name).await.unwrap();
        assert!(indexeddb_titles(&name).await.is_empty());
    }
}
