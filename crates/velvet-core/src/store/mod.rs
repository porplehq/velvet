//! The write side: commands become TaskChampion operations, and the in-memory
//! index is refreshed after every commit.

pub(crate) mod journal;
mod lists;
#[cfg(test)]
mod other_account_tests;
#[cfg(test)]
mod restore_tests;
mod tags;
pub(crate) mod tap;
mod tasks;
#[cfg(test)]
mod timed_tests;
mod undo;

use crate::error::{Result, VelvetError};
use crate::index::Index;
use crate::join::{RemoteSummary, probe_remote_on};
use crate::keys::{META_UUID, MODIFIED, SCHEMA_VERSION, STATUS, decode_ts, encode_ts};
use crate::model::MetaRecord;
use crate::record::{Record, force_meta_fields, parse_record, write_meta_fields};
use crate::restore::{self, Begun};
use crate::sync::{Connection, SyncConfig, SyncOutcome, map_sync_error};
use chrono_tz::Tz;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use tap::Tap;
use taskchampion::server::Server;
use taskchampion::storage::Storage;
use taskchampion::storage::inmemory::InMemoryStorage;
use taskchampion::{Operation, Operations, Replica, TaskData};
use uuid::Uuid;

/// Above this many records, [`Store::stamp_modified`] reads them all at once.
const STAMP_ONE_BY_ONE: usize = 8;

/// TaskChampion sends this many bytes of operations in one version.
const SENT_AT_ONCE: usize = 1_000_000;

/// How often [`Store::sync`] combines with a server that changes meanwhile.
const COMBINE_AT_MOST: usize = 5;

/// How many versions [`Store::read_earlier`] reads before they are saved.
const SAVE_EARLIER_AT: usize = 100;

/// What [`Store::combine`] came to.
enum Combined {
    /// With so many tasks and lists for the server, so many whose change here
    /// gave way; and whether it didn't know this replica's version.
    Done(usize, usize, bool),
    /// Another process changed this replica meanwhile: nothing was done.
    Changed,
    /// The server doesn't know this replica's version.
    NotOurs,
}

/// How to sync with an account.
#[derive(Clone, Copy, PartialEq)]
enum How {
    /// [`Store::sync`]
    Plain,
    /// [`Store::sync_own`]
    Own,
    /// [`Store::sync_in_place_of_settings`]
    InPlace,
    /// [`Store::take_account`]
    Take,
    /// [`Store::merge_into`]
    Merge,
    /// [`Store::upload`]
    Upload,
}

pub struct Store<S: Storage> {
    replica: Replica<Tap<S>>,
    /// Shared with the replica's storage (see [`tap`]).
    want: tap::Shared,
    seen: Arc<tap::Seen>,
    index: Arc<Index>,
    tz: Tz,
    /// The data is from a newer Velvet (schema above [`SCHEMA_VERSION`]):
    /// reads work, every write and sync is refused with `UpdateRequired`.
    newer: bool,
    /// Whether a sync leaves its connection for the next one. Only in a
    /// browser, which looks after its own sockets: anywhere else a sync after
    /// a network outage could wait 30 s on one that is dead, and TaskChampion
    /// has no setting for it.
    keep_connection: bool,
    /// The connection of the last sync, if that went through.
    connection: Option<Connection>,
    history: undo::History,
    /// Where the syncs of this replica are noted (see [`journal`]).
    journal: journal::Slot,
    /// The version the last sync noted ends with, once the journal was looked
    /// at for what is missing in it, and that ([`Store::read_earlier`]).
    noted_to: Option<Uuid>,
    gap: Option<(Uuid, Uuid)>,
    /// Whether that was read from the first version on since the last sync.
    read_from_start: bool,
    /// There are old deleted tasks to blank after the next sync.
    blank_due: bool,
    /// Added to the clock; zero but in tests.
    clock_offset: chrono::Duration,
}

impl Store<InMemoryStorage> {
    /// A device that has synced all of `history`.
    async fn copy_of(history: &restore::History, tz: Tz) -> Result<Self> {
        let mut copy = Store::open_bare(InMemoryStorage::new(), tz).await?;
        let with = tap::Combine {
            base: Uuid::nil(),
            unsynced: Vec::new(),
            entry: history.entry(None),
            give: Vec::new(),
        };
        *copy.seen.combine.lock().unwrap_or_else(|e| e.into_inner()) = Some(with);
        // Without any operation there would be no commit.
        let mut ops = copy.begin();
        ops.extend(history.operations());
        copy.commit_as_is(ops).await?;
        Ok(copy)
    }
}

impl<S: Storage> Store<S> {
    /// Opens the store: blanks tasks deleted long ago, creates the settings
    /// record if absent and builds the index. Data from a newer Velvet is
    /// `UpdateRequired`; schema 1 and 2 data are refused.
    pub async fn open(storage: S, tz: Tz) -> Result<Store<S>> {
        Self::open_with(storage, tz, true, false).await
    }

    /// Like [`Store::open`], but data from a newer Velvet opens read-only:
    /// the store works as a reader, and every write and sync fails with
    /// `UpdateRequired`. The engine opens this way so the user still sees
    /// their tasks.
    pub(crate) async fn open_readable(storage: S, tz: Tz) -> Result<Store<S>> {
        Self::open_with(storage, tz, true, true).await
    }

    /// Like [`Store::open_readable`] but without creating the settings record,
    /// so a fresh store holds no operations at all and a sync of it uploads
    /// nothing.
    pub(crate) async fn open_bare(storage: S, tz: Tz) -> Result<Store<S>> {
        Self::open_with(storage, tz, false, true).await
    }

    async fn open_with(
        storage: S,
        tz: Tz,
        with_meta: bool,
        tolerate_newer: bool,
    ) -> Result<Store<S>> {
        let (storage, want, seen) = Tap::new(storage);
        let replica = Replica::new(storage);
        let mut store = Store {
            replica,
            want,
            seen,
            index: Arc::new(Index::from_records([], tz)),
            tz,
            newer: false,
            keep_connection: cfg!(target_arch = "wasm32"),
            connection: None,
            history: undo::History::new(),
            journal: journal::Slot::Memory,
            noted_to: None,
            gap: None,
            read_from_start: false,
            blank_due: false,
            clock_offset: chrono::Duration::zero(),
        };
        // Checked before anything is written.
        let all = store.all_data().await?;
        let stored = all.get(&META_UUID).and_then(|d| schema_of(d, tz));
        if stored.is_some_and(|v| v > SCHEMA_VERSION) {
            if !tolerate_newer {
                return Err(VelvetError::UpdateRequired);
            }
            // Read-only: nothing is blanked or set up.
            store.index_from(all);
            return Ok(store);
        }
        if stored == Some(2) {
            return Err(schema_2_data());
        }
        let current = stored == Some(SCHEMA_VERSION);
        let mut blank = blank_old_deleted(&all, store.now());
        if !blank.is_empty() && !store.unsynced_and_base().await?.1.is_nil() {
            // Another device may have brought one back.
            store.blank_due = true;
            blank.clear();
        }
        if (current || !with_meta) && blank.is_empty() {
            // Nothing to write, so what was read is what is stored.
            store.index_from(all);
            return Ok(store);
        }
        if !blank.is_empty() {
            // An undo must not reach it.
            blank.push(Operation::UndoPoint);
            store.replica.commit_operations(blank).await?;
        }
        if with_meta {
            store.ensure_schema().await?;
        }
        store.refresh().await?;
        Ok(store)
    }

    pub fn index(&self) -> &Index {
        &self.index
    }

    /// The current index as a shared snapshot: publishing it is an `Arc` clone.
    pub fn index_arc(&self) -> Arc<Index> {
        self.index.clone()
    }

    /// Switches the time zone and rebuilds the index (dates and "today"
    /// depend on it). Does nothing when the zone is unchanged.
    pub async fn set_tz(&mut self, tz: Tz) -> Result<()> {
        if tz == self.tz {
            return Ok(());
        }
        let previous = std::mem::replace(&mut self.tz, tz);
        let rebuilt = self.refresh().await;
        if rebuilt.is_err() {
            // Keep the zone and the index in agreement.
            self.tz = previous;
        }
        rebuilt
    }

    /// Today's date in the store's time zone.
    pub(crate) fn today(&self) -> chrono::NaiveDate {
        self.now().with_timezone(&self.tz).date_naive()
    }

    #[doc(hidden)]
    pub fn now(&self) -> chrono::DateTime<chrono::Utc> {
        chrono::Utc::now() + self.clock_offset
    }

    /// For tests: this device's clock runs ahead by `offset`, or behind. What
    /// it changes is stamped with that time too, as a sync compares it.
    #[doc(hidden)]
    pub fn set_clock_offset(&mut self, offset: chrono::Duration) {
        self.clock_offset = offset;
    }

    /// What `cfg`'s account holds on its server. The connection is left for
    /// the sync that follows, so that the key is derived once.
    pub(crate) async fn probe_remote(&mut self, cfg: &SyncConfig) -> Result<RemoteSummary> {
        let mut connection = self.connection_for(cfg).await?;
        let remote = probe_remote_on(connection.start_sync()).await?;
        self.connection = Some(connection);
        Ok(remote)
    }

    async fn connection_for(&mut self, cfg: &SyncConfig) -> Result<Connection> {
        match self.connection.take() {
            Some(c) if c.is_for(cfg) => Ok(c),
            _ => Connection::open(cfg).await,
        }
    }

    /// Lets go of a connection [`Store::probe_remote`] left, where none is
    /// kept between syncs.
    pub(crate) fn release_connection(&mut self) {
        if self.gap.is_some() {
            // Dropped once that is read.
            return;
        }
        if !self.keep_connection {
            self.connection = None;
        }
    }

    /// Whether the settings are the only record here.
    pub(crate) async fn holds_only_settings(&mut self) -> Result<bool> {
        Ok(self.own_records(&HashSet::new()).await?.is_empty())
    }

    /// Syncs with the server. A failed sync leaves local data intact; the index
    /// always reflects whatever was applied.
    pub async fn sync(&mut self, cfg: &SyncConfig) -> Result<SyncOutcome> {
        self.sync_as(cfg, How::Plain).await
    }

    /// [`Store::sync`] with the account this device last synced with. When its
    /// server lost what they had synced, the two are combined
    /// ([`crate::restore`]). Never for another account: that is a join.
    pub async fn sync_own(&mut self, cfg: &SyncConfig) -> Result<SyncOutcome> {
        self.sync_as(cfg, How::Own).await
    }

    /// Fills an account that has no tasks with all that this device has, or
    /// goes on with that where it stopped ([`Store::began_upload`]). One with
    /// tasks from elsewhere is refused.
    pub(crate) async fn upload(&mut self, cfg: &SyncConfig) -> Result<SyncOutcome> {
        // After a start from a snapshot; without its server, guesses have to do.
        self.read_all_earlier().await;
        self.sync_as(cfg, How::Upload).await
    }

    async fn sync_as(&mut self, cfg: &SyncConfig, how: How) -> Result<SyncOutcome> {
        self.ensure_writable()?;
        let mut connection = self.connection_for(cfg).await?;
        self.syncs_with(Some(cfg.client_id));
        let server = connection.start_sync();
        let out = self.sync_how(server, cfg.avoid_snapshots, how).await;
        if out.is_ok() && (self.keep_connection || self.gap.is_some()) {
            self.connection = Some(connection);
        }
        out
    }

    fn syncs_with(&self, account: Option<Uuid>) {
        *self.seen.account.lock().unwrap_or_else(|e| e.into_inner()) = account;
    }

    fn account(&self) -> Option<Uuid> {
        *self.seen.account.lock().unwrap_or_else(|e| e.into_inner())
    }

    async fn sync_how(
        &mut self,
        server: &mut Box<dyn Server>,
        avoid_snapshots: bool,
        how: How,
    ) -> Result<SyncOutcome> {
        match how {
            How::Take => return self.take_through(server, avoid_snapshots).await,
            How::Merge => return self.merge_through(server, avoid_snapshots).await,
            _ => {}
        }
        let first = how != How::InPlace && {
            let (unsynced, base) = self.unsynced_and_base().await?;
            base.is_nil() && !unsynced.is_empty()
        };
        // A device's first sync too may stop halfway, and be a sign-in when it
        // is tried again.
        if (first || how == How::Upload)
            && let Some(out) = self.upload_through(server, avoid_snapshots).await?
        {
            return Ok(out);
        }
        if how == How::Upload {
            return Err(VelvetError::InvalidInput(crate::engine::CHOOSE_JOIN.into()));
        }
        self.sync_through(server, avoid_snapshots, how).await
    }

