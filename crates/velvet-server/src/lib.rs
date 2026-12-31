//! velvet-server: the TaskChampion sync protocol, run in-process on its own
//! SQLite storage, plus a content-free "sync now" push to an account's other
//! devices after each successful upload.
//!
//! Routes, under the configured prefix (`PREFIX`, default empty):
//! - `GET <prefix>/`: `Velvet server v<version>`;
//! - `<prefix>/s/{token}/v1/client/*`: the sync protocol (`sync::api`) for a
//!   session, behind the `gate`; `<prefix>/s/v1/client/*` and 0.4's plain
//!   route, `<prefix>/v1/client/*`, answer `401 sign_in_required`;
//! - `<prefix>/account/api/*`: the account API (`accounts::api`);
//! - `POST`/`DELETE <prefix>/push/register`: add or remove the calling
//!   session's push registration;
//! - `GET <prefix>/push/events`: a server-sent events stream that says
//!   `sync` when another session uploads (`events`);
//! - `POST <prefix>/billing/webhook`, with billing on (`billing`).
//!
//! `/healthz` is served at the root, outside the prefix.
//!
//! The operator CLI (`velvet-server admin <command>`) is [`admin`].

pub mod accounts;
pub mod admin;
mod billing;
pub mod mail;
pub mod sync;

mod config;
mod events;
mod gate;
mod locks;
mod push;
mod push_store;
mod ratelimit;
mod register;
mod signout;
mod webpush;

use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::Router;
use axum::http::header;
use axum::middleware;
use axum::response::{IntoResponse, Response};
use axum::routing::{any, get, post};
use taskchampion_sync_server_core::{Server, ServerConfig};
use tracing::{info, warn};
use uuid::Uuid;

use sync::storage::SyncStorage;

/// After how many versions a device is asked for a snapshot (a phone waits for
/// half as many again). A new device fetches every version since the last one,
/// one request each.
const SNAPSHOT_VERSIONS: u32 = 25;

pub use config::{Config, DEFAULT_DATA_DIR, DEFAULT_LISTEN, Limits, SignupMode, StripeConfig};
pub use push::PUSH_BODY;
pub use push_store::Registration;

/// For the integration tests only: a push receiver that decrypts what the
/// server sends.
#[doc(hidden)]
pub mod testing {
    use ring::{agreement, rand::SystemRandom};

    use crate::accounts::secret::base64url;
    use crate::webpush::PushKeys;

    /// A subscription's receiving side. One message can be decrypted with
    /// it (ring's ECDH keys are single-use).
    pub struct Receiver {
        private: agreement::EphemeralPrivateKey,
        keys: PushKeys,
    }

    impl Default for Receiver {
        fn default() -> Receiver {
            Receiver::new()
        }
    }

    impl Receiver {
        pub fn new() -> Receiver {
            let private = agreement::EphemeralPrivateKey::generate(
                &agreement::ECDH_P256,
                &SystemRandom::new(),
            )
            .expect("the system's random number generator failed");
            let p256dh: [u8; 65] = private
                .compute_public_key()
                .expect("a public key")
                .as_ref()
                .try_into()
                .expect("65 bytes");
            Receiver {
                private,
                keys: PushKeys {
                    p256dh,
                    auth: [0x5a; 16],
                },
            }
        }

        /// The subscription's `p256dh`, base64url.
        pub fn p256dh(&self) -> String {
            base64url(&self.keys.p256dh)
        }

        /// The subscription's `auth`, base64url.
        pub fn auth(&self) -> String {
            base64url(&self.keys.auth)
        }

        /// The plaintext of a push body, or `None` if it isn't one for these
        /// keys.
        pub fn decrypt(self, body: &[u8]) -> Option<Vec<u8>> {
            crate::webpush::decrypt(self.private, &self.keys, body)
        }
    }
}

/// File name of the database inside `DATA_DIR`.
pub const DB_FILE: &str = "velvet-server.sqlite3";

/// The accounts database's name in Prio, before 0.8.0.
const OLD_DB_FILE: &str = "prio-server.sqlite3";

/// A configured velvet-server: its databases, the sync core and its pusher.
#[derive(Clone)]
pub struct VelvetServer {
    state: Arc<AppState>,
}

/// The time, in unix milliseconds, for every expiry decision of the
/// accounts (links, sessions, unconfirmed accounts). Push timing uses the
/// system clock.
pub trait Clock: Send + Sync {
    fn now_ms(&self) -> i64;
}