    /// [`Store::upload`]; `None` if the account has tasks from elsewhere.
    ///
    /// A copy sends what the account lacks. This replica goes over to the
    /// account only when it has everything: until then it stays with its old
    /// one, with its unsent changes, as if nothing had been tried.
    async fn upload_through(
        &mut self,
        server: &mut Box<dyn Server>,
        avoid_snapshots: bool,
    ) -> Result<Option<SyncOutcome>> {
        self.ensure_writable()?;
        let to = self.account().unwrap_or_default();
        let mut id = self.upload_to(to).await?;
        if restore::begun_by(server.as_mut(), id).await? == Begun::Elsewhere {
            return Ok(None);
        }
        for _ in 0..COMBINE_AT_MOST {
            let history = restore::fetch(server.as_mut()).await?;
            if history.begun_by(id) == Begun::Elsewhere {
                return Ok(None);
            }
            let plan = restore::plan(&self.device().await?, &history, true)?;
            let give = plan.unwrap_or_default().give;
            if give.is_empty() {
                break;
            }
            let signed = match id {
                Some(id) => id,
                None => *id.insert(self.note_upload(to).await?),
            };
            let mut copy = Store::copy_of(&history, self.tz).await?;
            copy.commit_as_is(restore::signed(signed, give)).await?;
            let strict = crate::sync::Strict::new(server);
            let sent = copy.sync_once(&mut strict.server(), avoid_snapshots).await;
            let moved = strict.give_back(server);
            if sent.is_err() && moved {
                continue;
            }
            sent?;
            break;
        }
        let out = self
            .sync_through(server, avoid_snapshots, How::Upload)
            .await?;
        Ok(Some(SyncOutcome {
            sent: true,
            // The account didn't lose anything.
            put_back: 0,
            ..out
        }))
    }

    /// The id of the upload to the account `to` that this device began, if it
    /// still has the account it had then, or that one.
    async fn upload_to(&mut self, to: Uuid) -> Result<Option<Uuid>> {
        let entries = self.journal_entries().await;
        let has = self.accounts(None).await?;
        let mut found = entries.iter().filter_map(|e| {
            let upload = e.upload.filter(|u| u.to == to)?;
            let same = e.account.map_or(has.is_empty(), |id| has.contains(&id));
            (same || has.contains(&to)).then_some(upload.id)
        });
        Ok(found.next())
    }

    /// Notes an upload to `to` before anything is sent.
    async fn note_upload(&mut self, to: Uuid) -> Result<Uuid> {
        let id = Uuid::new_v4();
        let has = journal::account(&self.journal_entries().await);
        let entry = journal::Entry::began(journal::Upload { id, to }, has);
        if !self.journal.add(std::slice::from_ref(&entry)).await? {
            self.journal_new().push(entry);
        }
        Ok(id)
    }

    /// Whether this device began to fill `cfg`'s account and didn't finish: what
    /// is there first is its own upload.
    pub(crate) async fn began_upload(&mut self, cfg: &SyncConfig) -> Result<bool> {
        let id = self.upload_to(cfg.client_id).await?;
        if id.is_none() {
            return Ok(false);
        }
        let mut connection = self.connection_for(cfg).await?;
        let begun = restore::begun_by(connection.start_reading().as_mut(), id).await?;
        self.connection = Some(connection);
        Ok(begun == Begun::Here)
    }

    /// [`Store::sync`] for a device that never synced: the account's data takes
    /// the place of its settings, which are never sent. `None`, with nothing
    /// changed, when it holds anything else.
    pub(crate) async fn sync_in_place_of_settings(
        &mut self,
        cfg: &SyncConfig,
    ) -> Result<Option<SyncOutcome>> {
        self.seen.holds_more.store(false, Ordering::Relaxed);
        self.seen.drops_settings.store(true, Ordering::Relaxed);
        let out = self.sync_as(cfg, How::InPlace).await;
        self.seen.drops_settings.store(false, Ordering::Relaxed);
        if self.seen.holds_more.swap(false, Ordering::Relaxed) {
            return Ok(None);
        }
        let out = out?;
        // What was undoable here is gone.
        self.history = undo::History::new();
        Ok(Some(out))
    }

    /// Takes the account's data in place of all this device has, in the sync's
    /// own transaction: a sync that fails changes nothing. Nothing of this
    /// device is sent.
    pub(crate) async fn take_account(&mut self, cfg: &SyncConfig) -> Result<SyncOutcome> {
        self.sync_as(cfg, How::Take).await
    }

    async fn take_through(
        &mut self,
        server: &mut Box<dyn Server>,
        avoid_snapshots: bool,
    ) -> Result<SyncOutcome> {
        self.ensure_writable()?;
        let before = self.index.clone();
        let old = self.set_journal_aside();
        self.seen.drops_all.store(true, Ordering::Relaxed);
        let out = self.sync_through(server, avoid_snapshots, How::InPlace);
        let out = out.await;
        self.seen.drops_all.store(false, Ordering::Relaxed);
        self.end_journal(old, out.is_ok()).await;
        let out = out?;
        self.history = undo::History::new();
        // An account that Taskwarrior made has no settings.
        self.ensure_schema().await?;
        self.refresh().await?;
        Ok(SyncOutcome {
            changed: self.index != before,
            ..out
        })
    }

    /// Merges what this device has ([`crate::join::to_merge`]) into `cfg`'s
    /// account, which has tasks of its own, and goes over to that account.
    pub(crate) async fn merge_into(&mut self, cfg: &SyncConfig) -> Result<SyncOutcome> {
        self.sync_as(cfg, How::Merge).await
    }

    /// As with an upload, a copy sends what the account lacks. Only when it
    /// lacks nothing does this replica take what the account has, in one commit:
    /// until then it stays with its old account, with its unsent changes, as if
    /// nothing had been tried. What arrived is in the account, so another try
    /// sends only the rest.
    async fn merge_through(
        &mut self,
        server: &mut Box<dyn Server>,
        avoid_snapshots: bool,
    ) -> Result<SyncOutcome> {
        self.ensure_writable()?;
        let before = self.index.clone();
        let to = self.account().unwrap_or_default();
        let mut id = self.upload_to(to).await?;
        let mut sent_any = false;
        let mut history = restore::History::default();
        // Each time is either to send or to go over.
        for _ in 0..2 * COMBINE_AT_MOST {
            restore::fetch_new(server.as_mut(), &mut history).await?;
            let device = self.device().await?;
            let (base, unsynced) = (device.base, device.unsynced.clone());
            let here = device.records.clone();
            let mut copy = Store::copy_of(&history, self.tz).await?;
            let account = copy.export_all().await?.into_iter().collect();
            let arrived = id.map(|id| history.created_since(id)).unwrap_or_default();
            let mine = crate::join::to_merge(device, &account, &arrived);
            let give = restore::missing(&mine, &history)?;
            if give.is_empty() {
                let with = tap::Combine {
                    base,
                    unsynced,
                    entry: history.entry(self.account()),
                    give,
                };
                if !self.go_over(here, account, with).await? {
                    continue;
                }
                return Ok(SyncOutcome {
                    changed: self.index != before,
                    sent: sent_any,
                    put_back: 0,
                    left_out: 0,
                });
            }
            let signed = match id {
                Some(id) => id,
                None => *id.insert(self.note_upload(to).await?),
            };
            copy.commit_as_is(restore::signed(signed, give)).await?;
            let strict = crate::sync::Strict::new(server);
            let sent = copy.sync_once(&mut strict.server(), avoid_snapshots).await;
            let moved = strict.give_back(server);
            if !moved {
                sent?;
                sent_any = true;
            }
        }
        Err(changed_at_every_try())
    }

    /// Makes this replica, which has `here`, one of the account that has
    /// `account`. `false`, with nothing changed, when another process changed it
    /// meanwhile.
    async fn go_over(
        &mut self,
        here: HashMap<Uuid, restore::TaskMap>,
        account: HashMap<Uuid, restore::TaskMap>,
        with: tap::Combine,
    ) -> Result<bool> {
        let mut take = self.begin();
        let changed = |uuid: &Uuid| here.get(uuid) != account.get(uuid);
        for (uuid, old_task) in here.iter().filter(|(uuid, _)| changed(uuid)) {
            take.push(Operation::Delete {
                uuid: *uuid,
                old_task: old_task.clone(),
            });
        }
        let now = chrono::Utc::now();
        for (uuid, map) in account.iter().filter(|(uuid, _)| changed(uuid)) {
            let uuid = *uuid;
            take.push(Operation::Create { uuid });
            take.extend(map.iter().map(|(property, value)| Operation::Update {
                uuid,
                property: property.clone(),
                old_value: None,
                value: Some(value.clone()),
                timestamp: now,
            }));
        }
        let old = self.set_journal_aside();
        let done = self.commit_combined(take, with).await;
        self.end_journal(old, matches!(done, Ok(true))).await;
        if done? {
            self.look_for_gap().await?;
            return Ok(true);
        }
        Ok(false)
    }

    /// Before a step after which this replica is another account's: what is
    /// noted until then isn't about that one.
    fn set_journal_aside(&mut self) -> (journal::Slot, Vec<journal::Entry>) {
        self.noted_to = None;
        self.gap = None;
        let new = std::mem::take(&mut *self.journal_new());
        (std::mem::take(&mut self.journal), new)
    }

    /// Puts it back, or clears it if that step is `done`.
    async fn end_journal(&mut self, old: (journal::Slot, Vec<journal::Entry>), done: bool) {
        self.journal = old.0;
        match done {
            // If it stays, what it says doesn't lead to this replica's version.
            true => _ = self.journal.clear().await,
            false => _ = self.journal_new().splice(0..0, old.1),
        }
        self.save_journal().await;
    }

    #[cfg(test)]
    pub(crate) async fn sync_with(
        &mut self,
        server: &mut Box<dyn Server>,
        avoid_snapshots: bool,
    ) -> Result<SyncOutcome> {
        self.sync_through(server, avoid_snapshots, How::Plain).await
    }

    #[cfg(test)]
    pub(crate) async fn sync_own_with(
        &mut self,
        server: &mut Box<dyn Server>,
        avoid_snapshots: bool,
    ) -> Result<SyncOutcome> {
        self.sync_through(server, avoid_snapshots, How::Own).await
    }

    /// [`Store::combine_or_sync`], and what is left to do after a sync.
    async fn sync_through(
        &mut self,
        server: &mut Box<dyn Server>,
        avoid_snapshots: bool,
        how: How,
    ) -> Result<SyncOutcome> {
        let mut out = self.combine_or_sync(server, avoid_snapshots, how).await?;
        if std::mem::take(&mut self.blank_due) {
            let mut blank = blank_old_deleted(&self.all_data().await?, self.now());
            if !blank.is_empty() {
                blank.push(Operation::UndoPoint);
                self.replica.commit_operations(blank).await?;
                self.history = undo::History::new();
                self.refresh().await?;
                out.changed = true;
                // If it fails they go with the next one.
                let _ = self.sync_once(server, avoid_snapshots).await;
            }
        }
        self.look_for_gap().await?;
        Ok(out)
    }

    /// Finds out what the journal lacks, when it may lack something.
    async fn look_for_gap(&mut self) -> Result<()> {
        self.read_from_start = false;
        if self.noted_to.is_none() {
            let base = self.unsynced_and_base().await?.1;
            let journal = journal::Journal::new(&self.journal_entries().await, base);
            self.gap = journal.gap();
            self.noted_to = Some(base);
        }
        Ok(())
    }

    /// Whether the journal lacks versions that [`Store::read_earlier`] can read
    /// with the connection of the last sync.
    pub(crate) fn can_read_earlier(&self) -> bool {
        self.gap.is_some() && self.connection.is_some()
    }

    /// [`Store::read_earlier_from`] the server of the last sync.
    pub(crate) async fn read_earlier(&mut self, limit: usize) {
        if let Some(mut connection) = self.connection.take() {
            let out = self
                .read_earlier_from(connection.start_reading(), limit)
                .await;
            // After a failure the next sync goes on with it, if that works.
            if out.is_ok() && (self.keep_connection || self.gap.is_some()) {
                self.connection = Some(connection);
            }
        }
    }

    /// Reads at most `limit` of the versions the journal lacks: a device that
    /// started from a snapshot doesn't know when anything was changed.
    pub(crate) async fn read_earlier_from(
        &mut self,
        server: &mut Box<dyn Server>,
        limit: usize,
    ) -> Result<()> {
        let Some((from, to)) = self.gap else {
            return Ok(());
        };
        self.read_from_start |= from.is_nil();
        let read = restore::fetch_earlier(server.as_mut(), (from, to), limit).await?;
        self.gap = match read {
            Some(mut entry) => {
                entry.account = self.account();
                let read_to = entry.end();
                let waiting = {
                    let mut new = self.journal_new();
                    new.push(entry);
                    new.len()
                };
                if read_to == to || waiting >= SAVE_EARLIER_AT {
                    self.save_journal().await;
                }
                (read_to != to).then_some((read_to, to))
            }
            // What was read isn't there any more: from the start again.
            None if !self.read_from_start => Some((Uuid::nil(), to)),
            // It doesn't lead there. The next sync finds out why.
            None => {
                self.noted_to = None;
                None
            }
        };
        Ok(())
    }