/// The system clock (production).
pub struct SystemClock;

impl Clock for SystemClock {
    fn now_ms(&self) -> i64 {
        now_ms()
    }
}

/// The system clock moved forward by hand (tests).
#[derive(Default)]
pub struct ManualClock {
    offset_ms: AtomicI64,
}

impl ManualClock {
    pub fn advance(&self, by: Duration) {
        self.offset_ms.fetch_add(ms(by), Ordering::SeqCst);
    }
}

impl Clock for ManualClock {
    fn now_ms(&self) -> i64 {
        now_ms() + self.offset_ms.load(Ordering::SeqCst)
    }
}

pub(crate) struct AppState {
    pub(crate) cfg: Config,
    pub(crate) clock: Arc<dyn Clock>,
    /// Sends email; `None` without SMTP settings.
    pub(crate) mailer: Option<Arc<dyn mail::Mailer>>,
    /// Billing; `None` without its settings.
    pub(crate) billing: Option<billing::Service>,
    /// Accounts, sessions and the rest of `velvet-server.sqlite3`.
    pub(crate) db: accounts::db::Db,
    pub(crate) store: push_store::Store,
    pub(crate) pusher: push::Pusher,
    /// The open live event streams.
    pub(crate) events: events::Hub,
    /// Signs the pushes (VAPID); its public half is in `info`.
    pub(crate) vapid: Arc<webpush::VapidKey>,
    /// The sync protocol, on `sync_storage`.
    pub(crate) sync: Server,
    /// The sync core's storage (the same one; it is shared via an `Arc`).
    pub(crate) sync_storage: SyncStorage,
    /// Orders sync writes against key rotation, purges and deletion, per
    /// client id. An add-version or add-snapshot holds its id shared while it
    /// re-checks that the id still takes writes and writes; `rotate/*`,
    /// delete and the sweeper hold the account's ids (its client id and any
    /// pending rotation id) exclusively while they change the rotation and
    /// purge, so no write that passed the gate earlier lands on an id after
    /// it was blocked or purged. Taken after the write budget, never before.
    pub(crate) sync_writes: locks::ClientLocks,
    /// The account API's rate limits.
    pub(crate) limiter: ratelimit::RateLimiter,
    /// The passkey challenges that wait for an answer.
    pub(crate) passkey_challenges: accounts::passkeys::Challenges,
    /// Verified against when signing in to an unknown address
    /// (`accounts::secret::dummy_hash`).
    pub(crate) dummy_hash: String,
    /// One permit per concurrent password hash (`HASH_CONCURRENCY`).
    pub(crate) hash_permits: Arc<tokio::sync::Semaphore>,
    /// One permit per MiB of sync write bodies in memory
    /// (`SYNC_WRITE_BUDGET_MIB`).
    pub(crate) write_budget: Arc<tokio::sync::Semaphore>,
}

impl AppState {
    pub(crate) fn now_ms(&self) -> i64 {
        self.clock.now_ms()
    }

    /// Whether accounts must confirm their address before they sync: SMTP is
    /// set and `REQUIRE_EMAIL_CONFIRMATION` is on.
    pub(crate) fn confirmation_on(&self) -> bool {
        self.mailer.is_some() && self.cfg.limits.require_email_confirmation
    }

    /// Whether `account` is held back until it confirms its address.
    pub(crate) fn unconfirmed(&self, account: &accounts::db::Account) -> bool {
        self.confirmation_on() && !account.email_verified
    }

    /// Sends a mail in the background, so answers take as long whether or
    /// not one is sent. Does nothing without SMTP.
    pub(crate) fn send_mail(&self, to: String, subject: &'static str, body: String) {
        let Some(mailer) = self.mailer.clone() else {
            return;
        };
        tokio::spawn(async move {
            if let Err(e) = mailer.send(&to, subject, &body).await {
                // Transport errors can echo the address; keep it out of logs.
                let redacted = redact_recipient(&format!("{e:#}"), &to);
                warn!(error = %redacted, subject, "sending email failed");
            }
        });
    }
}