    /// The sync of each [`How`]. That of an upload always combines: a copy
    /// has sent everything.
    ///
    /// TaskChampion sends more than about 1 MB in several versions, and gets
    /// that wrong when the server has anything new: an upload that was stopped
    /// after its first version counts as finished the next time, and the later
    /// parts aren't compared with what other devices changed. So that much is
    /// combined with the server first ([`crate::restore`]), which leaves
    /// nothing to pull, and the upload stops if something comes in between.
    /// (Drop this with the next TaskChampion release, which has the fix.)
    async fn combine_or_sync(
        &mut self,
        server: &mut Box<dyn Server>,
        avoid_snapshots: bool,
        how: How,
    ) -> Result<SyncOutcome> {
        self.ensure_writable()?;
        let own = matches!(how, How::Own | How::Upload);
        let mut lost = how == How::Upload;
        // In place of what is here nothing is sent.
        if !lost && (how == How::InPlace || !self.has_much_to_send().await?) {
            match self.sync_once(server, avoid_snapshots).await {
                Err(VelvetError::HistoryMismatch(_) | VelvetError::UnknownAccount(_)) if own => {
                    lost = true;
                }
                out => return out,
            }
        }
        let before = self.index.clone();
        let (mut put_back, mut left_out) = (0, 0);
        for _ in 0..COMBINE_AT_MOST {
            match self.combine(server, own).await? {
                Combined::Done(n, gave_way, unknown) => {
                    lost |= unknown;
                    if lost {
                        put_back = put_back.max(n);
                        left_out = left_out.max(gave_way);
                    }
                }
                Combined::Changed => continue,
                Combined::NotOurs => return self.sync_once(server, avoid_snapshots).await,
            }
            let strict = crate::sync::Strict::new(server);
            let out = self.sync_once(&mut strict.server(), avoid_snapshots).await;
            let moved = strict.give_back(server);
            if out.is_err() && moved {
                continue;
            }
            return out.map(|o| SyncOutcome {
                changed: self.index != before,
                sent: o.sent,
                put_back,
                left_out,
            });
        }
        Err(changed_at_every_try())
    }

    /// Whether TaskChampion would send the unsynced operations in more than
    /// one version.
    async fn has_much_to_send(&mut self) -> Result<bool> {
        let ops = self.unsynced_operations().await?;
        let mut size = 0;
        Ok(ops.iter().any(|op| {
            size += serde_json::to_string(op).map_or(0, |s| s.len());
            size > SENT_AT_ONCE
        }))
    }

    /// Combines this device with all the server has, in one commit. What the
    /// server lacks is then unsynced, for the next sync to send.
    async fn combine(&mut self, server: &mut Box<dyn Server>, own: bool) -> Result<Combined> {
        let history = restore::fetch(server.as_mut()).await?;
        let device = self.device().await?;
        let base = device.base;
        let Some(plan) = restore::plan(&device, &history, own)? else {
            return Ok(Combined::NotOurs);
        };
        let mut take = self.begin();
        take.extend(plan.take);
        let with = tap::Combine {
            base,
            unsynced: device.unsynced,
            entry: history.entry(self.account()),
            give: plan.give,
        };
        if !self.commit_combined(take, with).await? {
            return Ok(Combined::Changed);
        }
        let unknown = !base.is_nil() && !history.has(base);
        Ok(Combined::Done(plan.put_back, plan.left_out, unknown))
    }

    /// Commits `take` `with` what goes with it. `false`, with nothing changed,
    /// when another process changed this replica meanwhile.
    async fn commit_combined(&mut self, take: Operations, with: tap::Combine) -> Result<bool> {
        let (base, expected) = (with.base, with.unsynced.clone());
        *self.seen.combine.lock().unwrap_or_else(|e| e.into_inner()) = Some(with);
        let done = self.replica.commit_operations(take).await;
        *self.seen.combine.lock().unwrap_or_else(|e| e.into_inner()) = None;
        if let Err(e) = done {
            let (now, on) = self.unsynced_and_base().await?;
            if on != base || now != expected {
                return Ok(false);
            }
            return Err(e.into());
        }
        self.save_journal().await;
        // What was undoable was worked out from other values.
        self.history = undo::History::new();
        self.refresh().await?;
        Ok(true)
    }

    /// Where the syncs are noted.
    pub(crate) fn journal(&self) -> journal::Slot {
        self.journal.clone()
    }

    /// The client ids that this replica's account has and had before its key was
    /// replaced. `last`: the one it has, if the caller knows; the journal, which
    /// has it too, may be lost.
    pub(crate) async fn accounts(&mut self, last: Option<Uuid>) -> Result<HashSet<Uuid>> {
        let entries = self.journal_entries().await;
        let last = last.or_else(|| journal::account(&entries));
        let settings = self.load_data(META_UUID).await?;
        let known = settings.map(|d| restore::renewed(d.iter().map(|(k, _)| k)));
        let known = known.unwrap_or_default();
        Ok(last.map_or_else(HashSet::new, |id| restore::earlier(id, &known)))
    }

    /// Whether the account `id`, with `renewed` in its settings, is this
    /// replica's, now or before a key was replaced.
    pub(crate) async fn is_own(
        &mut self,
        id: Uuid,
        last: Option<Uuid>,
        renewed: &HashSet<restore::Renewed>,
    ) -> Result<bool> {
        let known = self.accounts(last).await?;
        Ok(known.contains(&id) || !restore::earlier(id, renewed).is_disjoint(&known))
    }

    /// [`restore::everything`]
    pub(crate) async fn everything(&mut self) -> Result<Operations> {
        // After a start from a snapshot; without its server, guesses have to do.
        self.read_all_earlier().await;
        restore::everything(&self.device().await?)
    }

    async fn read_all_earlier(&mut self) {
        while self.can_read_earlier() {
            self.read_earlier(SAVE_EARLIER_AT).await;
        }
    }

    /// Commits `ops` with the times they have.
    pub(crate) async fn commit_as_is(&mut self, ops: Operations) -> Result<()> {
        self.replica.commit_operations(ops).await?;
        self.refresh().await
    }

    /// Sends all that this copy of an account has to `server`, which is empty.
    pub(crate) async fn send_all(&mut self, server: &mut Box<dyn Server>) -> Result<()> {
        self.ensure_writable()?;
        self.sync_once(server, false).await.map(|_| ())
    }

    /// This device's side of a combining.
    async fn device(&mut self) -> Result<restore::Device> {
        // The operations first: if anything is added after this, the commit
        // of the combining finds out.
        let (unsynced, base) = self.unsynced_and_base().await?;
        let records = self.export_all().await?.into_iter().collect();
        let entries = self.journal_entries().await;
        Ok(restore::Device {
            records,
            base,
            unsynced,
            journal: journal::Journal::new(&entries, base),
        })
    }

    /// Whether `cfg`'s account has the version this replica last synced, and
    /// every record that account ever had.
    #[cfg(feature = "native")]
    pub(crate) async fn known_to(&mut self, cfg: &SyncConfig) -> Result<(bool, HashSet<Uuid>)> {
        let base = self.unsynced_and_base().await?.1;
        let mut connection = self.connection_for(cfg).await?;
        let history = restore::fetch(connection.start_reading().as_mut()).await?;
        self.connection = Some(connection);
        Ok((history.has(base), history.created()))
    }

    /// For Taskwarrior's replica, which has no journal but keeps the synced
    /// operations: notes when each property was changed. Only where the last of
    /// them set what the record had at the last sync.
    #[cfg(feature = "native")]
    pub(crate) async fn note_stored_times(&mut self) -> Result<()> {
        let (unsynced, base) = self.unsynced_and_base().await?;
        let mut unsent: HashMap<Uuid, usize> = HashMap::new();
        let mut synced: HashMap<Uuid, restore::TaskMap> =
            self.export_all().await?.into_iter().collect();
        for op in unsynced.iter().rev() {
            if let Some(uuid) = op.get_uuid() {
                *unsent.entry(uuid).or_default() += 1;
            }
            if let Operation::Update {
                uuid,
                property,
                old_value,
                ..
            } = op
                && let Some(map) = synced.get_mut(uuid)
            {
                match old_value {
                    Some(v) => map.insert(property.clone(), v.clone()),
                    None => map.remove(property),
                };
            }
        }
        let mut times = Vec::new();
        for (uuid, map) in synced {
            let mut ops = self.replica.get_task_operations(uuid).await?;
            ops.truncate(
                ops.len()
                    .saturating_sub(unsent.get(&uuid).copied().unwrap_or(0)),
            );
            let mut last = HashMap::new();
            for op in ops {
                match op {
                    Operation::Update {
                        property,
                        value,
                        timestamp,
                        ..
                    } => {
                        last.insert(property, (value, timestamp));
                    }
                    Operation::Delete { .. } => last.clear(),
                    _ => {}
                }
            }
            last.retain(|property, (value, _)| map.get(property) == value.as_ref());
            times.extend(
                last.into_iter()
                    .map(|(property, (_, at))| (uuid, property, at)),
            );
        }
        let did = times
            .iter()
            .map(|(uuid, p, at)| journal::Did::Set(*uuid, p, *at));
        let entry = journal::Entry::new(self.account(), base, Vec::new(), did);
        self.journal_new().push(entry);
        Ok(())
    }

    /// Notes the syncs of this replica at `slot` from now on.
    pub(crate) async fn keep_journal(&mut self, slot: journal::Slot) {
        self.journal = slot;
        self.noted_to = None;
        self.save_journal().await;
    }

    /// A failure costs only precision (see [`journal`]): the entries stay with
    /// the store and the next sync tries again.
    pub(crate) async fn save_journal(&mut self) {
        let new = std::mem::take(&mut *self.journal_new());
        for e in new.iter().filter(|e| !e.earlier && e.upload.is_none()) {
            // Only what goes on from the last one surely leaves no gap.
            self.noted_to = self.noted_to.filter(|to| *to == e.parent).map(|_| e.end());
        }
        if new.is_empty() || matches!(self.journal.add(&new).await, Ok(true)) {
            return;
        }
        self.journal_new().splice(0..0, new);
    }

    fn journal_new(&self) -> std::sync::MutexGuard<'_, Vec<journal::Entry>> {
        self.seen.journal.lock().unwrap_or_else(|e| e.into_inner())
    }

    async fn journal_entries(&self) -> Vec<journal::Entry> {
        let mut entries = self.journal.read().await.unwrap_or_default();
        entries.extend(self.journal_new().iter().cloned());
        entries
    }

    /// One run of TaskChampion's sync.
    async fn sync_once(
        &mut self,
        server: &mut Box<dyn Server>,
        avoid_snapshots: bool,
    ) -> Result<SyncOutcome> {
        let before = self.index.clone();
        let pending = self
            .replica
            .num_local_operations()
            .await
            .map_err(map_sync_error)?;
        self.seen.idle_sync.store(false, Ordering::Relaxed);
        self.history.sync_starts();
        let synced = self.replica.sync(server, avoid_snapshots).await;
        self.save_journal().await;
        if synced.is_ok() && self.seen.idle_sync.load(Ordering::Relaxed) {
            // Nothing was stored, so the index is still right.
            return Ok(SyncOutcome {
                changed: self.end_deleted_series().await?,
                sent: false,
                put_back: 0,
                left_out: 0,
            });
        }
        // A failed sync may still have applied pulled versions, so always refresh.
        self.refresh().await?;
        synced.map_err(map_sync_error)?;
        // The sync went through, and so did what it pulled: from here on
        // this device only reads.
        self.ensure_writable()?;
        self.end_deleted_series().await?;
        Ok(SyncOutcome {
            changed: self.index != before,
            sent: pending > 0,
            put_back: 0,
            left_out: 0,
        })
    }

    // ---- helpers shared by command modules ----

    /// Starts the operations for one command. Every mutating command begins
    /// with this so a single `undo` reverts the whole command, also after it
    /// has synced.
    pub(crate) fn begin(&self) -> Operations {
        vec![Operation::UndoPoint]
    }

    /// Commits `ops` in one go, then refreshes the index.
    /// Does nothing when `ops` holds only undo points (a no-op command), so it
    /// does not use up a user undo step. `undo` can revert `ops` only if they
    /// start with an undo point (see [`Store::begin`]).
    pub(crate) async fn commit(&mut self, ops: Operations) -> Result<()> {
        self.commit_step(ops, false).await
    }

    /// [`Store::commit`] for a command after which the apps offer Undo even
    /// when it changed nothing: it uses up an undo step then too, so that Undo
    /// doesn't revert the command before it.
    pub(crate) async fn commit_or_nothing(&mut self, ops: Operations) -> Result<()> {
        let nothing = undo::first_change(&ops).is_none();
        self.commit(ops).await?;
        if nothing {
            self.history.add(undo::Step::Nothing);
        }
        Ok(())
    }

    /// [`Store::commit`] for an import, which `undo` reverts only until it
    /// syncs.
    pub(crate) async fn commit_import(&mut self, ops: Operations) -> Result<()> {
        self.commit_step(ops, true).await
    }

    async fn commit_step(&mut self, ops: Operations, import: bool) -> Result<()> {
        self.ensure_writable()?;
        if ops.iter().all(|o| matches!(o, Operation::UndoPoint)) {
            return Ok(());
        }
        let mut ops = ops;
        self.stamp_modified(&mut ops).await?;
        let step = match ops.first() {
            Some(Operation::UndoPoint) if import => Some(undo::Step::import(&ops)),
            Some(Operation::UndoPoint) => Some(self.command_step(&ops).await?),
            _ => None,
        };
        self.replica.commit_operations(ops).await?;
        if let Some(step) = step {
            self.history.add(step);
        }
        self.refresh().await
    }

    /// Writes every field again of the records that `ops` bring back from
    /// deleted. Another device may be blanking one ([`blank_old_deleted`]) that
    /// hasn't heard of it: these are later, so they win.
    async fn rewrite_revived(&mut self, ops: &mut Operations) -> Result<()> {
        let deleted = Some("deleted");
        let mut revived: HashMap<Uuid, HashSet<String>> = HashMap::new();
        for op in ops.iter() {
            if let Operation::Update {
                uuid,
                property,
                old_value,
                value,
                ..
            } = op
                && property == STATUS
                && old_value.as_deref() == deleted
                && value.as_deref() != deleted
            {
                revived.insert(*uuid, HashSet::from([MODIFIED.to_string()]));
            }
        }
        for op in ops.iter() {
            if let Operation::Update { uuid, property, .. } = op
                && let Some(written) = revived.get_mut(uuid)
            {
                written.insert(property.clone());
            }
        }
        for (uuid, written) in revived {
            let Some(data) = self.load_data(uuid).await? else {
                continue;
            };
            for (k, v) in data.iter().filter(|(k, _)| !written.contains(*k)) {
                ops.push(Operation::Update {
                    uuid,
                    property: k.clone(),
                    old_value: Some(v.clone()),
                    value: Some(v.clone()),
                    timestamp: chrono::Utc::now(),
                });
            }
        }
        Ok(())
    }

    /// Sets `modified` to now on every record `ops` create or change, unless
    /// `ops` set it themselves (a re-import keeps each record's own).
    async fn stamp_modified(&mut self, ops: &mut Operations) -> Result<()> {
        self.rewrite_revived(ops).await?;
        if !self.clock_offset.is_zero() {
            for op in ops.iter_mut() {
                if let Operation::Update { timestamp, .. } = op {
                    *timestamp += self.clock_offset;
                }
            }
        }
        let mut touched = Vec::new();
        let mut skip = HashSet::new();
        for op in ops.iter() {
            match op {
                Operation::Update { uuid, property, .. } if property == MODIFIED => {
                    skip.insert(*uuid);
                }
                Operation::Create { uuid } | Operation::Update { uuid, .. } => {
                    touched.push(*uuid);
                }
                // A removed record takes no more updates.
                Operation::Delete { uuid, .. } => {
                    skip.insert(*uuid);
                }
                Operation::UndoPoint => {}
            }
        }
        touched.retain(|uuid| skip.insert(*uuid));
        // One read per record is a transaction each; a big batch reads all.
        let mut current: HashMap<Uuid, Option<String>> = HashMap::new();
        if touched.len() > STAMP_ONE_BY_ONE {
            for (uuid, data) in self.all_data().await? {
                current.insert(uuid, data.get(MODIFIED).map(String::from));
            }
        } else {
            for uuid in &touched {
                let data = self.load_data(*uuid).await?;
                current.insert(*uuid, data.and_then(|d| d.get(MODIFIED).map(String::from)));
            }
        }
        let now = self.now();
        let stamp = encode_ts(now);
        for uuid in touched {
            let old_value = current.remove(&uuid).flatten();
            // Never back: a stamp from a clock ahead of this one stays.
            if old_value
                .as_deref()
                .and_then(decode_ts)
                .is_some_and(|t| t.timestamp() >= now.timestamp())
            {
                continue;
            }
            ops.push(Operation::Update {
                uuid,
                property: MODIFIED.to_string(),
                old_value,
                value: Some(stamp.clone()),
                timestamp: now,
            });
        }
        Ok(())
    }

    /// Loads the stored data for `uuid`, if the record exists.
    pub(crate) async fn load_data(&mut self, uuid: Uuid) -> Result<Option<TaskData>> {
        Ok(self.replica.get_task_data(uuid).await?)
    }

    /// Every stored record, including deleted tasks and the meta record.
    pub(crate) async fn all_data(&mut self) -> Result<HashMap<Uuid, TaskData>> {
        Ok(self.replica.all_task_data().await?)
    }

    /// Rebuilds the index from storage.
    async fn refresh(&mut self) -> Result<()> {
        let all = self.all_data().await?;
        self.index_from(all);
        Ok(())
    }

    /// Rebuilds the index from `all`, every stored record.
    fn index_from(&mut self, all: HashMap<Uuid, TaskData>) {
        let tz = self.tz;
        let records = all.into_iter().map(|(uuid, data)| {
            let map: HashMap<String, String> =
                data.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
            (uuid, parse_record(uuid, &map, tz))
        });
        self.index = Arc::new(Index::from_records(records, tz));
        self.newer = self.index.meta.schema > SCHEMA_VERSION;
    }

    /// Refuses writes and syncs once the data is from a newer Velvet.
    fn ensure_writable(&self) -> Result<()> {
        if self.newer {
            return Err(VelvetError::UpdateRequired);
        }
        Ok(())
    }

    /// Whether the data is from a newer Velvet (see [`Store::open_readable`]).
    pub fn needs_update(&self) -> bool {
        self.newer
    }

    /// The schema of the stored settings record (see [`schema_of`]).
    async fn stored_schema(&mut self) -> Result<Option<u32>> {
        let data = self.load_data(META_UUID).await?;
        Ok(data.and_then(|d| schema_of(&d, self.tz)))
    }

    /// Creates the settings record (schema 3) if absent and rejects schema 1
    /// data. Deliberately has no undo point, so this is never undoable.
    async fn ensure_schema(&mut self) -> Result<()> {
        let stored = self.stored_schema().await?;
        match stored {
            // Schema 1 stored the date in `due`; there is no migration.
            Some(1) => return Err(VelvetError::Corrupt("schema 1 data: re-import".into())),
            Some(_) => {}
            None => {
                let mut ops = Operations::new();
                // A synced record may already sit at `META_UUID` without being a settings
                // record: write onto it rather than creating it a second time.
                let mut data = match self.load_data(META_UUID).await? {
                    Some(existing) => existing,
                    None => TaskData::create(META_UUID, &mut ops),
                };
                write_meta_fields(&mut data, &MetaRecord::default(), None, &mut ops);
                self.replica.commit_operations(ops).await?;
            }
        }
        Ok(())
    }
}

/// The schema of the settings record `data`, if it is one: `velvet_schema`,
/// else the schema key of a schema 2 record, else 2.
fn schema_of(data: &TaskData, tz: Tz) -> Option<u32> {
    let map: HashMap<String, String> = data.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    if !matches!(parse_record(META_UUID, &map, tz), Record::Meta(_)) {
        return None;
    }
    let read = |k: &str| {
        map.get(k)
            .filter(|v| !v.is_empty())
            .and_then(|v| v.parse().ok())
    };
    Some(
        read(crate::keys::SCHEMA)
            .or_else(|| read(crate::keys::SCHEMA_2))
            .unwrap_or(2),
    )
}

/// Why schema 2 data (written by Velvet 0.7) is refused.
pub(crate) fn schema_2_data() -> VelvetError {
    VelvetError::Corrupt("schema 2 data: open it with Velvet 0.14 first".into())
}

/// Empties every task and list deleted and not modified for 180 days: only its
/// id, `status` and `modified` stay. TaskChampion's `expire_tasks` removes such a
/// record, and then a device or a server that still has the task can't tell that
/// it was deleted, and brings it back.
///
/// The changes have the time of the deletion, so every device ends up with the
/// same record, and a later change made elsewhere wins.
fn blank_old_deleted(
    all: &HashMap<Uuid, TaskData>,
    now: chrono::DateTime<chrono::Utc>,
) -> Operations {
    let limit = now - chrono::Duration::days(180);
    let mut ops = Operations::new();
    for (uuid, d) in all {
        let modified = d.get(MODIFIED).and_then(decode_ts);
        let Some(at) = modified.filter(|t| *t < limit) else {
            continue;
        };
        if d.get(STATUS) != Some("deleted") || *uuid == META_UUID {
            continue;
        }
        for (k, v) in d.iter().filter(|(k, _)| *k != STATUS && *k != MODIFIED) {
            ops.push(Operation::Update {
                uuid: *uuid,
                property: k.clone(),
                old_value: Some(v.clone()),
                value: None,
                timestamp: at,
            });
        }
    }
    ops
}

fn changed_at_every_try() -> VelvetError {
    VelvetError::SyncUnreachable("the server changed during every try".into())
}

/// Whether `records` hold at least one task or list that is not deleted.
/// Completed tasks count; the meta record never does. The time zone passed to
/// `parse_record` is irrelevant here: it affects only date fields, never
/// whether a record is a live task or list.
pub(crate) fn has_data(records: &HashMap<Uuid, TaskData>) -> bool {
    records.iter().any(|(uuid, data)| {
        let map: HashMap<String, String> =
            data.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        match parse_record(*uuid, &map, chrono_tz::UTC) {
            Record::Task(t) => t.status != crate::model::TaskStatus::Deleted,
            Record::List(l) => !l.deleted,
            Record::Meta(_) | Record::Ignored => false,
        }
    })
}

/// Building blocks for joining a sync key (see `join`).
impl<S: Storage> Store<S> {
    /// Local records whose uuid is not in `remote`, excluding the meta record.
    pub(crate) async fn own_records(
        &mut self,
        remote: &HashSet<Uuid>,
    ) -> Result<HashMap<Uuid, TaskData>> {
        let mut all = self.all_data().await?;
        all.retain(|uuid, _| *uuid != META_UUID && !remote.contains(uuid));
        Ok(all)
    }

    /// Every record, meta and deleted ones included, as plain property maps.
    pub(crate) async fn export_all(&mut self) -> Result<Vec<(Uuid, HashMap<String, String>)>> {
        Ok(self
            .all_data()
            .await?
            .into_iter()
            .map(|(uuid, data)| {
                (
                    uuid,
                    data.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
                )
            })
            .collect())
    }

    /// Commits each record as new, unsynced operations (a Create unless the
    /// record exists here already, then one Update per property), with no
    /// undo point.
    #[cfg(any(test, all(feature = "test-support", feature = "native")))]
    pub(crate) async fn import_as_new(
        &mut self,
        recs: Vec<(Uuid, HashMap<String, String>)>,
    ) -> Result<()> {
        let mut ops = Operations::new();
        for (uuid, props) in recs {
            let mut data = match self.load_data(uuid).await? {
                Some(existing) => existing,
                None => TaskData::create(uuid, &mut ops),
            };
            for (k, v) in props {
                data.update(k, Some(v), &mut ops);
            }
        }
        self.commit(ops).await
    }

    /// Commits `ops`, with the times they have, in place of the settings of a
    /// device that holds nothing else and never synced, with no undo point.
    /// `false`, with nothing changed, on any other device.
    pub(crate) async fn commit_in_place_of_settings(&mut self, ops: Operations) -> Result<bool> {
        self.ensure_writable()?;
        self.seen.holds_more.store(false, Ordering::Relaxed);
        self.seen.restores.store(true, Ordering::Relaxed);
        let done = self.replica.commit_operations(ops).await;
        self.seen.restores.store(false, Ordering::Relaxed);
        if self.seen.holds_more.swap(false, Ordering::Relaxed) {
            return Ok(false);
        }
        done?;
        self.history = undo::History::new();
        // For `ops` without settings.
        self.ensure_schema().await?;
        self.refresh().await?;
        Ok(true)
    }

    /// Writes every meta field as a fresh operation, with no undo point.
    pub(crate) async fn write_meta(&mut self, meta: &MetaRecord) -> Result<()> {
        let mut ops = Operations::new();
        let mut data = match self.load_data(META_UUID).await? {
            Some(existing) => existing,
            None => TaskData::create(META_UUID, &mut ops),
        };
        force_meta_fields(&mut data, meta, &mut ops);
        self.commit(ops).await
    }

    /// The time zone the store currently uses.
    pub(crate) fn tz(&self) -> Tz {
        self.tz
    }

    /// Whether this replica synced before.
    pub(crate) async fn has_synced(&mut self) -> Result<bool> {
        Ok(!self.unsynced_and_base().await?.1.is_nil())
    }

    /// Every operation not yet synced, undo points included, in order.
    pub async fn unsynced_operations(&mut self) -> Result<Vec<Operation>> {
        Ok(self.unsynced_and_base().await?.0)
    }