/// How long the sweeper keeps used invites, email tokens and pairing grants.
const DEAD_ROW_KEEP_USED: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// `text` with every occurrence of the address `to` (ASCII case-insensitive)
/// replaced by `<recipient>`.
fn redact_recipient(text: &str, to: &str) -> String {
    if to.is_empty() {
        return text.to_string();
    }
    // ASCII lowercasing keeps byte offsets, so matches map back onto `text`.
    let (hay, needle) = (text.to_ascii_lowercase(), to.to_ascii_lowercase());
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while let Some(i) = hay[at..].find(&needle) {
        out.push_str(&text[at..at + i]);
        out.push_str("<recipient>");
        at += i + needle.len();
    }
    out.push_str(&text[at..]);
    out
}

impl VelvetServer {
    /// Opens (or creates) the databases in `cfg.data_dir`. Mail goes out
    /// through `SMTP_URL` when it is set.
    pub fn new(cfg: Config) -> Result<VelvetServer, String> {
        let mailer: Option<Arc<dyn mail::Mailer>> = match (&cfg.smtp_url, &cfg.smtp_from) {
            (Some(url), Some(from)) => {
                let reply_to = cfg.stripe.as_ref().map(|s| s.support_email.as_str());
                Some(Arc::new(mail::SmtpMailer::new(url, from, reply_to)?))
            }
            _ => None,
        };
        VelvetServer::build(cfg, mailer, Arc::new(SystemClock))
    }

    /// To call before serving: says why if billing is being switched on while
    /// accounts have no running subscription, since those would stop syncing.
    /// The server must then run without billing.
    pub fn check_billing_start(&self) -> Result<Option<String>, String> {
        let stripe = self.state.cfg.stripe.as_ref();
        let anyway = stripe.is_some_and(|s| s.start_anyway);
        let now = self.state.now_ms();
        let grace = stripe.map_or(0, |s| i64::from(s.grace_hours) * 60 * 60 * 1000);
        let without = self
            .state
            .db
            .note_billing(stripe.is_some(), anyway, now - grace, now)
            .map_err(|e| format!("reading the database failed: {e}"))?;
        if without == 0 || anyway {
            return Ok(None);
        }
        Ok(Some(format!(
            "billing stays off: accounts without a running subscription would stop syncing: \
             {without}. Run `velvet-server admin billing-refresh` in case they renewed, give them \
             free ones with `velvet-server admin comp <email>`, or set BILLING_START_ANYWAY=true. \
             Then restart the server"
        )))
    }

    /// Like [`VelvetServer::new`], with `mailer` sending the mail in place of
    /// SMTP, and the time from `clock` (tests). Mail is still only sent when
    /// the SMTP settings are present.
    pub fn with_mailer(
        cfg: Config,
        mailer: Arc<dyn mail::Mailer>,
        clock: Arc<dyn Clock>,
    ) -> Result<VelvetServer, String> {
        let smtp = cfg.smtp_url.is_some() && cfg.smtp_from.is_some();
        VelvetServer::build(cfg, smtp.then_some(mailer), clock)
    }

    fn build(
        mut cfg: Config,
        mailer: Option<Arc<dyn mail::Mailer>>,
        clock: Arc<dyn Clock>,
    ) -> Result<VelvetServer, String> {
        cfg.check()?;
        std::fs::create_dir_all(&cfg.data_dir)
            .map_err(|e| format!("creating DATA_DIR failed: {e}"))?;
        let db_path = cfg.data_dir.join(DB_FILE);
        // Going on would make an empty database beside the old one.
        if !db_path.exists() && cfg.data_dir.join(OLD_DB_FILE).exists() {
            return Err(format!(
                "DATA_DIR has only {OLD_DB_FILE}, a database from before 0.8.0; \
                 start 0.14.0 once, then this version"
            ));
        }
        let db = accounts::db::Db::open(&db_path)
            .map_err(|e| format!("opening the database failed: {e}"))?;
        let store = push_store::Store::new(&db);
        let sync_storage = SyncStorage::open(&cfg.data_dir)
            .map_err(|e| format!("opening the sync database failed: {e:#}"))?;
        let vapid = db
            .vapid_key()
            .map_err(|e| format!("reading the push key failed: {e}"))?;
        let vapid = webpush::VapidKey::from_pkcs8(&vapid)
            .map_err(|_| "the stored push key is unusable".to_string())?;
        let vapid = Arc::new(vapid);
        let pusher = push::Pusher::new(store.clone(), &cfg, vapid.clone())
            .map_err(|e| format!("building the HTTP client failed: {e}"))?;
        let events = events::Hub::new(&cfg.limits);
        let billing = cfg.stripe.as_ref().map(billing::Service::new).transpose()?;
        let dummy_hash = accounts::secret::dummy_hash(&cfg.limits);
        let hash_permits = Arc::new(tokio::sync::Semaphore::new(
            cfg.limits.hash_concurrency as usize,
        ));
        let write_budget = Arc::new(tokio::sync::Semaphore::new(
            cfg.limits.sync_write_budget_mib as usize,
        ));
        Ok(VelvetServer {
            state: Arc::new(AppState {
                hash_permits,
                write_budget,
                cfg,
                clock,
                mailer,
                billing,
                dummy_hash,
                limiter: ratelimit::RateLimiter::new(),
                passkey_challenges: Default::default(),
                sync_writes: locks::ClientLocks::default(),
                db,
                store,
                pusher,
                events,
                vapid,
                sync: Server::new(
                    ServerConfig {
                        snapshot_versions: SNAPSHOT_VERSIONS,
                        ..ServerConfig::default()
                    },
                    sync_storage.clone(),
                ),
                sync_storage,
            }),
        })
    }

    /// Test hook: the next `n` sync purges fail.
    #[doc(hidden)]
    pub fn fail_next_purges(&self, n: usize) {
        self.state.sync_storage.fail_purges(n);
    }

    /// Test hook: `admin tell-waiting` with this server's mailer.
    #[doc(hidden)]
    pub async fn tell_waiting(&self, country: &str, postal: &str) -> Result<(u64, u64), String> {
        billing::tell_waiting(&self.state, country, postal).await
    }

    /// Closes every open event stream and refuses new ones. The binary calls
    /// it when the shutdown signal fires, since graceful shutdown waits for
    /// open connections.
    #[doc(hidden)]
    pub fn close_streams(&self) {
        self.state.events.close_all();
    }

    /// Test hook: takes every hashing permit, holds them for `hold`, and
    /// returns once they are taken.
    #[doc(hidden)]
    pub async fn hold_hash_permit(&self, hold: Duration) {
        let state = self.state.clone();
        let (taken, ready) = tokio::sync::oneshot::channel();
        tokio::spawn(async move {
            let n = state.cfg.limits.hash_concurrency;
            let _permits = state.hash_permits.acquire_many(n).await.unwrap();
            let _ = taken.send(());
            tokio::time::sleep(hold).await;
        });
        let _ = ready.await;
    }

    /// The HTTP app.
    pub fn router(&self) -> Router {
        let prefix = self.state.cfg.prefix.as_str();
        let by_session = sync::api::router().route_layer(middleware::from_fn_with_state(
            self.state.clone(),
            gate::session,
        ));
        let sync = Router::new()
            .nest("/s/{token}", by_session)
            .route("/s/v1/client/{*rest}", any(gate::token_missing))
            .route("/v1/client/{*rest}", any(gate::token_missing))
            .layer(middleware::map_response(sync::api::no_store));
        let under_prefix = Router::new()
            .route(
                "/push/register",
                post(register::register).delete(register::unregister),
            )
            .route("/push/events", get(events::events))
            .nest(
                "/account/api",
                accounts::api::router(self.state.billing.is_some()),
            )
            .merge(sync);
        let under_prefix = match self.state.billing {
            Some(_) => under_prefix.route("/billing/webhook", post(billing::webhook)),
            None => under_prefix,
        };
        let index = get(index).layer(middleware::map_response(sync::api::no_store));
        let app = if prefix.is_empty() {
            Router::new().route("/", index).merge(under_prefix)
        } else {
            Router::new()
                .route(prefix, index.clone())
                .route(&format!("{prefix}/"), index)
                .nest(prefix, under_prefix)
        };
        app.route("/healthz", get(healthz))
            .layer(middleware::from_fn(gate::log_request))
            .with_state(self.state.clone())
    }

    /// Runs [`VelvetServer::sweep`] now and then every hour, in the background.
    pub fn spawn_sweeper(&self) {
        let this = self.clone();
        tokio::spawn(async move {
            let mut every = tokio::time::interval(Duration::from_secs(60 * 60));
            loop {
                every.tick().await;
                this.sweep().await;
            }
        });
    }