    /// [`Store::unsynced_operations`], and the version this replica last synced.
    async fn unsynced_and_base(&mut self) -> Result<(Vec<Operation>, Uuid)> {
        *self.want.lock().unwrap_or_else(|e| e.into_inner()) = tap::Want::Armed;
        let counted = self.replica.num_local_operations().await;
        let got = std::mem::take(&mut *self.want.lock().unwrap_or_else(|e| e.into_inner()));
        counted?;
        match got {
            tap::Want::Got(ops, base) => Ok((ops, base)),
            // TaskChampion counted without reading through the storage.
            _ => Err(VelvetError::Corrupt(
                "couldn't read the unsynced changes".into(),
            )),
        }
    }

    /// Unsynced local operations (for tests).
    #[cfg(test)]
    pub(crate) async fn num_local_operations(&mut self) -> Result<usize> {
        Ok(self.replica.num_local_operations().await?)
    }
}

#[cfg(test)]
mod tests {
    use crate::test_support::mem_store;

    const TZ: chrono_tz::Tz = chrono_tz::UTC;

    #[tokio::test]
    #[cfg(feature = "native")]
    async fn meta_created_once() {
        use crate::keys::META_UUID;
        use crate::store::Store;
        use taskchampion::SqliteStorage;
        use taskchampion::storage::AccessMode;
        // `TempDir` removes the directory even if an assertion panics.
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let open = || SqliteStorage::new(dir, AccessMode::ReadWrite, true);

        let mut first = Store::open(open().await.unwrap(), TZ).await.unwrap();
        let n1 = first.replica.num_local_operations().await.unwrap();
        assert!(n1 > 0);
        drop(first);

        let mut second = Store::open(open().await.unwrap(), TZ).await.unwrap();
        let n2 = second.replica.num_local_operations().await.unwrap();
        assert_eq!(n1, n2, "reopening must not write the meta record again");
        assert_eq!(second.index().meta.schema, 3);
        // Setup is not undoable.
        assert!(!second.undo().await.unwrap());
        assert!(
            second
                .replica
                .get_task_data(META_UUID)
                .await
                .unwrap()
                .is_some()
        );
    }

    #[tokio::test]
    #[cfg(feature = "native")]
    async fn schema1_is_rejected_at_open() {
        use crate::error::VelvetError;
        use crate::keys::{META_UUID, SCHEMA};
        use crate::store::Store;
        use taskchampion::SqliteStorage;
        use taskchampion::storage::AccessMode;
        let tmp = tempfile::tempdir().unwrap();
        let open = || SqliteStorage::new(tmp.path(), AccessMode::ReadWrite, true);
        let mut s = Store::open(open().await.unwrap(), TZ).await.unwrap();
        assert_eq!(s.index().meta.schema, 3);
        // Rewrite the stored meta record as schema 1, then reopen through `Store::open`.
        let mut ops = taskchampion::Operations::new();
        let mut data = s.replica.get_task_data(META_UUID).await.unwrap().unwrap();
        data.update(SCHEMA, Some("1".to_string()), &mut ops);
        s.replica.commit_operations(ops).await.unwrap();
        drop(s);
        let err = Store::open(open().await.unwrap(), TZ).await.err().unwrap();
        assert!(
            matches!(&err, VelvetError::Corrupt(m) if m == "schema 1 data: re-import"),
            "{err:?}"
        );
    }

    #[tokio::test]
    #[cfg(feature = "native")]
    async fn open_blanks_old_deleted_tasks() {
        use crate::keys::{MODIFIED, encode_ts};
        use crate::model::{ListKey, NewTask};
        use crate::store::Store;
        use taskchampion::SqliteStorage;
        use taskchampion::storage::AccessMode;
        let tmp = tempfile::tempdir().unwrap();
        let open = || SqliteStorage::new(tmp.path(), AccessMode::ReadWrite, true);
        let mut s = Store::open(open().await.unwrap(), TZ).await.unwrap();
        let new = |title: &str| NewTask {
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
        };
        let (old, recent) = (
            s.add_task(new("old")).await.unwrap(),
            s.add_task(new("recent")).await.unwrap(),
        );
        s.delete_task(old).await.unwrap();
        s.delete_task(recent).await.unwrap();
        // Back-date `old` past 180 days; `recent` keeps its stamp.
        let mut ops = taskchampion::Operations::new();
        let mut data = s.load_data(old.0).await.unwrap().unwrap();
        let when = chrono::Utc::now() - chrono::Duration::days(181);
        data.update(MODIFIED, Some(encode_ts(when)), &mut ops);
        s.replica.commit_operations(ops).await.unwrap();
        drop(s);

        let mut s = Store::open(open().await.unwrap(), TZ).await.unwrap();
        // The record stays, so that it can't be taken for one that was lost.
        let data = s.load_data(old.0).await.unwrap().unwrap();
        let mut left: Vec<_> = data.iter().map(|(k, v)| (&**k, v.clone())).collect();
        left.sort();
        assert_eq!(
            left,
            [("modified", encode_ts(when)), ("status", "deleted".into())]
        );
        // Every device makes the same change, and a later one wins.
        for op in s.unsynced_operations().await.unwrap() {
            if let taskchampion::Operation::Update {
                uuid,
                value: None,
                timestamp,
                ..
            } = op
            {
                assert_eq!((uuid, timestamp.timestamp()), (old.0, when.timestamp()));
            }
        }
        let data = s.load_data(recent.0).await.unwrap().unwrap();
        assert_eq!(data.get("description"), Some("recent"));
        // Once is enough.
        let sent = s.num_local_operations().await.unwrap();
        drop(s);
        let mut s = Store::open(open().await.unwrap(), TZ).await.unwrap();
        assert_eq!(s.num_local_operations().await.unwrap(), sent);
        // An undo doesn't bring it back.
        assert!(!s.undo().await.unwrap());
    }

    fn full_reads<S: taskchampion::storage::Storage>(s: &super::Store<S>) -> usize {
        s.seen.full_reads.load(std::sync::atomic::Ordering::Relaxed)
    }

    fn sync_completes<S: taskchampion::storage::Storage>(s: &super::Store<S>) -> usize {
        s.seen
            .sync_completes
            .load(std::sync::atomic::Ordering::Relaxed)
    }

    #[tokio::test]
    #[cfg(feature = "native")]
    async fn opening_current_data_reads_the_records_once() {
        use crate::store::Store;
        use taskchampion::SqliteStorage;
        use taskchampion::storage::AccessMode;
        let tmp = tempfile::tempdir().unwrap();
        let open = || SqliteStorage::new(tmp.path(), AccessMode::ReadWrite, true);
        let mut s = Store::open(open().await.unwrap(), TZ).await.unwrap();
        s.create_list("Work").await.unwrap();
        let before = s.index().clone();
        drop(s);

        let s = Store::open(open().await.unwrap(), TZ).await.unwrap();
        assert_eq!(full_reads(&s), 1);
        assert_eq!(*s.index(), before);
    }

    /// Taskwarrior removes a deleted task after as many days.
    #[tokio::test]
    #[cfg(feature = "native")]
    async fn open_blanks_at_taskchampions_limit() {
        use crate::keys::{MODIFIED, encode_ts};
        use crate::store::Store;
        use taskchampion::SqliteStorage;
        use taskchampion::storage::AccessMode;
        let limit = chrono::Duration::days(180);
        let minute = chrono::Duration::minutes(1);
        for (status, age, kept) in [
            ("deleted", limit - minute, true),
            ("deleted", limit + minute, false),
            ("completed", limit + minute, true),
        ] {
            let tmp = tempfile::tempdir().unwrap();
            let open = || SqliteStorage::new(tmp.path(), AccessMode::ReadWrite, true);
            let mut s = Store::open(open().await.unwrap(), TZ).await.unwrap();
            let uuid = Uuid::new_v4();
            let mut ops = taskchampion::Operations::new();
            let mut data = taskchampion::TaskData::create(uuid, &mut ops);
            data.update("status", Some(status.into()), &mut ops);
            data.update("description", Some("x".into()), &mut ops);
            let modified = encode_ts(chrono::Utc::now() - age);
            data.update(MODIFIED, Some(modified), &mut ops);
            s.replica.commit_operations(ops).await.unwrap();
            drop(s);
            let mut s = Store::open(open().await.unwrap(), TZ).await.unwrap();
            let data = s.load_data(uuid).await.unwrap().unwrap();
            assert_eq!(data.has("description"), kept, "{status} {age}");
        }
    }

    #[tokio::test]
    #[cfg(feature = "native")]
    async fn a_connection_is_kept_only_for_the_same_session_and_key() {
        use crate::error::VelvetError;
        use crate::test_support::{Account, spawn_velvet_server};
        let Some(srv) = spawn_velvet_server() else {
            return;
        };
        let acct = Account::new(&srv).await;
        let cfg = acct.config(false);
        let mut s = mem_store(TZ).await;
        s.create_list("One").await.unwrap();
        s.sync(&cfg).await.unwrap();
        assert!(s.connection.is_none(), "kept outside a browser");
        s.keep_connection = true;
        s.sync(&cfg).await.unwrap();
        let first = s.connection.as_ref().unwrap().id();
        s.create_list("Two").await.unwrap();
        assert!(s.sync(&cfg).await.unwrap().sent);
        let again = s.connection.as_ref().unwrap().id();
        assert!(std::sync::Arc::ptr_eq(&first, &again), "not kept");

        // A read that fails isn't tried again and again: only after a sync.
        s.journal_new().clear();
        s.noted_to = None;
        let proxy = crate::test_support::fault_proxy(&srv.url);
        let through = crate::sync::SyncConfig {
            url: cfg.url.replace(&srv.url, &proxy.url),
            ..cfg.clone()
        };
        s.sync(&through).await.unwrap();
        assert!(s.can_read_earlier());
        proxy.refuse_once("get-child-version/");
        s.read_earlier(1).await;
        assert!(proxy.refused() && s.gap.is_some() && !s.can_read_earlier());
        s.sync(&through).await.unwrap();
        while s.can_read_earlier() {
            s.read_earlier(1).await;
        }
        assert_eq!(s.gap, None);
        s.sync(&cfg).await.unwrap();

        // Something to pull, so that the key matters.
        let mut other = mem_store(TZ).await;
        other
            .sync(&acct.device().await.config(false))
            .await
            .unwrap();
        other.create_list("Three").await.unwrap();
        other
            .sync(&acct.device().await.config(false))
            .await
            .unwrap();

        let mut wrong_key = cfg.clone();
        wrong_key.secret = b"another secret".to_vec();
        let e = s.sync(&wrong_key).await.unwrap_err();
        assert!(matches!(e, VelvetError::SyncRejected(_)), "{e:?}");
        assert!(s.connection.is_none(), "kept after a failure");
        // Also when it is combined with all that the server has.
        let mut away = mem_store(TZ).await;
        away.create_list("Away").await.unwrap();
        let elsewhere = Account::new(&srv).await.config(false);
        away.sync(&elsewhere).await.unwrap();
        let e = away.sync_own(&wrong_key).await.unwrap_err();
        assert!(matches!(e, VelvetError::SyncRejected(_)), "{e:?}");

        s.sync(&cfg).await.unwrap();
        assert_eq!(s.index().lists.len(), 3);
        let mut no_session = cfg.clone();
        no_session.url = cfg.url.replace(acct.session.as_str(), &"A".repeat(43));
        assert_ne!(no_session.url, cfg.url);
        let e = s.sync(&no_session).await.unwrap_err();
        assert!(matches!(e, VelvetError::SignedOut), "{e:?}");
    }

    #[tokio::test]
    async fn a_sync_with_nothing_to_do_ends_early() {
        let shared = Rc::new(RefCell::new(Shared::default()));
        let mut sa: Box<dyn Server> = Box::new(FakeServer(shared.clone()));
        let mut sb: Box<dyn Server> = Box::new(FakeServer(shared.clone()));
        let mut a = mem_store(TZ).await;
        let mut b = mem_store(TZ).await;
        a.create_list("One").await.unwrap();
        assert!(a.sync_with(&mut sa, false).await.unwrap().sent);

        let (reads, completes) = (full_reads(&a), sync_completes(&a));
        let before = a.index().clone();
        let out = a.sync_with(&mut sa, false).await.unwrap();
        assert!(!out.changed && !out.sent);
        assert_eq!(*a.index(), before);
        assert_eq!(sync_completes(&a), completes);
        assert_eq!(full_reads(&a), reads);

        // An undo point alone is nothing to send, but it has to be marked as
        // synced: an undo must not reach back over the sync.
        a.replica
            .commit_operations(vec![Operation::UndoPoint])
            .await
            .unwrap();
        a.sync_with(&mut sa, false).await.unwrap();
        assert_eq!(sync_completes(&a), completes + 1);
        assert!(a.unsynced_operations().await.unwrap().is_empty());

        // Something to pull is never skipped.
        b.create_list("Two").await.unwrap();
        b.sync_with(&mut sb, false).await.unwrap();
        assert!(a.sync_with(&mut sa, false).await.unwrap().changed);
        assert_eq!(a.index().lists.len(), 2);
        assert_eq!(sync_completes(&a), completes + 1);
    }

    fn new_task(title: &str) -> crate::model::NewTask {
        crate::model::NewTask {
            list: crate::model::ListKey::MyTasks,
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

    /// How many operations of `uuid` the storage holds, sent or not.
    async fn stored_ops<S: taskchampion::storage::Storage>(
        s: &mut super::Store<S>,
        uuid: Uuid,
    ) -> usize {
        s.replica.get_task_operations(uuid).await.unwrap().len()
    }

    #[cfg(feature = "native")]
    async fn sqlite(dir: &std::path::Path) -> taskchampion::SqliteStorage {
        use taskchampion::storage::AccessMode;
        taskchampion::SqliteStorage::new(dir, AccessMode::ReadWrite, true)
            .await
            .unwrap()
    }

    async fn stores_no_history<S: taskchampion::storage::Storage>(mut b: super::Store<S>) {
        let shared = Rc::new(RefCell::new(Shared::default()));
        let mut sa: Box<dyn Server> = Box::new(FakeServer(shared.clone()));
        let mut sb: Box<dyn Server> = Box::new(FakeServer(shared.clone()));
        let mut a = mem_store(TZ).await;
        let from_a = a.add_task(new_task("from a")).await.unwrap();
        a.sync_with(&mut sa, false).await.unwrap();
        let from_b = b.add_task(new_task("from b")).await.unwrap();
        // Pulls and sends in one sync.
        b.sync_with(&mut sb, false).await.unwrap();
        a.sync_with(&mut sa, false).await.unwrap();
        assert_eq!(b.index().tasks.len(), 2);
        assert_eq!(a.index().tasks, b.index().tasks);
        for id in [from_a, from_b] {
            assert_eq!(stored_ops(&mut a, id.0).await, 0);
            assert_eq!(stored_ops(&mut b, id.0).await, 0);
        }
        assert!(b.unsynced_operations().await.unwrap().is_empty());
        // What was sent is undone by a new change, which goes out too.
        assert!(b.undo().await.unwrap());
        assert!(b.sync_with(&mut sb, false).await.unwrap().sent);
        a.sync_with(&mut sa, false).await.unwrap();
        assert_eq!(a.index().tasks, b.index().tasks);
    }

    /// Nothing reads the operations of earlier syncs, and on IndexedDB they
    /// cost more than the rest of a sync.
    #[tokio::test]
    async fn a_sync_stores_no_history() {
        stores_no_history(mem_store(TZ).await).await;
        #[cfg(feature = "native")]
        {
            let tmp = tempfile::tempdir().unwrap();
            let b = super::Store::open(sqlite(tmp.path()).await, TZ)
                .await
                .unwrap();
            stores_no_history(b).await;
        }
    }

    /// Operations from before this version stay where they are, and are
    /// never sent again.
    #[tokio::test]
    #[cfg(feature = "native")]
    async fn old_history_is_left_alone() {
        use crate::store::Store;
        let shared = Rc::new(RefCell::new(Shared::default()));
        let mut sa: Box<dyn Server> = Box::new(FakeServer(shared.clone()));
        let mut sb: Box<dyn Server> = Box::new(FakeServer(shared.clone()));
        let tmp = tempfile::tempdir().unwrap();
        let mut s = Store::open(sqlite(tmp.path()).await, TZ).await.unwrap();
        let old = s.add_task(new_task("old")).await.unwrap();
        drop(s);
        // As TaskChampion syncs by itself: it keeps the operations.
        let mut raw = taskchampion::Replica::new(sqlite(tmp.path()).await);
        raw.sync(&mut sa, false).await.unwrap();
        let kept = raw.get_task_operations(old.0).await.unwrap().len();
        assert!(kept > 0);
        drop(raw);

        let mut s = Store::open(sqlite(tmp.path()).await, TZ).await.unwrap();
        let new = s.add_task(new_task("new")).await.unwrap();
        let sent = shared.borrow().versions.len();
        s.sync_with(&mut sa, false).await.unwrap();
        s.sync_with(&mut sa, false).await.unwrap();
        assert_eq!(shared.borrow().versions.len(), sent + 1);
        assert_eq!(stored_ops(&mut s, old.0).await, kept);
        assert_eq!(stored_ops(&mut s, new.0).await, 0);
        let mut b = mem_store(TZ).await;
        b.sync_with(&mut sb, false).await.unwrap();
        assert_eq!(b.index().tasks, s.index().tasks);
    }

    /// What a join on a new device relies on: a bare store counts as empty, so
    /// it starts from the snapshot and replays only what came after it.
    #[tokio::test]
    async fn a_bare_store_starts_from_the_snapshot() {
        use taskchampion::storage::inmemory::InMemoryStorage;
        let shared = Rc::new(RefCell::new(Shared::default()));
        let mut sa: Box<dyn Server> = Box::new(FakeServer(shared.clone()));
        let mut sb: Box<dyn Server> = Box::new(FakeServer(shared.clone()));
        shared.borrow_mut().wants_snapshots = true;
        let mut a = mem_store(TZ).await;
        for i in 0..5 {
            a.add_task(new_task(&format!("t{i}"))).await.unwrap();
            a.sync_with(&mut sa, false).await.unwrap();
        }
        shared.borrow_mut().wants_snapshots = false;
        a.add_task(new_task("later")).await.unwrap();
        a.sync_with(&mut sa, false).await.unwrap();

        shared.borrow_mut().pulled = 0;
        let mut b = super::Store::open_bare(InMemoryStorage::new(), TZ)
            .await
            .unwrap();
        b.sync_with(&mut sb, false).await.unwrap();
        assert_eq!(shared.borrow().pulled, 1);
        assert_eq!(b.index(), a.index());
        assert!(b.unsynced_operations().await.unwrap().is_empty());
    }

    /// A device that never synced has only its settings, here with a new name.
    async fn joins_in_place<S: taskchampion::storage::Storage>(storage: S) {
        use crate::model::ListKey;
        let shared = Rc::new(RefCell::new(Shared::default()));
        let mut sa: Box<dyn Server> = Box::new(FakeServer(shared.clone()));
        let mut sb: Box<dyn Server> = Box::new(FakeServer(shared.clone()));
        shared.borrow_mut().wants_snapshots = true;
        let mut a = mem_store(TZ).await;
        a.add_task(new_task("one")).await.unwrap();
        a.sync_with(&mut sa, false).await.unwrap();
        shared.borrow_mut().wants_snapshots = false;
        for title in ["two", "three"] {
            a.add_task(new_task(title)).await.unwrap();
            a.sync_with(&mut sa, false).await.unwrap();
        }

        let mut b = super::Store::open(storage, TZ).await.unwrap();
        b.rename_list(&ListKey::MyTasks, "Mine").await.unwrap();
        let (index, ops) = (b.index_arc(), b.unsynced_operations().await.unwrap());
        // It fails after the snapshot and a version: all of it is undone.
        shared.borrow_mut().pulled = 0;
        shared.borrow_mut().fail_after = Some(1);
        b.seen
            .drops_settings
            .store(true, std::sync::atomic::Ordering::Relaxed);
        assert!(b.sync_with(&mut sb, false).await.is_err());
        assert_eq!(*b.index_arc(), *index);
        assert_eq!(b.unsynced_operations().await.unwrap(), ops);

        shared.borrow_mut().pulled = 0;
        shared.borrow_mut().fail_after = None;
        b.seen
            .drops_settings
            .store(true, std::sync::atomic::Ordering::Relaxed);
        b.sync_with(&mut sb, false).await.unwrap();
        assert_eq!(shared.borrow().pulled, 2, "from the snapshot");
        assert_eq!(b.index(), a.index());
        assert_eq!(shared.borrow().versions.len(), 3, "nothing was sent");
        assert!(b.unsynced_operations().await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_new_device_syncs_in_place_of_its_settings() {
        use taskchampion::storage::inmemory::InMemoryStorage;
        joins_in_place(InMemoryStorage::new()).await;
        #[cfg(feature = "native")]
        {
            use taskchampion::{SqliteStorage, storage::AccessMode};
            let tmp = tempfile::tempdir().unwrap();
            let s = SqliteStorage::new(tmp.path(), AccessMode::ReadWrite, true);
            joins_in_place(s.await.unwrap()).await;
        }
    }

    /// Another process (`velvet add` during `velvet login`) adds a task once
    /// this one has looked: the sync sees it and leaves everything alone.
    #[cfg(feature = "native")]
    #[tokio::test]
    async fn a_task_added_meanwhile_is_not_replaced() {
        use taskchampion::{SqliteStorage, storage::AccessMode};
        let shared = Rc::new(RefCell::new(Shared::default()));
        let mut sa: Box<dyn Server> = Box::new(FakeServer(shared.clone()));
        let mut sb: Box<dyn Server> = Box::new(FakeServer(shared.clone()));
        let mut a = mem_store(TZ).await;
        a.add_task(new_task("theirs")).await.unwrap();
        a.sync_with(&mut sa, false).await.unwrap();

        let tmp = tempfile::tempdir().unwrap();
        let open = || SqliteStorage::new(tmp.path(), AccessMode::ReadWrite, true);
        let mut b = super::Store::open(open().await.unwrap(), TZ).await.unwrap();
        assert!(b.holds_only_settings().await.unwrap());
        let mut other = super::Store::open(open().await.unwrap(), TZ).await.unwrap();
        let mine = other.add_task(new_task("mine")).await.unwrap();

        b.seen
            .drops_settings
            .store(true, std::sync::atomic::Ordering::Relaxed);
        assert!(b.sync_with(&mut sb, false).await.is_err());
        assert!(b.seen.holds_more.load(std::sync::atomic::Ordering::Relaxed));
        // The usual sync then keeps both.
        b.sync_with(&mut sb, false).await.unwrap();
        assert_eq!(b.index().tasks.len(), 2);
        assert!(b.index().tasks.contains_key(&mine));
    }

    #[tokio::test]
    async fn a_failed_sync_keeps_the_unsent_edits() {
        let shared = Rc::new(RefCell::new(Shared::default()));
        let mut sa: Box<dyn Server> = Box::new(FakeServer(shared.clone()));
        let mut sb: Box<dyn Server> = Box::new(FakeServer(shared.clone()));
        let mut a = mem_store(TZ).await;
        let mut b = mem_store(TZ).await;
        a.add_task(new_task("from a")).await.unwrap();
        a.sync_with(&mut sa, false).await.unwrap();
        b.add_task(new_task("from b")).await.unwrap();
        let unsent = b.unsynced_operations().await.unwrap();
        shared.borrow_mut().fail_add = true;
        b.sync_with(&mut sb, false).await.unwrap_err();
        assert_eq!(b.unsynced_operations().await.unwrap(), unsent);
        shared.borrow_mut().fail_add = false;
        assert!(b.sync_with(&mut sb, false).await.unwrap().sent);
        a.sync_with(&mut sa, false).await.unwrap();
        assert_eq!(a.index().tasks.len(), 2);
        assert_eq!(a.index().tasks, b.index().tasks);
    }

    /// Too many to take out one by one: TaskChampion marks them instead.
    #[tokio::test]
    async fn a_big_upload_still_completes() {
        let shared = Rc::new(RefCell::new(Shared::default()));
        let mut sa: Box<dyn Server> = Box::new(FakeServer(shared.clone()));
        let mut sb: Box<dyn Server> = Box::new(FakeServer(shared.clone()));
        let mut a = mem_store(TZ).await;
        let mut b = mem_store(TZ).await;
        for i in 0..40 {
            a.add_task(new_task(&format!("t{i}"))).await.unwrap();
        }
        assert!(a.unsynced_operations().await.unwrap().len() > super::tap::REMOVE_AT_MOST);
        a.sync_with(&mut sa, false).await.unwrap();
        assert!(a.unsynced_operations().await.unwrap().is_empty());
        assert!(!a.sync_with(&mut sa, false).await.unwrap().sent);
        b.sync_with(&mut sb, false).await.unwrap();
        assert_eq!(a.index().tasks, b.index().tasks);
    }

    #[tokio::test]
    async fn a_sync_reads_the_tasks_once() {
        let shared = Rc::new(RefCell::new(Shared::default()));
        let mut sa: Box<dyn Server> = Box::new(FakeServer(shared.clone()));
        let mut sb: Box<dyn Server> = Box::new(FakeServer(shared.clone()));
        let mut a = mem_store(TZ).await;
        let mut b = mem_store(TZ).await;
        a.sync_with(&mut sa, false).await.unwrap();
        b.sync_with(&mut sb, false).await.unwrap();

        a.add_task(new_task("t")).await.unwrap();
        let reads = full_reads(&a);
        assert!(a.sync_with(&mut sa, false).await.unwrap().sent);
        assert_eq!(full_reads(&a), reads + 1, "sending");
        a.sync_with(&mut sa, false).await.unwrap();
        assert_eq!(full_reads(&a), reads + 1, "nothing to do");
        let reads = full_reads(&b);
        assert!(b.sync_with(&mut sb, false).await.unwrap().changed);
        assert_eq!(full_reads(&b), reads + 1, "receiving");
    }

    #[tokio::test]
    async fn ensure_schema_with_non_meta_record_at_meta_uuid() {
        use crate::keys::{KIND, KIND_SETTINGS, META_UUID, STATUS};
        let mut s = mem_store(TZ).await;
        // Turn the meta record into a plain pending task titled "x".
        let mut ops = taskchampion::Operations::new();
        let mut data = s.replica.get_task_data(META_UUID).await.unwrap().unwrap();
        data.update(KIND, None, &mut ops);
        data.update(STATUS, Some("pending".to_string()), &mut ops);
        data.update("description", Some("x".to_string()), &mut ops);
        s.replica.commit_operations(ops).await.unwrap();
        let before = s.replica.get_task_data(META_UUID).await.unwrap().unwrap();
        assert_eq!(before.get(KIND), None);

        s.ensure_schema().await.unwrap();
        s.refresh().await.unwrap();
        let after = s.replica.get_task_data(META_UUID).await.unwrap().unwrap();
        assert_eq!(after.get(KIND), Some(KIND_SETTINGS));
        assert_eq!(s.index().meta.schema, 3);
        let creates = s
            .replica
            .get_task_operations(META_UUID)
            .await
            .unwrap()
            .iter()
            .filter(|o| matches!(o, taskchampion::Operation::Create { .. }))
            .count();
        assert_eq!(creates, 1, "the existing record must not be created again");
    }

    fn modified_of(data: &taskchampion::TaskData) -> Option<i64> {
        data.get(crate::keys::MODIFIED)
            .and_then(crate::keys::decode_ts)
            .map(|t| t.timestamp())
    }

    #[tokio::test]
    async fn commands_stamp_modified() {
        use crate::model::{ListKey, NewTask, TaskPatch};
        let mut s = mem_store(TZ).await;
        let before = chrono::Utc::now().timestamp();
        let id = s
            .add_task(NewTask {
                list: ListKey::MyTasks,
                parent: None,
                title: "a".into(),
                details: String::new(),
                when: None,
                deadline: None,
                starred: false,
                repeat: None,
                nag: None,
                priority: None,
                tags: vec![],
            })
            .await
            .unwrap();
        let created = modified_of(&s.load_data(id.0).await.unwrap().unwrap()).unwrap();
        assert!(created >= before, "{created} < {before}");
        // Back-date it, then edit: the stamp moves to now, once per record.
        let mut ops = taskchampion::Operations::new();
        let mut data = s.load_data(id.0).await.unwrap().unwrap();
        data.update(crate::keys::MODIFIED, Some("1000".into()), &mut ops);
        s.replica.commit_operations(ops).await.unwrap();
        s.update_task(
            id,
            TaskPatch {
                title: Some("b".into()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        let ops = s.replica.get_undo_operations().await.unwrap();
        let stamps: Vec<_> = ops
            .iter()
            .filter(|o| matches!(o, Operation::Update { property, .. } if property == crate::keys::MODIFIED))
            .collect();
        assert_eq!(stamps.len(), 1, "{ops:?}");
        assert!(
            matches!(stamps[0], Operation::Update { old_value, .. } if old_value.as_deref() == Some("1000"))
        );
        assert!(modified_of(&s.load_data(id.0).await.unwrap().unwrap()).unwrap() >= before);
        // Undo restores the old stamp with the old title.
        assert!(s.undo().await.unwrap());
        assert_eq!(
            modified_of(&s.load_data(id.0).await.unwrap().unwrap()),
            Some(1000)
        );
    }

    #[tokio::test]
    async fn stamping_many_records_and_a_stamp_ahead() {
        let mut s = mem_store(TZ).await;
        let before = chrono::Utc::now().timestamp();
        // More records than are read one by one.
        let ids: Vec<Uuid> = (0..20).map(|i| Uuid::from_u128(100 + i)).collect();
        let recs = ids
            .iter()
            .map(|u| {
                let props = std::collections::HashMap::from([
                    ("description".to_string(), "x".to_string()),
                    ("status".to_string(), "pending".to_string()),
                ]);
                (*u, props)
            })
            .collect();
        s.import_as_new(recs).await.unwrap();
        for u in &ids {
            let m = modified_of(&s.load_data(*u).await.unwrap().unwrap()).unwrap();
            assert!(m >= before, "{m}");
        }
        // A stamp from a clock ahead of this one is not moved back.
        let mut ops = taskchampion::Operations::new();
        let mut data = s.load_data(ids[0]).await.unwrap().unwrap();
        data.update(crate::keys::MODIFIED, Some("4000000000".into()), &mut ops);
        s.replica.commit_operations(ops).await.unwrap();
        s.update_task(
            crate::model::TaskId(ids[0]),
            crate::model::TaskPatch {
                title: Some("y".into()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        assert_eq!(
            modified_of(&s.load_data(ids[0]).await.unwrap().unwrap()),
            Some(4000000000)
        );
    }

    #[tokio::test]
    async fn a_given_modified_is_kept() {
        // An import carries each record's own stamp.
        let mut s = mem_store(TZ).await;
        let u = Uuid::from_u128(7);
        let props = std::collections::HashMap::from([
            ("description".to_string(), "x".to_string()),
            ("status".to_string(), "pending".to_string()),
            (crate::keys::MODIFIED.to_string(), "1234".to_string()),
        ]);
        s.import_as_new(vec![(u, props)]).await.unwrap();
        assert_eq!(
            modified_of(&s.load_data(u).await.unwrap().unwrap()),
            Some(1234)
        );
    }

    #[tokio::test]
    async fn noop_command_does_not_consume_undo_step() {
        let mut s = mem_store(TZ).await;
        let k = s.create_list("Work").await.unwrap();
        s.rename_list(&k, "Work").await.unwrap();
        s.set_list_sort(&k, crate::SortMode::MyOrder).await.unwrap();
        assert!(s.undo().await.unwrap());
        assert_eq!(
            crate::views::lists(
                s.index(),
                crate::test_support::today(),
                crate::test_support::now()
            )
            .len(),
            1,
            "undo reverted the create"
        );
        assert!(!s.undo().await.unwrap());
    }

    use std::cell::RefCell;
    use taskchampion::Operation;
    use uuid::Uuid;
    type Result<T> = std::result::Result<T, taskchampion::Error>;
    use std::rc::Rc;
    use taskchampion::server::{
        AddVersionResult, GetVersionResult, HistorySegment, Server, Snapshot, SnapshotUrgency,
        VersionId,
    };

    /// In-memory server shared between replicas; can be told to reject pushes,
    /// or to take them and fail before it answers.
    #[derive(Default)]
    pub(super) struct Shared {
        /// Fails once this many versions were handed out.
        fail_after: Option<usize>,
        versions: Vec<(VersionId, VersionId, HistorySegment)>,
        pub(super) fail_add: bool,
        pub(super) lose_answer: bool,
        snapshot: Option<(VersionId, Snapshot)>,
        wants_snapshots: bool,
        /// How many versions were handed out.
        pulled: usize,
    }
    pub(super) struct FakeServer(pub(super) Rc<RefCell<Shared>>);

    #[async_trait::async_trait(?Send)]
    impl Server for FakeServer {
        async fn add_version(
            &mut self,
            parent: VersionId,
            seg: HistorySegment,
        ) -> Result<(AddVersionResult, SnapshotUrgency)> {
            let mut s = self.0.borrow_mut();
            if s.fail_add {
                return Err(taskchampion::Error::Server("push failed".into()));
            }
            let latest = s.versions.last().map(|v| v.0).unwrap_or(Uuid::nil());
            if latest != parent {
                return Ok((
                    AddVersionResult::ExpectedParentVersion(latest),
                    SnapshotUrgency::None,
                ));
            }
            let id = Uuid::new_v4();
            s.versions.push((id, parent, seg));
            if s.lose_answer {
                return Err(taskchampion::Error::Server("no answer".into()));
            }
            let urgency = if s.wants_snapshots {
                SnapshotUrgency::High
            } else {
                SnapshotUrgency::None
            };
            Ok((AddVersionResult::Ok(id), urgency))
        }
        async fn get_child_version(&mut self, parent: VersionId) -> Result<GetVersionResult> {
            let mut s = self.0.borrow_mut();
            if s.fail_after.is_some_and(|n| s.pulled >= n) {
                return Err(taskchampion::Error::Server("pull failed".into()));
            }
            let found = s.versions.iter().find(|v| v.1 == parent).cloned();
            s.pulled += usize::from(found.is_some());
            Ok(found
                .map(|v| GetVersionResult::Version {
                    version_id: v.0,
                    parent_version_id: v.1,
                    history_segment: v.2.clone(),
                })
                .unwrap_or(GetVersionResult::NoSuchVersion))
        }
        async fn add_snapshot(&mut self, v: VersionId, snapshot: Snapshot) -> Result<()> {
            self.0.borrow_mut().snapshot = Some((v, snapshot));
            Ok(())
        }
        async fn get_snapshot(&mut self) -> Result<Option<(VersionId, Snapshot)>> {
            Ok(self.0.borrow().snapshot.clone())
        }
        async fn latest_version_id(&mut self) -> Result<VersionId> {
            Ok(self
                .0
                .borrow()
                .versions
                .last()
                .map(|v| v.0)
                .unwrap_or(Uuid::nil()))
        }
    }

    #[tokio::test]
    async fn failed_push_leaves_state_consistent_and_retry_converges() {
        let shared = Rc::new(RefCell::new(Shared::default()));
        let mut a = mem_store(TZ).await;
        let mut b = mem_store(TZ).await;
        let mut sa: Box<dyn Server> = Box::new(FakeServer(shared.clone()));
        let mut sb: Box<dyn Server> = Box::new(FakeServer(shared.clone()));
        a.create_list("From A").await.unwrap();
        a.sync_with(&mut sa, false).await.unwrap();
        // B has a local change, so its sync pulls A's version and then pushes.
        b.create_list("From B").await.unwrap();
        let before = b.index().clone();
        shared.borrow_mut().fail_add = true;
        assert!(b.sync_with(&mut sb, false).await.is_err());
        // TaskChampion syncs in one transaction, so the failure rolls back;
        // the index must match storage either way.
        let all = b.replica.all_task_data().await.unwrap().len();
        // `all` also counts the meta record, which is in neither map.
        assert_eq!(b.index().tasks.len() + b.index().lists.len() + 1, all);
        assert_eq!(*b.index(), before);
        // Recovers once the server accepts pushes, and gets A's data.
        shared.borrow_mut().fail_add = false;
        let out = b.sync_with(&mut sb, false).await.unwrap();
        assert!(out.changed);
        let names: Vec<String> = crate::views::lists(
            b.index(),
            crate::test_support::today(),
            crate::test_support::now(),
        )
        .into_iter()
        .map(|l| l.name)
        .collect();
        assert!(names.contains(&"From A".to_string()), "{names:?}");
    }

    // ---- Velvet 0.7 (schema 2) data is refused or not understood, and the newer-schema stop ----

    /// Writes `records` as a 0.7 device does, onto records that are there or new
    /// ones, as one command (with its undo point).
    async fn commit_07<S: taskchampion::storage::Storage>(
        s: &mut super::Store<S>,
        records: &[(Uuid, &[(&str, &str)])],
    ) {
        let mut ops = vec![Operation::UndoPoint];
        for (uuid, props) in records {
            let mut data = match s.load_data(*uuid).await.unwrap() {
                Some(data) => data,
                None => taskchampion::TaskData::create(*uuid, &mut ops),
            };
            for (k, v) in *props {
                data.update(*k, Some(v.to_string()), &mut ops);
            }
        }
        s.replica.commit_operations(ops).await.unwrap();
    }

    /// The settings record of 0.7.
    const SETTINGS_07: &[(&str, &str)] = &[
        ("status", crate::keys::STATUS_META),
        ("prio.kind", "meta"),
        ("prio.schema", "2"),
        ("prio.my_tasks_name", "Old name"),
        ("prio.order", "z"),
        ("prio.sort", "title"),
    ];

    /// A task as 0.7 stores it, scheduled all day on 2026-01-20 (noon in New
    /// York).
    const TASK_07: &[(&str, &str)] = &[
        ("description", "from 0.7"),
        ("status", "pending"),
        ("entry", "1700000000"),
        ("scheduled", "1768928400"),
        ("prio.allday", "2026-01-20"),
        ("prio.details", "0.7 notes"),
    ];

    const NY: chrono_tz::Tz = chrono_tz::America::New_York;

    async fn old_device() -> super::Store<taskchampion::storage::inmemory::InMemoryStorage> {
        super::Store::open_bare(taskchampion::storage::inmemory::InMemoryStorage::new(), NY)
            .await
            .unwrap()
    }

    /// Every stored record, as plain maps.
    async fn records<S: taskchampion::storage::Storage>(
        s: &mut super::Store<S>,
    ) -> std::collections::BTreeMap<Uuid, std::collections::BTreeMap<String, String>> {
        let all = s.all_data().await.unwrap();
        let map =
            |d: taskchampion::TaskData| d.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        all.into_iter().map(|(u, d)| (u, map(d))).collect()
    }

    #[tokio::test]
    #[cfg(feature = "native")]
    async fn schema_2_data_is_refused_and_left_as_it_is() {
        use crate::error::VelvetError;
        use crate::keys::META_UUID;
        use taskchampion::storage::AccessMode;
        use taskchampion::{Replica, SqliteStorage};
        let tmp = tempfile::tempdir().unwrap();
        let open = || SqliteStorage::new(tmp.path(), AccessMode::ReadWrite, true);
        // Also an old deleted task, which opening would blank.
        let deleted: &[(&str, &str)] = &[
            ("description", "gone"),
            ("status", "deleted"),
            ("modified", "1600000000"),
        ];
        let mut s = super::Store::open_bare(open().await.unwrap(), NY)
            .await
            .unwrap();
        commit_07(
            &mut s,
            &[
                (META_UUID, SETTINGS_07),
                (Uuid::from_u128(1), TASK_07),
                (Uuid::from_u128(2), deleted),
            ],
        )
        .await;
        let before = records(&mut s).await;
        let ops = s.num_local_operations().await.unwrap();
        drop(s);

        for how in 0..3 {
            let storage = open().await.unwrap();
            let err = match how {
                0 => super::Store::open(storage, NY).await,
                1 => super::Store::open_readable(storage, NY).await,
                _ => super::Store::open_bare(storage, NY).await,
            }
            .err()
            .unwrap();
            assert!(
                matches!(&err, VelvetError::Corrupt(m) if m == "schema 2 data: open it with Velvet 0.14 first"),
                "{err:?}"
            );
        }

        let mut replica = Replica::new(open().await.unwrap());
        let all = replica.all_task_data().await.unwrap();
        assert_eq!(all.len(), before.len());
        for (uuid, data) in all {
            let now: std::collections::BTreeMap<String, String> =
                data.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
            assert_eq!(now, before[&uuid]);
        }
        assert_eq!(replica.num_local_operations().await.unwrap(), ops);
        assert_eq!(replica.num_undo_points().await.unwrap(), 1);
    }

    #[tokio::test]
    async fn schema_1_legacy_data_is_still_rejected() {
        use crate::keys::META_UUID;
        let mut b = old_device().await;
        commit_07(
            &mut b,
            &[(
                META_UUID,
                &[
                    ("status", crate::keys::STATUS_META),
                    ("prio.kind", "meta"),
                    ("prio.schema", "1"),
                ],
            )],
        )
        .await;
        let err = b.ensure_schema().await.unwrap_err();
        assert!(
            matches!(&err, crate::error::VelvetError::Corrupt(m) if m == "schema 1 data: re-import"),
            "{err:?}"
        );
    }

    /// An old device syncs its edits of tasks that a current one also has, and
    /// its settings and a task of its own: the current device opens as before,
    /// with its settings and tasks as they were, and so does a new one.
    #[tokio::test]
    #[cfg(feature = "native")]
    async fn late_schema2_data_from_sync_changes_nothing_here() {
        use crate::keys::META_UUID;
        use crate::model::{ListKey, NewTask, TaskId, When};
        use taskchampion::SqliteStorage;
        use taskchampion::storage::AccessMode;
        let day = |d| chrono::NaiveDate::from_ymd_opt(2026, 1, d).unwrap();
        let shared = Rc::new(RefCell::new(Shared::default()));
        let mut sa: Box<dyn Server> = Box::new(FakeServer(shared.clone()));
        let mut sb: Box<dyn Server> = Box::new(FakeServer(shared.clone()));

        let tmp = tempfile::tempdir().unwrap();
        let open = || SqliteStorage::new(tmp.path(), AccessMode::ReadWrite, true);
        let mut a = super::Store::open(open().await.unwrap(), NY).await.unwrap();
        a.create_list("Work").await.unwrap();
        let new = |title: &str, parent| NewTask {
            list: ListKey::Named("Work".into()),
            parent,
            title: title.into(),
            details: "notes".into(),
            when: Some(When::AllDay(day(20))),
            deadline: Some(day(25)),
            starred: true,
            repeat: None,
            nag: None,
            priority: None,
            tags: vec!["tag".into()],
        };
        let id = a.add_task(new("task", None)).await.unwrap();
        a.add_task(new("subtask", Some(id))).await.unwrap();
        a.sync_with(&mut sa, false).await.unwrap();
        let before = a.index().clone();
        let settings = records(&mut a).await[&META_UUID].clone();
        assert_eq!(settings["velvet_schema"], "3");

        let mut old = old_device().await;
        old.sync_with(&mut sb, false).await.unwrap();
        // What 0.7 writes for new notes, a star, a date, a deadline, a move and
        // a repeat: keys of its own, which this version does not read.
        let edit: &[(&str, &str)] = &[
            ("prio.details", "0.7 notes"),
            ("prio.starred_at", "1600000000"),
            ("prio.allday", "2026-01-02"),
            ("prio.deadline", "2026-01-03"),
            ("prio.order", "z"),
            ("prio.parent", "00000000-0000-0000-0000-000000000009"),
            ("prio.repeat", "FREQ=DAILY"),
        ];
        let own = Uuid::from_u128(9);
        commit_07(
            &mut old,
            &[(id.0, edit), (META_UUID, SETTINGS_07), (own, TASK_07)],
        )
        .await;
        old.sync_with(&mut sb, false).await.unwrap();

        assert!(a.sync_with(&mut sa, false).await.unwrap().changed);
        let check = |index: &crate::index::Index| {
            assert_eq!(index.meta, before.meta);
            assert_eq!(index.lists, before.lists);
            for (id, task) in &before.tasks {
                assert_eq!(&index.tasks[id], task);
            }
            // The old device's own task comes as far as it is understood.
            let theirs = &index.tasks[&TaskId(own)];
            assert_eq!(
                (theirs.title.as_str(), theirs.details.as_str()),
                ("from 0.7", "")
            );
            assert_eq!(index.tasks.len(), before.tasks.len() + 1);
        };
        check(a.index());
        let now = records(&mut a).await[&META_UUID].clone();
        for (key, value) in &settings {
            if key != "modified" {
                assert_eq!(&now[key], value, "{key}");
            }
        }
        assert_eq!(now["prio.schema"], "2", "kept, and not understood");
        drop(a);
        let mut a = super::Store::open(open().await.unwrap(), NY).await.unwrap();
        check(a.index());
        a.sync_with(&mut sa, false).await.unwrap();
        assert!(a.unsynced_operations().await.unwrap().is_empty());

        // A new device.
        let mut sn: Box<dyn Server> = Box::new(FakeServer(shared.clone()));
        let mut n = mem_store(NY).await;
        n.sync_with(&mut sn, false).await.unwrap();
        check(n.index());
    }

    /// The old device's settings record can't take `velvet_schema` back to 2,
    /// whichever of the two made the account's first.
    #[tokio::test]
    async fn old_settings_do_not_replace_the_current_ones() {
        use crate::keys::META_UUID;
        for old_first in [false, true] {
            let shared = Rc::new(RefCell::new(Shared::default()));
            let mut sa: Box<dyn Server> = Box::new(FakeServer(shared.clone()));
            let mut sb: Box<dyn Server> = Box::new(FakeServer(shared.clone()));
            let mut a = mem_store(NY).await;
            a.create_list("Work").await.unwrap();
            let lists = a.index().lists.clone();
            let mut old = old_device().await;
            commit_07(&mut old, &[(META_UUID, SETTINGS_07)]).await;
            if old_first {
                old.sync_with(&mut sb, false).await.unwrap();
                a.sync_with(&mut sa, false).await.unwrap();
            } else {
                a.sync_with(&mut sa, false).await.unwrap();
                old.sync_with(&mut sb, false).await.unwrap();
                a.sync_with(&mut sa, false).await.unwrap();
            }
            let mut n = mem_store(NY).await;
            let mut sn: Box<dyn Server> = Box::new(FakeServer(shared.clone()));
            n.sync_with(&mut sn, false).await.unwrap();
            for s in [&mut a, &mut n] {
                assert_eq!(s.index().meta.schema, 3, "{old_first}");
                assert_eq!(s.index().meta.my_tasks_name, None, "{old_first}");
                assert_eq!(s.index().lists, lists, "{old_first}");
                let meta = s.load_data(META_UUID).await.unwrap().unwrap();
                assert_eq!(meta.get("velvet_schema"), Some("3"), "{old_first}");
                s.ensure_writable().unwrap();
            }
        }
    }

    #[tokio::test]
    #[cfg(feature = "native")]
    async fn newer_schema_stops() {
        use crate::error::VelvetError;
        use crate::keys::{META_UUID, SCHEMA};
        use crate::model::{ListKey, NewTask, TaskId};
        use taskchampion::SqliteStorage;
        use taskchampion::storage::AccessMode;
        let tmp = tempfile::tempdir().unwrap();
        let open = || SqliteStorage::new(tmp.path(), AccessMode::ReadWrite, true);
        let mut s = super::Store::open(open().await.unwrap(), TZ).await.unwrap();
        let id = s
            .add_task(NewTask {
                list: ListKey::MyTasks,
                parent: None,
                title: "kept".into(),
                details: String::new(),
                when: None,
                deadline: None,
                starred: false,
                repeat: None,
                nag: None,
                priority: None,
                tags: vec![],
            })
            .await
            .unwrap();
        let mut ops = taskchampion::Operations::new();
        let mut data = s.replica.get_task_data(META_UUID).await.unwrap().unwrap();
        data.update(SCHEMA, Some("4".to_string()), &mut ops);
        s.replica.commit_operations(ops).await.unwrap();
        drop(s);

        let err = super::Store::open(open().await.unwrap(), TZ)
            .await
            .err()
            .unwrap();
        assert_eq!(err, VelvetError::UpdateRequired);
        assert_eq!(err.to_string(), "Update Velvet to keep syncing");

        // Opened for reading, the tasks show and nothing writes.
        let mut s = super::Store::open_readable(open().await.unwrap(), TZ)
            .await
            .unwrap();
        assert!(s.needs_update());
        assert_eq!(s.index().task(id).map(|t| t.title.as_str()), Some("kept"));
        let refused = s.create_list("Work").await.unwrap_err();
        assert_eq!(refused, VelvetError::UpdateRequired);
        assert_eq!(s.undo().await.unwrap_err(), VelvetError::UpdateRequired);
        assert_eq!(
            s.complete(id).await.unwrap_err(),
            VelvetError::UpdateRequired
        );
        let shared = Rc::new(RefCell::new(Shared::default()));
        let mut server: Box<dyn Server> = Box::new(FakeServer(shared.clone()));
        assert_eq!(
            s.sync_with(&mut server, false).await.unwrap_err(),
            VelvetError::UpdateRequired
        );
        assert!(shared.borrow().versions.is_empty(), "nothing was uploaded");
        assert!(s.index().task(TaskId(id.0)).is_some());
    }

    #[tokio::test]
    async fn a_pull_of_newer_data_stops_this_device_after_that_sync() {
        use crate::error::VelvetError;
        use crate::keys::{META_UUID, SCHEMA};
        let shared = Rc::new(RefCell::new(Shared::default()));
        let mut sa: Box<dyn Server> = Box::new(FakeServer(shared.clone()));
        let mut sb: Box<dyn Server> = Box::new(FakeServer(shared.clone()));
        let mut a = mem_store(TZ).await;
        a.create_list("Mine").await.unwrap();
        a.sync_with(&mut sa, false).await.unwrap();
        let mut b = mem_store(TZ).await;
        b.sync_with(&mut sb, false).await.unwrap();
        // B is a newer Velvet: it raises the schema and syncs.
        let mut ops = taskchampion::Operations::new();
        let mut data = b.replica.get_task_data(META_UUID).await.unwrap().unwrap();
        data.update(SCHEMA, Some("4".to_string()), &mut ops);
        b.replica.commit_operations(ops).await.unwrap();
        b.sync_with(&mut sb, false).await.unwrap_err();
        let mut b2 = b;
        let _ = &mut b2;
        // A learns of it at its next sync, which says so; from then on it only reads.
        assert_eq!(
            a.sync_with(&mut sa, false).await.unwrap_err(),
            VelvetError::UpdateRequired
        );
        assert!(a.needs_update());
        assert_eq!(
            a.create_list("More").await.unwrap_err(),
            VelvetError::UpdateRequired
        );
        assert_eq!(
            crate::views::lists(
                a.index(),
                crate::test_support::today(),
                crate::test_support::now()
            )
            .len(),
            2,
            "reads keep working"
        );
    }
}