    /// Deletes expired registrations, expired sessions, invites, email tokens
    /// and pairing grants that expired or were used over 7 days ago, decoys and unconfirmed waiting list
    /// entries older than `UNCONFIRMED_DAYS`,
    /// and, while confirmation is on, accounts whose address is still
    /// unconfirmed that long (freeing the address), with the data of a
    /// rotation it left pending. An unconfirmed account that has sync data
    /// (it synced before confirmation was turned on) is kept: the sweeper
    /// never deletes tasks. With billing on, asks Stripe about each account
    /// once a day, and sends the emails and deletes the synced copies that are due
    /// after a subscription ended.
    pub async fn sweep(&self) {
        let state = &self.state;
        let before = now_ms() - push::ttl_ms(state.cfg.registration_ttl);
        match state.store.expire(before).await {
            Ok(0) => {}
            Ok(n) => info!(removed = n, "expired registrations removed"),
            Err(e) => warn!(error = %e, "expiring registrations failed"),
        }
        let before = state.now_ms() - ms(state.cfg.limits.unconfirmed);
        match state.db.delete_decoys(before).await {
            Ok(0) => {}
            Ok(n) => info!(removed = n, "expired decoy sessions removed"),
            Err(e) => warn!(error = %e, "removing decoy sessions failed"),
        }
        // The streams of the sessions about to expire are closed (their
        // reconnect is answered 401), as a revoke does. One reading of the
        // clock for both, so they name the same sessions.
        let now = state.now_ms();
        match state.db.expired_session_ids(now).await {
            Ok(ids) if !ids.is_empty() => state.events.kick(&ids),
            Ok(_) => {}
            Err(e) => warn!(error = %e, "reading expired sessions failed"),
        }
        match state.db.delete_dead_rows(now, ms(DEAD_ROW_KEEP_USED)).await {
            Ok(d) => {
                if d.sessions + d.invites + d.email_tokens + d.pairings > 0 {
                    info!(
                        sessions = d.sessions,
                        invites = d.invites,
                        email_tokens = d.email_tokens,
                        pairings = d.pairings,
                        "expired sessions and used or expired links removed"
                    );
                }
            }
            Err(e) => warn!(error = %e, "removing expired sessions and links failed"),
        }
        match state.db.delete_unconfirmed_waiting(before).await {
            Ok(0) => {}
            Ok(n) => info!(removed = n, "unconfirmed waiting list entries removed"),
            Err(e) => warn!(error = %e, "removing unconfirmed waiting list entries failed"),
        }
        self.retry_purges().await;
        billing::sweep(state).await;
        if !state.confirmation_on() {
            return;
        }
        let accounts = match state.db.unverified_before(before).await {
            Ok(a) => a,
            Err(e) => return warn!(error = %e, "listing unconfirmed accounts failed"),
        };
        for account in accounts {
            if let Err(e) = self.sweep_unconfirmed(&account).await {
                warn!(account = account.id, error = %e, "removing an unconfirmed account failed");
            }
        }
    }

    /// Purges every client id in `pending_purges` (a purge that failed, or
    /// that a stop cut off, when an account was deleted or a rotation ended),
    /// each under its own exclusive lock, and forgets the ones that worked.
    /// A commit in progress holds the old id's lock until its own purge is
    /// done, so this waits for it; purging an id again does nothing.
    async fn retry_purges(&self) {
        let state = &self.state;
        let pending = match state.db.pending_purges().await {
            Ok(p) => p,
            Err(e) => return warn!(error = %e, "listing pending purges failed"),
        };
        for client in pending {
            let _guard = state.sync_writes.exclusive(&[client]).await;
            let storage = state.sync_storage.clone();
            let purged = match tokio::task::spawn_blocking(move || storage.purge(client)).await {
                Ok(r) => r,
                Err(e) => Err(e.into()),
            };
            match purged {
                Ok(()) => match state.db.remove_pending_purge(client).await {
                    Ok(()) => info!(client = %short(&client), "pending purge done"),
                    Err(e) => warn!(error = %e, "forgetting a pending purge failed"),
                },
                Err(e) => warn!(
                    client = %short(&client),
                    error = %format!("{e:#}"),
                    "pending purge failed again"
                ),
            }
        }
    }

    /// Like the account API's `delete`: under the account's locks, with the
    /// account read again under them, its client id and pending rotation id
    /// are purged (both attempted; a failure is noted in `pending_purges` and
    /// retried by every sweep), and then the account is deleted.
    async fn sweep_unconfirmed(&self, account: &accounts::db::Account) -> anyhow::Result<()> {
        let state = &self.state;
        // Accounts with data are kept, so look before pausing every write.
        let storage = state.sync_storage.clone();
        let client = account.client_id;
        if tokio::task::spawn_blocking(move || storage.has_versions(client)).await?? {
            return Ok(());
        }
        let _writes = accounts::rotation::lock_account(state, account.id)
            .await
            .map_err(|_| anyhow::anyhow!("reading the account failed"))?;
        let Some(account) = state
            .db
            .account_by_id(account.id)
            .await?
            .filter(|a| !a.email_verified)
        else {
            return Ok(());
        };
        let storage = state.sync_storage.clone();
        let client = account.client_id;
        let has_data = tokio::task::spawn_blocking(move || storage.has_versions(client)).await??;
        if has_data {
            return Ok(());
        }
        if accounts::rotation::purge_account_data(state, &account, "unconfirmed")
            .await
            .is_err()
        {
            anyhow::bail!("noting its sync data for purging failed");
        }
        if state.db.delete_unverified_account(account.id).await? {
            info!(account = account.id, "unconfirmed account removed");
        }
        Ok(())
    }

    /// The account's live registrations, oldest first (for tests and tooling).
    pub async fn registrations(&self, account_id: i64) -> Result<Vec<Registration>, String> {
        let since = now_ms() - push::ttl_ms(self.state.cfg.registration_ttl);
        self.state
            .store
            .list(account_id, since)
            .await
            .map_err(|e| e.to_string())
    }
}

async fn healthz() -> Response {
    ([(header::CONTENT_TYPE, "text/plain")], "ok").into_response()
}

async fn index() -> String {
    format!("Velvet server v{}", env!("CARGO_PKG_VERSION"))
}

/// `d` in milliseconds.
pub(crate) fn ms(d: Duration) -> i64 {
    i64::try_from(d.as_millis()).unwrap_or(i64::MAX / 2)
}

pub(crate) fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

/// The log filter: velvet-server's own events at `level`; other crates' (hyper,
/// reqwest) at warn and above only, since their debug output names the hosts
/// and ports they connect to, push endpoints included.
pub fn log_filter(level: tracing::Level) -> tracing_subscriber::filter::Targets {
    use tracing_subscriber::filter::LevelFilter;
    let ours = LevelFilter::from_level(level);
    tracing_subscriber::filter::Targets::new()
        .with_default(ours.min(LevelFilter::WARN))
        .with_target("velvet_server", ours)
}

/// A short, stable tag for an id in logs, so the id itself is never logged.
pub fn short(id: &Uuid) -> String {
    let mut h = DefaultHasher::new();
    id.hash(&mut h);
    format!("{:08x}", h.finish() as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEV: &str = "6f1c3c1e-4b7a-4b8e-9d0a-1c2b3d4e5f60";

    #[test]
    fn redact_recipient_replaces_every_occurrence_ignoring_case() {
        assert_eq!(
            redact_recipient(
                "bad rcpt Ana@Example.com; ana@example.COM gone",
                "ana@example.com"
            ),
            "bad rcpt <recipient>; <recipient> gone"
        );
        assert_eq!(
            redact_recipient("no address", "ana@example.com"),
            "no address"
        );
        assert_eq!(redact_recipient("x", ""), "x");
    }

    #[test]
    fn a_database_under_the_old_name_is_refused_and_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let old = dir.path().join(OLD_DB_FILE);
        std::fs::write(&old, "old").unwrap();
        let mut cfg = Config::new(dir.path().to_path_buf());
        cfg.web_url = "http://web.test".to_string();
        let err = VelvetServer::new(cfg.clone()).err().expect("refused");
        assert!(err.contains("start 0.14.0 once"), "{err}");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);

        // Beside a current database it is ignored.
        accounts::db::Db::open(&dir.path().join(DB_FILE)).unwrap();
        VelvetServer::new(cfg).unwrap();
        assert_eq!(std::fs::read_to_string(&old).unwrap(), "old");
    }

    #[test]
    fn short_hides_the_id() {
        let id = Uuid::parse_str(DEV).unwrap();
        let s = short(&id);
        assert_eq!(s.len(), 8);
        assert_eq!(s, short(&id));
        assert!(!DEV.contains(&s));
    }
}
