//! velvet-server's own database, `velvet-server.sqlite3`: accounts, sessions,
//! invites, email tokens, pairings, pending rotations and push
//! registrations (`push_store`, on the same connection).
//!
//! Tokens are stored only as [`hash_token`] hashes. Revoking a session deletes
//! its row. Every row that belongs to an account goes with it
//! (`ON DELETE CASCADE`). The database has no clock: methods that depend on
//! the time take `now_ms` (unix milliseconds), and records that expire take
//! an absolute `expires_ms`.
//!
//! Like the push store, every call runs on a blocking thread
//! (`spawn_blocking`) and holds the one connection for its duration.

use std::path::Path;
use std::sync::{Arc, Mutex};

use rusqlite::types::Type;
use rusqlite::{Connection, ErrorCode, OptionalExtension, Row, TransactionBehavior, params};
use uuid::Uuid;

use super::scopes::Scopes;
use super::secret::{hash_token, new_token, normalize_email, normalize_new_email};

/// The schema this build creates and understands.
pub const SCHEMA_VERSION: i64 = 11;

/// The oldest schema this build can bring up to date.
const OLDEST_VERSION: i64 = 5;

/// Schema version 5; [`BILLING_SCHEMA`] makes it 6, [`SECOND_STEP_SCHEMA`] 7, [`PASSKEY_SCHEMA`] 8, [`PAIRING_SCHEMA`] 9. `accounts.uid` is a random UUID that stays the same across
/// key rotations (unlike `client_id`). A registration belongs to a session and
/// goes with it. `pending_purges` lists client ids whose rows still have to be
/// deleted. `server_keys` holds the server's VAPID signing key.
const SCHEMA: &str = "
    CREATE TABLE accounts (
        id             INTEGER PRIMARY KEY AUTOINCREMENT,
        email          TEXT NOT NULL UNIQUE,
        email_verified INTEGER NOT NULL DEFAULT 0,
        password_hash  TEXT NOT NULL,
        client_id      TEXT NOT NULL UNIQUE,
        key_format     INTEGER NOT NULL CHECK (key_format IN (1, 2)),
        disabled       INTEGER NOT NULL DEFAULT 0,
        created_ms     INTEGER NOT NULL,
        uid            TEXT
    );
    CREATE UNIQUE INDEX accounts_uid ON accounts (uid);
    -- A session is either an account's (`account_id`, kind `device` or
    -- `token`) or a decoy (no account, `decoy_client_id`, kind `decoy`).
    -- AUTOINCREMENT: ids of deleted accounts and sessions are never reused,
    -- since some references to them (rotations, push senders) have no FK.
    CREATE TABLE sessions (
        id              INTEGER PRIMARY KEY AUTOINCREMENT,
        account_id      INTEGER REFERENCES accounts (id) ON DELETE CASCADE,
        decoy_client_id TEXT,
        token_hash      TEXT NOT NULL UNIQUE,
        kind            TEXT NOT NULL CHECK (kind IN ('device', 'token', 'decoy')),
        name            TEXT NOT NULL,
        scopes          TEXT NOT NULL,
        expires_ms      INTEGER,
        created_ms      INTEGER NOT NULL,
        last_used_ms    INTEGER NOT NULL,
        CHECK ((account_id IS NULL) = (decoy_client_id IS NOT NULL)),
        CHECK ((kind = 'decoy') = (account_id IS NULL))
    );
    CREATE INDEX sessions_account ON sessions (account_id);
    -- `created_by` is NULL for an operator's invite.
    CREATE TABLE invites (
        id         INTEGER PRIMARY KEY,
        code_hash  TEXT NOT NULL UNIQUE,
        created_by INTEGER REFERENCES accounts (id) ON DELETE CASCADE,
        expires_ms INTEGER NOT NULL,
        used_ms    INTEGER,
        created_ms INTEGER NOT NULL
    );
    CREATE TABLE email_tokens (
        id         INTEGER PRIMARY KEY,
        token_hash TEXT NOT NULL UNIQUE,
        account_id INTEGER NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
        purpose    TEXT NOT NULL CHECK (purpose IN ('verify', 'reset')),
        expires_ms INTEGER NOT NULL,
        used_ms    INTEGER,
        created_ms INTEGER NOT NULL
    );
    CREATE TABLE pairing_grants (
        id         INTEGER PRIMARY KEY,
        grant_hash TEXT NOT NULL UNIQUE,
        account_id INTEGER NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
        session_id INTEGER NOT NULL REFERENCES sessions (id) ON DELETE CASCADE,
        expires_ms INTEGER NOT NULL,
        used_ms    INTEGER,
        created_ms INTEGER NOT NULL
    );
    -- `session_id` has no foreign key: revoking the rotating session must not
    -- silently drop the pending client id, whose rows still need purging.
    CREATE TABLE rotations (
        account_id        INTEGER PRIMARY KEY REFERENCES accounts (id) ON DELETE CASCADE,
        pending_client_id TEXT NOT NULL UNIQUE,
        session_id        INTEGER NOT NULL,
        started_ms        INTEGER NOT NULL
    );
    CREATE TABLE registrations (
        account_id INTEGER NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
        session_id INTEGER NOT NULL REFERENCES sessions (id) ON DELETE CASCADE,
        transport  TEXT NOT NULL,
        endpoint   TEXT NOT NULL,
        updated_at INTEGER NOT NULL,
        seq        INTEGER NOT NULL,
        p256dh     BLOB NOT NULL DEFAULT x'',
        auth       BLOB NOT NULL DEFAULT x'',
        PRIMARY KEY (account_id, session_id)
    );
    CREATE INDEX registrations_session ON registrations (session_id);
    CREATE TABLE pending_purges (
        client_id TEXT PRIMARY KEY,
        reason TEXT NOT NULL,
        created_ms INTEGER NOT NULL
    );
    CREATE TABLE server_keys (name TEXT PRIMARY KEY, value BLOB NOT NULL);
";

/// Version 6: what an account has paid for, as Stripe last said ([`Billing`]),
/// and links to cancel.
const BILLING_SCHEMA: &str = "
    ALTER TABLE accounts ADD COLUMN stripe_customer TEXT;
    ALTER TABLE accounts ADD COLUMN stripe_subscription TEXT;
    ALTER TABLE accounts ADD COLUMN stripe_status TEXT;
    ALTER TABLE accounts ADD COLUMN billing_interval TEXT;
    ALTER TABLE accounts ADD COLUMN billing_free INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE accounts ADD COLUMN billing_ends INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE accounts ADD COLUMN paid_until_ms INTEGER;
    ALTER TABLE accounts ADD COLUMN first_paid_ms INTEGER;
    ALTER TABLE accounts ADD COLUMN trial_used INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE accounts ADD COLUMN billing_checked_ms INTEGER;
    ALTER TABLE accounts ADD COLUMN data_deleted_ms INTEGER;
    -- What people were told, word for word. `for_ms` is the paid date a notice
    -- is about.
    CREATE TABLE billing_notices (
        id         INTEGER PRIMARY KEY,
        account_id INTEGER NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
        kind       TEXT NOT NULL,
        for_ms     INTEGER NOT NULL,
        -- The day the text names, if it names one.
        named_ms   INTEGER,
        text       TEXT NOT NULL,
        created_ms INTEGER NOT NULL,
        UNIQUE (account_id, kind, for_ms)
    );
    CREATE UNIQUE INDEX accounts_stripe_customer ON accounts (stripe_customer);
    -- The same table, also for links to cancel a subscription.
    CREATE TABLE new_email_tokens (
        id         INTEGER PRIMARY KEY,
        token_hash TEXT NOT NULL UNIQUE,
        account_id INTEGER NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
        purpose    TEXT NOT NULL CHECK (purpose IN ('verify', 'reset', 'cancel')),
        expires_ms INTEGER NOT NULL,
        used_ms    INTEGER,
        created_ms INTEGER NOT NULL
    );
    INSERT INTO new_email_tokens SELECT * FROM email_tokens;
    DROP TABLE email_tokens;
    ALTER TABLE new_email_tokens RENAME TO email_tokens;
";

/// Version 7: two-step sign-in (`second_step`). It is on while `secret` is
/// set; `pending_secret` waits for its first code. A used recovery code is
/// deleted.
const SECOND_STEP_SCHEMA: &str = "
    CREATE TABLE second_step (
        account_id       INTEGER PRIMARY KEY REFERENCES accounts (id) ON DELETE CASCADE,
        secret           BLOB,
        -- The last 30-second step a code was used for: each works once.
        last_step        INTEGER NOT NULL DEFAULT 0,
        pending_secret   BLOB,
        pending_until_ms INTEGER
    );
    CREATE TABLE recovery_codes (
        account_id INTEGER NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
        code_hash  TEXT NOT NULL,
        PRIMARY KEY (account_id, code_hash)
    );
";

/// Schema version 8.
const PASSKEY_SCHEMA: &str = "
    CREATE TABLE passkeys (
        account_id    INTEGER NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
        credential_id BLOB NOT NULL,
        name          TEXT NOT NULL,
        public_key    BLOB NOT NULL,
        created_ms    INTEGER NOT NULL,
        PRIMARY KEY (account_id, credential_id)
    );
";

/// Schema version 9. `state` is `open`, `joined`, `approved`, `linked`,
/// `denied` or `key_changed`. The scope `pair` is gone: a token can't link
/// devices any more.
const PAIRING_SCHEMA: &str = "
    DROP TABLE pairing_grants;
    CREATE TABLE pairings (
        id_hash     TEXT PRIMARY KEY,
        account_id  INTEGER NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
        session_id  INTEGER NOT NULL REFERENCES sessions (id) ON DELETE CASCADE,
        expires_ms  INTEGER NOT NULL,
        state       TEXT NOT NULL,
        hello       TEXT,
        wait_hash   TEXT UNIQUE,
        answer      TEXT,
        device_name TEXT,
        client_id   TEXT
    );
    UPDATE sessions SET scopes = TRIM(REPLACE(' ' || scopes || ' ', ' pair ', ' '));
";

/// Schema version 10. A sign-up through a free link, until its subscription is
/// made: once the address is confirmed (`billing::start_free`).
const FREE_SIGNUP_SCHEMA: &str = "
    CREATE TABLE free_signups (
        account_id INTEGER PRIMARY KEY REFERENCES accounts (id) ON DELETE CASCADE,
        promotion  TEXT NOT NULL,
        consent    TEXT NOT NULL,
        agreed_ms  INTEGER NOT NULL
    );
";

/// Schema version 11. People who asked to hear when sync opens in their
/// country. No account is involved. A row counts once its emailed link was
/// opened (`confirmed_ms`); the same link takes it off again.
const WAITING_SCHEMA: &str = "
    CREATE TABLE waiting (
        id           INTEGER PRIMARY KEY,
        token_hash   TEXT NOT NULL UNIQUE,
        email        TEXT NOT NULL,
        country      TEXT NOT NULL,
        created_ms   INTEGER NOT NULL,
        confirmed_ms INTEGER
    );
";

/// The key format every account is on (the only one since 0.5).
pub const KEY_FORMAT: u8 = 2;

/// A session's `last_used_ms` is written at most once per this many
/// milliseconds.
const TOUCH_EVERY_MS: i64 = 60_000;

/// An account. Its `Debug` leaves the password hash out.
#[derive(Clone, PartialEq, Eq)]
pub struct Account {
    pub id: i64,
    /// Normalized ([`normalize_email`]).
    pub email: String,
    pub email_verified: bool,
    /// Argon2id PHC string.
    pub password_hash: String,
    /// Stable for the account's life; `client_id` changes on key rotation.
    pub uid: Uuid,
    pub client_id: Uuid,
    /// How TaskChampion gets the key: always [`KEY_FORMAT`].
    pub key_format: u8,
    pub disabled: bool,
    pub created_ms: i64,
    pub billing: Billing,
    /// When the synced copy was last deleted for not paying.
    pub data_deleted_ms: Option<i64>,
}

/// What an account has paid for. Written only from Stripe's answers
/// (`crate::billing`); all empty without billing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Billing {
    /// Stripe's id for the account.
    pub customer: Option<String>,
    /// The subscription the rest is about.
    pub subscription: Option<String>,
    /// Stripe's word for its state, such as `active`.
    pub status: Option<String>,
    /// `month` or `year`.
    pub interval: Option<String>,
    /// It has the free accounts' coupon.
    pub free: bool,
    /// It was cancelled and won't renew.
    pub ends: bool,
    /// The end of the time that is paid for, or of the trial.
    pub paid_until_ms: Option<i64>,
    /// When the first payment was made. Never changes once known.
    pub first_paid_ms: Option<i64>,
    pub trial_used: bool,
    /// When Stripe last answered.
    pub checked_ms: Option<i64>,
}

impl std::fmt::Debug for Account {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Account")
            .field("id", &self.id)
            .field("email", &self.email)
            .field("email_verified", &self.email_verified)
            .field("password_hash", &"<redacted>")
            .field("uid", &self.uid)
            .field("client_id", &self.client_id)
            .field("key_format", &self.key_format)
            .field("disabled", &self.disabled)
            .field("created_ms", &self.created_ms)
            .field("billing", &self.billing)
            .field("data_deleted_ms", &self.data_deleted_ms)
            .finish()
    }
}

/// What someone who signed up through a free link gets once their address is
/// confirmed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FreeSignup {
    /// Stripe's id of the link's promotion code.
    pub promotion: String,
    /// What they agreed to, as they read it.
    pub consent: String,
    pub agreed_ms: i64,
}

/// An account with its sessions' count and latest use (the operator's
/// `list`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountSummary {
    pub account: Account,
    /// Device and token sessions.
    pub sessions: u32,
    /// The latest `last_used_ms` of its sessions; `None` without sessions.
    pub last_used_ms: Option<i64>,
}

/// A signed-in device, or an agent's token.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionKind {
    Device,
    Token,
}

impl SessionKind {
    pub(super) fn as_str(self) -> &'static str {
        match self {
            SessionKind::Device => "device",
            SessionKind::Token => "token",
        }
    }
}

/// A session. Its token is only returned by [`Db::create_session`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Session {
    pub id: i64,
    pub account_id: i64,
    pub kind: SessionKind,
    pub name: String,
    /// [`Scopes::ALL`] for a device.
    pub scopes: Scopes,
    /// `None`: never (always for devices).
    pub expires_ms: Option<i64>,
    pub created_ms: i64,
    pub last_used_ms: i64,
}

/// A decoy session: what signup with a taken address returns while email
/// confirmation is on. It belongs to no account and can do nothing but sign
/// out, ask for a new link (which sends nothing) and expire.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decoy {
    pub id: i64,
    /// The random client id signup answered with.
    pub client_id: Uuid,
    pub created_ms: i64,
}

/// What a session token names.
#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(clippy::large_enum_variant)] // one at a time, never kept
pub enum Lookup {
    /// An account's session.
    Real(Session, Account),
    Decoy(Decoy),
}

/// An unused invite.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Invite {
    pub id: i64,
    /// `None` for an operator's invite.
    pub created_by: Option<i64>,
    pub expires_ms: i64,
    pub created_ms: i64,
}

/// What an email link is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EmailPurpose {
    /// Confirms the address.
    Verify,
    /// Sets a new password (also the operator's set-password link).
    Reset,
    /// Opens Stripe's page to cancel the subscription.
    Cancel,
}

impl EmailPurpose {
    fn as_str(self) -> &'static str {
        match self {
            EmailPurpose::Verify => "verify",
            EmailPurpose::Reset => "reset",
            EmailPurpose::Cancel => "cancel",
        }
    }
}

/// An unused email link.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EmailToken {
    pub id: i64,
    pub account_id: i64,
    pub purpose: EmailPurpose,
    pub expires_ms: i64,
    pub created_ms: i64,
}

/// An account's pending key rotation. Only the session that began it may use
/// the pending client id: match both `account_id` and `session_id`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rotation {
    pub account_id: i64,
    pub pending_client_id: Uuid,
    /// The session that began it.
    pub session_id: i64,
    pub started_ms: i64,
}

#[derive(Debug)]
pub enum DbError {
    /// An account already has this email address.
    EmailTaken,
    /// Not an email address, or too long ([`normalize_new_email`]).
    EmailInvalid,
    /// The invite is missing, used or expired.
    InviteInvalid,
    /// SQLite or the blocking task failed.
    Other(String),
}

impl std::fmt::Display for DbError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DbError::EmailTaken => f.write_str("email address taken"),
            DbError::EmailInvalid => f.write_str("invalid email address"),
            DbError::InviteInvalid => f.write_str("invalid invite"),
            DbError::Other(e) => f.write_str(e),
        }
    }
}

impl std::error::Error for DbError {}

impl From<rusqlite::Error> for DbError {
    fn from(e: rusqlite::Error) -> Self {
        DbError::Other(e.to_string())
    }
}

pub type Result<T> = std::result::Result<T, DbError>;

/// The database. Cheap to clone; clones share one connection.
#[derive(Clone)]
pub struct Db {
    pub(crate) conn: Arc<Mutex<Connection>>,
}

const ACCOUNT: &str = "a.id, a.email, a.email_verified, a.password_hash, a.client_id, \
                       a.key_format, a.disabled, a.created_ms, a.uid, \
                       a.stripe_customer, a.stripe_subscription, a.stripe_status, \
                       a.billing_interval, a.billing_free, a.billing_ends, a.paid_until_ms, \
                       a.trial_used, a.billing_checked_ms, a.first_paid_ms, \
                       a.data_deleted_ms";
/// Columns read by [`account_row`].
const ACCOUNT_COLS: usize = 20;

/// What [`Db::delete_dead_rows`] deleted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeadRows {
    pub sessions: usize,
    pub invites: usize,
    pub email_tokens: usize,
    pub pairings: usize,
}

const SESSION: &str = "s.id, s.account_id, s.kind, s.name, s.scopes, s.expires_ms, \
                       s.created_ms, s.last_used_ms";
/// Columns read by [`session_row`].
const SESSION_COLS: usize = 8;

fn conversion(i: usize, msg: String) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(i, Type::Text, msg.into())
}

fn uuid_at(r: &Row<'_>, i: usize) -> rusqlite::Result<Uuid> {
    let s: String = r.get(i)?;
    Uuid::parse_str(&s).map_err(|e| conversion(i, e.to_string()))
}

/// An account from [`ACCOUNT`]'s columns, starting at column `at`.
fn account_row(r: &Row<'_>, at: usize) -> rusqlite::Result<Account> {
    Ok(Account {
        id: r.get(at)?,
        email: r.get(at + 1)?,
        email_verified: r.get(at + 2)?,
        password_hash: r.get(at + 3)?,
        client_id: uuid_at(r, at + 4)?,
        key_format: r.get(at + 5)?,
        disabled: r.get(at + 6)?,
        created_ms: r.get(at + 7)?,
        uid: uuid_at(r, at + 8)?,
        billing: Billing {
            customer: r.get(at + 9)?,
            subscription: r.get(at + 10)?,
            status: r.get(at + 11)?,
            interval: r.get(at + 12)?,
            free: r.get(at + 13)?,
            ends: r.get(at + 14)?,
            paid_until_ms: r.get(at + 15)?,
            trial_used: r.get(at + 16)?,
            checked_ms: r.get(at + 17)?,
            first_paid_ms: r.get(at + 18)?,
        },
        data_deleted_ms: r.get(at + 19)?,
    })
}

/// A session from [`SESSION`]'s columns.
fn session_row(r: &Row<'_>) -> rusqlite::Result<Session> {
    let kind = match r.get::<_, String>(2)?.as_str() {
        "device" => SessionKind::Device,
        "token" => SessionKind::Token,
        other => return Err(conversion(2, format!("unknown session kind {other}"))),
    };
    let scopes: String = r.get(4)?;
    let names: Vec<String> = scopes.split_whitespace().map(String::from).collect();
    Ok(Session {
        id: r.get(0)?,
        account_id: r.get(1)?,
        kind,
        name: r.get(3)?,
        scopes: Scopes::parse(&names).map_err(|e| conversion(4, e))?,
        expires_ms: r.get(5)?,
        created_ms: r.get(6)?,
        last_used_ms: r.get(7)?,
    })
}

fn is_unique_violation(e: &rusqlite::Error, column: &str) -> bool {
    matches!(e, rusqlite::Error::SqliteFailure(f, Some(msg))
        if f.code == ErrorCode::ConstraintViolation && msg.contains(column))
}

/// The account `id`, inside a transaction.
pub(super) fn account_in(conn: &Connection, id: i64) -> rusqlite::Result<Option<Account>> {
    conn.query_row(
        &format!("SELECT {ACCOUNT} FROM accounts a WHERE a.id = ?1"),
        [id],
        |r| account_row(r, 0),
    )
    .optional()
}

/// Inserts the account row (`email` already normalized).
fn insert_account(
    conn: &Connection,
    email: String,
    password_hash: String,
    client_id: Uuid,
    now_ms: i64,
) -> Result<Account> {
    let uid = super::api::new_client_id();
    let inserted = conn.execute(
        "INSERT INTO accounts (email, password_hash, client_id, key_format, created_ms, uid)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            email,
            password_hash,
            client_id.to_string(),
            KEY_FORMAT,
            now_ms,
            uid.to_string()
        ],
    );
    match inserted {
        Err(e) if is_unique_violation(&e, "accounts.email") => Err(DbError::EmailTaken),
        Err(e) => Err(e.into()),
        Ok(_) => Ok(Account {
            id: conn.last_insert_rowid(),
            email,
            email_verified: false,
            password_hash,
            client_id,
            key_format: KEY_FORMAT,
            disabled: false,
            created_ms: now_ms,
            uid,
            billing: Billing::default(),
            data_deleted_ms: None,
        }),
    }
}

/// Marks the invite with this hash used: `InviteInvalid` if there is none
/// unused and unexpired.
fn use_invite(conn: &Connection, hash: &str, now_ms: i64) -> Result<()> {
    let used = conn.execute(
        "UPDATE invites SET used_ms = ?2
         WHERE code_hash = ?1 AND used_ms IS NULL AND expires_ms > ?2",
        params![hash, now_ms],
    )?;
    if used == 0 {
        return Err(DbError::InviteInvalid);
    }
    Ok(())
}

/// Deletes those of the sessions `ids` that are the account's, never
/// `except`. Returns how many.
fn delete_listed(conn: &Connection, account_id: i64, ids: &[i64], except: i64) -> Result<usize> {
    let mut n = 0;
    for &id in ids.iter().filter(|&&id| id != except) {
        n += conn.execute(
            "DELETE FROM sessions WHERE id = ?1 AND account_id = ?2",
            params![id, account_id],
        )?;
    }
    Ok(n)
}

/// Notes that `client`'s sync rows still have to be deleted
/// ([`Db::add_pending_purge`]).
fn insert_pending_purge(conn: &Connection, client: Uuid, reason: &str, now_ms: i64) -> Result<()> {
    conn.execute(
        "INSERT INTO pending_purges (client_id, reason, created_ms) VALUES (?1, ?2, ?3)
         ON CONFLICT (client_id) DO NOTHING",
        params![client.to_string(), reason, now_ms],
    )?;
    Ok(())
}

/// The schema version of the database: 0 for a new one, else
/// [`OLDEST_VERSION`] to [`SCHEMA_VERSION`]. Any other is refused. Only reads.
fn stored_version(conn: &Connection) -> Result<i64> {
    let (versioned, others): (bool, bool) = conn.query_row(
        "SELECT COUNT(*) FILTER (WHERE name = 'schema_version') > 0,
                COUNT(*) FILTER (WHERE name != 'schema_version') > 0
         FROM sqlite_master WHERE type = 'table'",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let version = if versioned {
        conn.query_row(
            "SELECT COALESCE(MAX(version), 0) FROM schema_version",
            [],
            |r| r.get(0),
        )?
    } else {
        0
    };
    if version > SCHEMA_VERSION {
        return Err(DbError::Other(format!(
            "the database has schema version {version}; this build knows up to \
             {SCHEMA_VERSION}"
        )));
    }
    // Tables without a version are from before there were accounts.
    if version < OLDEST_VERSION && (version != 0 || others) {
        return Err(DbError::Other(
            "this database is from a release before 0.7.0; start 0.14.0 once, then this version"
                .to_string(),
        ));
    }
    Ok(version)
}

impl Db {
    /// Opens (or creates) the database at `path`, bringing one from
    /// [`OLDEST_VERSION`] on up to date. Any other is refused and left as it is.
    pub fn open(path: &Path) -> Result<Db> {
        Db::init(Connection::open(path)?)
    }

    #[cfg(test)]
    pub(crate) fn in_memory() -> Result<Db> {
        Db::init(Connection::open_in_memory()?)
    }

    fn init(mut conn: Connection) -> Result<Db> {
        // Refuses before anything is written.
        let tx = conn.transaction()?;
        stored_version(&tx)?;
        drop(tx);
        conn.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(()))?;
        conn.execute_batch(
            "PRAGMA foreign_keys = ON;
             CREATE TABLE IF NOT EXISTS schema_version (version INTEGER NOT NULL);",
        )?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let version = stored_version(&tx)?;
        if version == 0 {
            tx.execute_batch(SCHEMA)?;
        }
        if version < 6 {
            tx.execute_batch(BILLING_SCHEMA)?;
        }
        if version < 7 {
            tx.execute_batch(SECOND_STEP_SCHEMA)?;
        }
        if version < 8 {
            tx.execute_batch(PASSKEY_SCHEMA)?;
        }
        if version < 9 {
            tx.execute_batch(PAIRING_SCHEMA)?;
        }
        if version < 10 {
            tx.execute_batch(FREE_SIGNUP_SCHEMA)?;
        }
        if version < SCHEMA_VERSION {
            tx.execute_batch(WAITING_SCHEMA)?;
            tx.execute(
                "INSERT INTO schema_version (version) VALUES (?1)",
                [SCHEMA_VERSION],
            )?;
        }
        tx.commit()?;
        Ok(Db {
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    /// Notes whether billing is on. When it is being switched on, returns how
    /// many accounts would stop syncing: those not paid until `paid_ms` or
    /// later. Unless `anyway`, billing then stays noted as off.
    ///
    /// Switching it on sets aside the notices sent before, since people synced
    /// normally in between: a deletion needs a new one.
    pub(crate) fn note_billing(
        &self,
        on: bool,
        anyway: bool,
        paid_ms: i64,
        now_ms: i64,
    ) -> Result<u64> {
        let mut conn = self.conn.lock().unwrap_or_else(|p| p.into_inner());
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if !on {
            tx.execute("DELETE FROM server_keys WHERE name = 'billing'", [])?;
            tx.commit()?;
            return Ok(0);
        }
        let was_on: bool = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM server_keys WHERE name = 'billing')",
            [],
            |r| r.get(0),
        )?;
        if was_on {
            return Ok(0);
        }
        let without: i64 = tx.query_row(
            "SELECT COUNT(*) FROM accounts WHERE disabled = 0 AND COALESCE(paid_until_ms, 0) < ?1",
            [paid_ms],
            |r| r.get(0),
        )?;
        if without == 0 || anyway {
            tx.execute(
                "INSERT INTO server_keys (name, value) VALUES ('billing', x'01')",
                [],
            )?;
            tx.execute(
                "UPDATE billing_notices SET kind = kind || ' before ' || ?1
                 WHERE kind NOT LIKE '% before %'",
                [now_ms],
            )?;
            tx.execute("UPDATE accounts SET data_deleted_ms = NULL", [])?;
        }
        tx.commit()?;
        Ok(without.unsigned_abs())
    }

    /// The server's VAPID signing key (PKCS#8), made and stored on first use.
    /// Blocking: called once while the server is built.
    pub(crate) fn vapid_key(&self) -> Result<Vec<u8>> {
        let mut conn = self.conn.lock().unwrap_or_else(|p| p.into_inner());
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let found: Option<Vec<u8>> = tx
            .query_row(
                "SELECT value FROM server_keys WHERE name = 'vapid'",
                [],
                |r| r.get(0),
            )
            .optional()?;
        let key = match found {
            Some(key) => key,
            None => {
                let key = crate::webpush::VapidKey::generate().pkcs8().to_vec();
                tx.execute(
                    "INSERT INTO server_keys (name, value) VALUES ('vapid', ?1)",
                    [&key],
                )?;
                key
            }
        };
        tx.commit()?;
        Ok(key)
    }

    /// Runs `f` on the connection off the async runtime.
    pub(super) async fn run<T: Send + 'static>(
        &self,
        f: impl FnOnce(&mut Connection) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let conn = self.conn.clone();
        tokio::task::spawn_blocking(move || {
            let mut conn = conn.lock().unwrap_or_else(|p| p.into_inner());
            f(&mut conn)
        })
        .await
        .map_err(|e| DbError::Other(e.to_string()))?
    }

    // Accounts.

    /// Creates an account for `email` (normalized here).
    pub async fn create_account(
        &self,
        email: &str,
        password_hash: &str,
        client_id: Uuid,
        now_ms: i64,
    ) -> Result<Account> {
        let email = normalize_new_email(email).map_err(|_| DbError::EmailInvalid)?;
        let password_hash = password_hash.to_string();
        self.run(move |conn| insert_account(conn, email, password_hash, client_id, now_ms))
            .await
    }

    /// [`Db::create_account`], using up the invite `code` in the same
    /// transaction: `InviteInvalid` if it is missing, used or expired, and
    /// `EmailTaken` leaves it unused.
    pub async fn create_account_with_invite(
        &self,
        code: &str,
        email: &str,
        password_hash: &str,
        client_id: Uuid,
        now_ms: i64,
    ) -> Result<Account> {
        let email = normalize_new_email(email).map_err(|_| DbError::EmailInvalid)?;
        let password_hash = password_hash.to_string();
        let hash = hash_token(code);
        self.run(move |conn| {
            let tx = conn.transaction()?;
            use_invite(&tx, &hash, now_ms)?;
            let account = insert_account(&tx, email, password_hash, client_id, now_ms)?;
            tx.commit()?;
            Ok(account)
        })
        .await
    }

    /// The account with `email` (normalized here); `None` for no account or
    /// an invalid address.
    pub async fn account_by_email(&self, email: &str) -> Result<Option<Account>> {
        let Ok(email) = normalize_email(email) else {
            return Ok(None);
        };
        self.account_where("a.email = ?1", email).await
    }

    pub async fn account_by_id(&self, id: i64) -> Result<Option<Account>> {
        self.account_where("a.id = ?1", id).await
    }

    pub async fn account_by_client_id(&self, client_id: Uuid) -> Result<Option<Account>> {
        self.account_where("a.client_id = ?1", client_id.to_string())
            .await
    }

    async fn account_where(
        &self,
        cond: &'static str,
        arg: impl rusqlite::ToSql + Send + 'static,
    ) -> Result<Option<Account>> {
        self.run(move |conn| {
            Ok(conn
                .query_row(
                    &format!("SELECT {ACCOUNT} FROM accounts a WHERE {cond}"),
                    [arg],
                    |r| account_row(r, 0),
                )
                .optional()?)
        })
        .await
    }

    /// Sets one column of an account. Returns whether the account exists.
    async fn set_account(
        &self,
        id: i64,
        column: &'static str,
        value: impl rusqlite::ToSql + Send + 'static,
    ) -> Result<bool> {
        self.run(move |conn| {
            let n = conn.execute(
                &format!("UPDATE accounts SET {column} = ?2 WHERE id = ?1"),
                params![id, value],
            )?;
            Ok(n > 0)
        })
        .await
    }

    /// A password change, in one transaction: sets the password and revokes
    /// those of `ids` that are the account's, never `except`.
    pub async fn change_password(
        &self,
        id: i64,
        password_hash: &str,
        ids: &[i64],
        except: i64,
    ) -> Result<()> {
        let phc = password_hash.to_string();
        let ids = ids.to_vec();
        self.run(move |conn| {
            let tx = conn.transaction()?;
            tx.execute(
                "UPDATE accounts SET password_hash = ?2 WHERE id = ?1",
                params![id, phc],
            )?;
            delete_listed(&tx, id, &ids, except)?;
            tx.commit()?;
            Ok(())
        })
        .await
    }

    /// A password reset, in one transaction: uses the reset link up, sets the
    /// password, confirms the address, revokes every session and uses up the
    /// account's other links. `false`, with nothing changed, if the link is
    /// unknown, used or expired.
    pub async fn reset_password(
        &self,
        token: &str,
        password_hash: &str,
        now_ms: i64,
    ) -> Result<bool> {
        let hash = hash_token(token);
        let phc = password_hash.to_string();
        self.run(move |conn| {
            let tx = conn.transaction()?;
            let account: Option<i64> = tx
                .query_row(
                    "UPDATE email_tokens SET used_ms = ?2
                     WHERE token_hash = ?1 AND purpose = 'reset' AND used_ms IS NULL
                         AND expires_ms > ?2
                     RETURNING account_id",
                    params![hash, now_ms],
                    |r| r.get(0),
                )
                .optional()?;
            let Some(account) = account else {
                return Ok(false);
            };
            tx.execute(
                "UPDATE accounts SET password_hash = ?2, email_verified = 1 WHERE id = ?1",
                params![account, phc],
            )?;
            tx.execute("DELETE FROM sessions WHERE account_id = ?1", [account])?;
            tx.execute(
                "UPDATE email_tokens SET used_ms = ?2 WHERE account_id = ?1 AND used_ms IS NULL",
                params![account, now_ms],
            )?;
            tx.commit()?;
            Ok(true)
        })
        .await
    }

    pub(crate) async fn add_free_signup(&self, account: i64, free: FreeSignup) -> Result<()> {
        self.run(move |conn| {
            conn.execute(
                "INSERT INTO free_signups (account_id, promotion, consent, agreed_ms)
                 VALUES (?1, ?2, ?3, ?4)",
                params![account, free.promotion, free.consent, free.agreed_ms],
            )?;
            Ok(())
        })
        .await
    }

    pub(crate) async fn free_signup(&self, account: i64) -> Result<Option<FreeSignup>> {
        self.run(move |conn| {
            Ok(conn
                .query_row(
                    "SELECT promotion, consent, agreed_ms FROM free_signups WHERE account_id = ?1",
                    [account],
                    |r| {
                        Ok(FreeSignup {
                            promotion: r.get(0)?,
                            consent: r.get(1)?,
                            agreed_ms: r.get(2)?,
                        })
                    },
                )
                .optional()?)
        })
        .await
    }

    pub(crate) async fn delete_free_signup(&self, account: i64) -> Result<()> {
        self.run(move |conn| {
            conn.execute("DELETE FROM free_signups WHERE account_id = ?1", [account])?;
            Ok(())
        })
        .await
    }

    /// The accounts that still wait for their free subscription. Those who agreed before `before_ms` are given up on.
    pub(crate) async fn waiting_free_signups(&self, before_ms: i64) -> Result<Vec<i64>> {
        self.run(move |conn| {
            conn.execute("DELETE FROM free_signups WHERE agreed_ms < ?1", [before_ms])?;
            let mut waiting = conn.prepare("SELECT account_id FROM free_signups")?;
            let ids = waiting.query_map([], |r| r.get(0))?;
            Ok(ids.collect::<rusqlite::Result<Vec<i64>>>()?)
        })
        .await
    }

    pub async fn set_verified(&self, id: i64, verified: bool) -> Result<bool> {
        self.set_account(id, "email_verified", verified).await
    }

    pub async fn set_disabled(&self, id: i64, disabled: bool) -> Result<bool> {
        self.set_account(id, "disabled", disabled).await
    }

    /// Deletes the account and everything of it in this database. Purging
    /// its sync data (and a pending rotation's) is the caller's.
    pub async fn delete_account(&self, id: i64) -> Result<bool> {
        self.run(move |conn| Ok(conn.execute("DELETE FROM accounts WHERE id = ?1", [id])? > 0))
            .await
    }

    // Sessions.

    /// Creates a session and returns it with its token, the only time the
    /// token is available. A device session gets [`Scopes::ALL`]; every
    /// session has `sync`.
    pub async fn create_session(
        &self,
        account_id: i64,
        kind: SessionKind,
        name: &str,
        scopes: Scopes,
        expires_ms: Option<i64>,
        now_ms: i64,
    ) -> Result<(Session, String)> {
        let token = new_token();
        let hash = hash_token(&token);
        let scopes = match kind {
            SessionKind::Device => Scopes::ALL,
            SessionKind::Token => scopes.union(Scopes::SYNC),
        };
        let name = name.to_string();
        let session = self
            .run(move |conn| {
                conn.execute(
                    "INSERT INTO sessions
                         (account_id, token_hash, kind, name, scopes, expires_ms,
                          created_ms, last_used_ms)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)",
                    params![
                        account_id,
                        hash,
                        kind.as_str(),
                        name,
                        scopes.names().join(" "),
                        expires_ms,
                        now_ms
                    ],
                )?;
                Ok(Session {
                    id: conn.last_insert_rowid(),
                    account_id,
                    kind,
                    name,
                    scopes,
                    expires_ms,
                    created_ms: now_ms,
                    last_used_ms: now_ms,
                })
            })
            .await?;
        Ok((session, token))
    }

    /// The unexpired session with `token`, and its account.
    pub async fn session_by_token(
        &self,
        token: &str,
        now_ms: i64,
    ) -> Result<Option<(Session, Account)>> {
        let hash = hash_token(token);
        self.run(move |conn| {
            Ok(conn
                .query_row(
                    &format!(
                        "SELECT {SESSION}, {ACCOUNT} FROM sessions s
                         JOIN accounts a ON a.id = s.account_id
                         WHERE s.token_hash = ?1 AND (s.expires_ms IS NULL OR s.expires_ms > ?2)"
                    ),
                    params![hash, now_ms],
                    |r| Ok((session_row(r)?, account_row(r, SESSION_COLS)?)),
                )
                .optional()?)
        })
        .await
    }

    /// The unexpired session with `token`: an account's, or a decoy.
    pub async fn lookup_session(&self, token: &str, now_ms: i64) -> Result<Option<Lookup>> {
        let hash = hash_token(token);
        self.run(move |conn| {
            let decoy = conn
                .query_row(
                    "SELECT id, decoy_client_id, created_ms FROM sessions
                     WHERE token_hash = ?1 AND kind = 'decoy'
                         AND (expires_ms IS NULL OR expires_ms > ?2)",
                    params![hash, now_ms],
                    |r| {
                        Ok(Decoy {
                            id: r.get(0)?,
                            client_id: uuid_at(r, 1)?,
                            created_ms: r.get(2)?,
                        })
                    },
                )
                .optional()?;
            if let Some(decoy) = decoy {
                return Ok(Some(Lookup::Decoy(decoy)));
            }
            Ok(conn
                .query_row(
                    &format!(
                        "SELECT {SESSION}, {ACCOUNT} FROM sessions s
                         JOIN accounts a ON a.id = s.account_id
                         WHERE s.token_hash = ?1 AND (s.expires_ms IS NULL OR s.expires_ms > ?2)"
                    ),
                    params![hash, now_ms],
                    |r| Ok(Lookup::Real(session_row(r)?, account_row(r, SESSION_COLS)?)),
                )
                .optional()?)
        })
        .await
    }

    /// Creates a decoy session with `client_id` and returns it with its token.
    pub async fn create_decoy(
        &self,
        client_id: Uuid,
        name: &str,
        now_ms: i64,
    ) -> Result<(Decoy, String)> {
        self.decoy(None, client_id, name, now_ms).await
    }

    /// [`Db::create_decoy`], using up the invite `code` in the same
    /// transaction, as a real signup does: `InviteInvalid` if it is missing,
    /// used or expired.
    pub async fn create_decoy_with_invite(
        &self,
        code: &str,
        client_id: Uuid,
        name: &str,
        now_ms: i64,
    ) -> Result<(Decoy, String)> {
        self.decoy(Some(hash_token(code)), client_id, name, now_ms)
            .await
    }

    async fn decoy(
        &self,
        invite_hash: Option<String>,
        client_id: Uuid,
        name: &str,
        now_ms: i64,
    ) -> Result<(Decoy, String)> {
        let token = new_token();
        let hash = hash_token(&token);
        let name = name.to_string();
        let decoy = self
            .run(move |conn| {
                let tx = conn.transaction()?;
                if let Some(invite) = invite_hash {
                    use_invite(&tx, &invite, now_ms)?;
                }
                tx.execute(
                    "INSERT INTO sessions
                         (decoy_client_id, token_hash, kind, name, scopes, created_ms,
                          last_used_ms)
                     VALUES (?1, ?2, 'decoy', ?3, ?4, ?5, ?5)",
                    params![
                        client_id.to_string(),
                        hash,
                        name,
                        Scopes::ALL.names().join(" "),
                        now_ms
                    ],
                )?;
                let decoy = Decoy {
                    id: tx.last_insert_rowid(),
                    client_id,
                    created_ms: now_ms,
                };
                tx.commit()?;
                Ok(decoy)
            })
            .await?;
        Ok((decoy, token))
    }

    /// Deletes the decoys created before `before_ms`. Returns how many.
    pub async fn delete_decoys(&self, before_ms: i64) -> Result<usize> {
        self.run(move |conn| {
            Ok(conn.execute(
                "DELETE FROM sessions WHERE kind = 'decoy' AND created_ms < ?1",
                [before_ms],
            )?)
        })
        .await
    }

    /// Deletes what can no longer be used: `token` and `device` sessions that
    /// expired before `now_ms` (their registrations and grants go with them
    /// by `ON DELETE CASCADE`), and invites, email tokens and pairings
    /// that expired, or were used more than `keep_used_ms` ago. Decoys are
    /// left to [`Db::delete_decoys`].
    pub async fn delete_dead_rows(&self, now_ms: i64, keep_used_ms: i64) -> Result<DeadRows> {
        self.run(move |conn| {
            let used_before = now_ms - keep_used_ms;
            let sessions = conn.execute(
                "DELETE FROM sessions
                 WHERE kind IN ('token', 'device') AND expires_ms IS NOT NULL AND expires_ms < ?1",
                [now_ms],
            )?;
            let dead = |table: &str| {
                conn.execute(
                    &format!("DELETE FROM {table} WHERE expires_ms < ?1 OR used_ms < ?2"),
                    params![now_ms, used_before],
                )
            };
            Ok(DeadRows {
                sessions,
                invites: dead("invites")?,
                email_tokens: dead("email_tokens")?,
                pairings: conn.execute("DELETE FROM pairings WHERE expires_ms < ?1", [now_ms])?,
            })
        })
        .await
    }

    /// The ids of the sessions [`Db::delete_dead_rows`] would delete for
    /// having expired at `now_ms`.
    pub async fn expired_session_ids(&self, now_ms: i64) -> Result<Vec<i64>> {
        self.run(move |conn| {
            let mut stmt = conn.prepare(
                "SELECT id FROM sessions
                 WHERE kind IN ('token', 'device') AND expires_ms IS NOT NULL AND expires_ms < ?1",
            )?;
            let ids = stmt
                .query_map([now_ms], |r| r.get(0))?
                .collect::<rusqlite::Result<Vec<i64>>>()?;
            Ok(ids)
        })
        .await
    }

    /// The accounts with an unverified address created before `before_ms`.
    pub async fn unverified_before(&self, before_ms: i64) -> Result<Vec<Account>> {
        self.run(move |conn| {
            let mut stmt = conn.prepare(&format!(
                "SELECT {ACCOUNT} FROM accounts a
                 WHERE a.email_verified = 0 AND a.created_ms < ?1 ORDER BY a.id"
            ))?;
            let rows = stmt.query_map([before_ms], |r| account_row(r, 0))?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
        })
        .await
    }

    /// Deletes the account if its address is still unverified (like
    /// [`Db::delete_account`]). Returns whether it did.
    pub async fn delete_unverified_account(&self, id: i64) -> Result<bool> {
        self.run(move |conn| {
            Ok(conn.execute(
                "DELETE FROM accounts WHERE id = ?1 AND email_verified = 0",
                [id],
            )? > 0)
        })
        .await
    }

    /// Records a use of the session, unless one was recorded in the last
    /// minute. Returns whether it wrote.
    pub async fn touch_session(&self, id: i64, now_ms: i64) -> Result<bool> {
        self.run(move |conn| {
            let n = conn.execute(
                "UPDATE sessions SET last_used_ms = ?2 WHERE id = ?1 AND last_used_ms <= ?3",
                params![id, now_ms, now_ms - TOUCH_EVERY_MS],
            )?;
            Ok(n > 0)
        })
        .await
    }

    /// Whether session `id` exists (an account's or a decoy) and hasn't
    /// expired.
    pub async fn session_live(&self, id: i64, now_ms: i64) -> Result<bool> {
        self.run(move |conn| {
            Ok(conn
                .query_row(
                    "SELECT 1 FROM sessions
                     WHERE id = ?1 AND (expires_ms IS NULL OR expires_ms > ?2)",
                    params![id, now_ms],
                    |_| Ok(()),
                )
                .optional()?
                .is_some())
        })
        .await
    }

    /// The account's sessions, oldest first.
    pub async fn sessions(&self, account_id: i64) -> Result<Vec<Session>> {
        self.run(move |conn| {
            let mut stmt = conn.prepare(&format!(
                "SELECT {SESSION} FROM sessions s WHERE s.account_id = ?1 ORDER BY s.id"
            ))?;
            let rows = stmt.query_map([account_id], session_row)?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
        })
        .await
    }

    /// Revokes (deletes) one session. Returns whether it existed.
    pub async fn revoke_session(&self, id: i64) -> Result<bool> {
        self.run(move |conn| Ok(conn.execute("DELETE FROM sessions WHERE id = ?1", [id])? > 0))
            .await
    }

    /// Revokes those of `ids` that are the account's, never `except`.
    /// Returns how many.
    pub async fn revoke_listed(&self, account_id: i64, ids: &[i64], except: i64) -> Result<usize> {
        let ids = ids.to_vec();
        self.run(move |conn| {
            let tx = conn.transaction()?;
            let n = delete_listed(&tx, account_id, &ids, except)?;
            tx.commit()?;
            Ok(n)
        })
        .await
    }

    // Single-use records. `take_*` marks the record used and returns it, in
    // one statement, if it exists, is unused and hasn't expired.

    pub async fn create_invite(
        &self,
        created_by: Option<i64>,
        expires_ms: i64,
        now_ms: i64,
    ) -> Result<(Invite, String)> {
        let token = new_token();
        let hash = hash_token(&token);
        let invite = self
            .run(move |conn| {
                conn.execute(
                    "INSERT INTO invites (code_hash, created_by, expires_ms, created_ms)
                     VALUES (?1, ?2, ?3, ?4)",
                    params![hash, created_by, expires_ms, now_ms],
                )?;
                Ok(Invite {
                    id: conn.last_insert_rowid(),
                    created_by,
                    expires_ms,
                    created_ms: now_ms,
                })
            })
            .await?;
        Ok((invite, token))
    }

    pub async fn create_email_token(
        &self,
        account_id: i64,
        purpose: EmailPurpose,
        expires_ms: i64,
        now_ms: i64,
    ) -> Result<(EmailToken, String)> {
        let token = new_token();
        let hash = hash_token(&token);
        let record = self
            .run(move |conn| {
                conn.execute(
                    "INSERT INTO email_tokens
                         (token_hash, account_id, purpose, expires_ms, created_ms)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![hash, account_id, purpose.as_str(), expires_ms, now_ms],
                )?;
                Ok(EmailToken {
                    id: conn.last_insert_rowid(),
                    account_id,
                    purpose,
                    expires_ms,
                    created_ms: now_ms,
                })
            })
            .await?;
        Ok((record, token))
    }

    /// Takes the email token only if it is for `purpose`.
    pub async fn take_email_token(
        &self,
        token: &str,
        purpose: EmailPurpose,
        now_ms: i64,
    ) -> Result<Option<EmailToken>> {
        let hash = hash_token(token);
        self.run(move |conn| {
            Ok(conn
                .query_row(
                    "UPDATE email_tokens SET used_ms = ?2
                     WHERE token_hash = ?1 AND purpose = ?3 AND used_ms IS NULL
                         AND expires_ms > ?2
                     RETURNING id, account_id, expires_ms, created_ms",
                    params![hash, now_ms, purpose.as_str()],
                    |r| {
                        Ok(EmailToken {
                            id: r.get(0)?,
                            account_id: r.get(1)?,
                            purpose,
                            expires_ms: r.get(2)?,
                            created_ms: r.get(3)?,
                        })
                    },
                )
                .optional()?)
        })
        .await
    }

    /// The account an email link belongs to, if the link is for `purpose`, unused
    /// and hasn't expired. Doesn't use it up.
    pub async fn email_token_account(
        &self,
        token: &str,
        purpose: EmailPurpose,
        now_ms: i64,
    ) -> Result<Option<i64>> {
        let hash = hash_token(token);
        self.run(move |conn| {
            Ok(conn
                .query_row(
                    "SELECT account_id FROM email_tokens
                     WHERE token_hash = ?1 AND purpose = ?3 AND used_ms IS NULL
                         AND expires_ms > ?2",
                    params![hash, now_ms, purpose.as_str()],
                    |r| r.get(0),
                )
                .optional()?)
        })
        .await
    }

    // The waiting list.

    /// Notes that `email` asks to hear about `country`; the token for its link.
    pub async fn add_waiting(&self, email: &str, country: &str, now_ms: i64) -> Result<String> {
        let token = new_token();
        let hash = hash_token(&token);
        let (email, country) = (email.to_string(), country.to_string());
        self.run(move |conn| {
            conn.execute(
                "INSERT INTO waiting (token_hash, email, country, created_ms)
                 VALUES (?1, ?2, ?3, ?4)",
                params![hash, email, country, now_ms],
            )?;
            Ok(())
        })
        .await?;
        Ok(token)
    }

    /// The address and the country a link is for, confirmed or not.
    pub async fn waiting(&self, token: &str) -> Result<Option<(String, String)>> {
        let hash = hash_token(token);
        self.run(move |conn| {
            Ok(conn
                .query_row(
                    "SELECT email, country FROM waiting WHERE token_hash = ?1",
                    [hash],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?)
        })
        .await
    }

    /// Confirms the entry a link is for and returns its country. It replaces
    /// what the address asked for before. Again: the same answer. An entry
    /// from before `after_ms` can't be confirmed any more.
    pub async fn confirm_waiting(
        &self,
        token: &str,
        after_ms: i64,
        now_ms: i64,
    ) -> Result<Option<String>> {
        let hash = hash_token(token);
        self.run(move |conn| {
            let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let found: Option<(i64, String, String)> = tx
                .query_row(
                    "UPDATE waiting SET confirmed_ms = COALESCE(confirmed_ms, ?2)
                     WHERE token_hash = ?1 AND (confirmed_ms IS NOT NULL OR created_ms >= ?3)
                     RETURNING id, email, country",
                    params![hash, now_ms, after_ms],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()?;
            if let Some((id, email, _)) = &found {
                tx.execute(
                    "DELETE FROM waiting
                     WHERE email = ?1 AND id <> ?2 AND confirmed_ms IS NOT NULL",
                    params![email, id],
                )?;
            }
            tx.commit()?;
            Ok(found.map(|(_, _, country)| country))
        })
        .await
    }

    /// Takes the address a link is for off the list, with everything else it
    /// asked for; false when the link is for nothing.
    pub async fn remove_waiting(&self, token: &str) -> Result<bool> {
        let hash = hash_token(token);
        self.run(move |conn| {
            Ok(conn.execute(
                "DELETE FROM waiting
                 WHERE email = (SELECT email FROM waiting WHERE token_hash = ?1)",
                [hash],
            )? > 0)
        })
        .await
    }

    /// Deletes the entries made before `before_ms` and never confirmed.
    pub async fn delete_unconfirmed_waiting(&self, before_ms: i64) -> Result<usize> {
        self.run(move |conn| {
            Ok(conn.execute(
                "DELETE FROM waiting WHERE confirmed_ms IS NULL AND created_ms < ?1",
                [before_ms],
            )?)
        })
        .await
    }

    /// How many confirmed addresses wait for each country, most first.
    pub async fn waiting_counts(&self) -> Result<Vec<(String, i64)>> {
        self.run(|conn| {
            let mut stmt = conn.prepare(
                "SELECT country, COUNT(*) FROM waiting WHERE confirmed_ms IS NOT NULL
                 GROUP BY country ORDER BY COUNT(*) DESC, country",
            )?;
            let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
            Ok(rows.collect::<rusqlite::Result<_>>()?)
        })
        .await
    }

    /// The confirmed addresses that wait for `country`.
    pub async fn waiting_for(&self, country: &str) -> Result<Vec<String>> {
        let country = country.to_string();
        self.run(move |conn| {
            let mut stmt = conn.prepare(
                "SELECT email FROM waiting
                 WHERE country = ?1 AND confirmed_ms IS NOT NULL ORDER BY id",
            )?;
            let rows = stmt.query_map([country], |r| r.get(0))?;
            Ok(rows.collect::<rusqlite::Result<_>>()?)
        })
        .await
    }

    /// Forgets that `email` waits for `country`, once it was told.
    pub async fn forget_waiting(&self, email: &str, country: &str) -> Result<()> {
        let (email, country) = (email.to_string(), country.to_string());
        self.run(move |conn| {
            conn.execute(
                "DELETE FROM waiting WHERE email = ?1 AND country = ?2",
                [email, country],
            )?;
            Ok(())
        })
        .await
    }

    // Rotations.

    /// The account's pending rotation.
    pub async fn rotation(&self, account_id: i64) -> Result<Option<Rotation>> {
        self.run(move |conn| {
            Ok(conn
                .query_row(
                    "SELECT pending_client_id, session_id, started_ms FROM rotations
                     WHERE account_id = ?1",
                    [account_id],
                    |r| {
                        Ok(Rotation {
                            account_id,
                            pending_client_id: uuid_at(r, 0)?,
                            session_id: r.get(1)?,
                            started_ms: r.get(2)?,
                        })
                    },
                )
                .optional()?)
        })
        .await
    }

    /// The account's pending rotation, if the session that began it is still
    /// live: only such a rotation blocks the old id's writes. (A rotation
    /// whose session is gone can't be committed; it stays until a begin,
    /// abort or delete purges it.)
    pub async fn live_rotation(&self, account_id: i64, now_ms: i64) -> Result<Option<Rotation>> {
        self.run(move |conn| {
            Ok(conn
                .query_row(
                    "SELECT r.pending_client_id, r.session_id, r.started_ms FROM rotations r
                     JOIN sessions s ON s.id = r.session_id AND s.account_id = r.account_id
                     WHERE r.account_id = ?1
                         AND (s.expires_ms IS NULL OR s.expires_ms > ?2)",
                    params![account_id, now_ms],
                    |r| {
                        Ok(Rotation {
                            account_id,
                            pending_client_id: uuid_at(r, 0)?,
                            session_id: r.get(1)?,
                            started_ms: r.get(2)?,
                        })
                    },
                )
                .optional()?)
        })
        .await
    }

    /// The pending rotation whose new client id is `client_id`.
    pub async fn rotation_by_pending(&self, client_id: Uuid) -> Result<Option<Rotation>> {
        self.run(move |conn| {
            Ok(conn
                .query_row(
                    "SELECT account_id, pending_client_id, session_id, started_ms FROM rotations
                     WHERE pending_client_id = ?1",
                    [client_id.to_string()],
                    |r| {
                        Ok(Rotation {
                            account_id: r.get(0)?,
                            pending_client_id: uuid_at(r, 1)?,
                            session_id: r.get(2)?,
                            started_ms: r.get(3)?,
                        })
                    },
                )
                .optional()?)
        })
        .await
    }

    /// Records a pending rotation to `pending`, begun by `session_id`, replacing
    /// any other. The gate must match both the account and the session (ids
    /// are never reused, but a revoked session leaves the row). Returns
    /// the replaced pending client id, whose rows the caller purges.
    pub async fn begin_rotation(
        &self,
        account_id: i64,
        pending: Uuid,
        session_id: i64,
        now_ms: i64,
    ) -> Result<Option<Uuid>> {
        self.run(move |conn| {
            let tx = conn.transaction()?;
            let replaced = tx
                .query_row(
                    "SELECT pending_client_id FROM rotations WHERE account_id = ?1",
                    [account_id],
                    |r| uuid_at(r, 0),
                )
                .optional()?;
            tx.execute(
                "INSERT INTO rotations (account_id, pending_client_id, session_id, started_ms)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT (account_id) DO UPDATE SET
                     pending_client_id = excluded.pending_client_id,
                     session_id = excluded.session_id,
                     started_ms = excluded.started_ms",
                params![account_id, pending.to_string(), session_id, now_ms],
            )?;
            // Their key is about to be the old one.
            tx.execute(
                &format!(
                    "{} 'key_changed' WHERE account_id = ?1
                         AND state IN ('open', 'joined', 'approved')",
                    super::pairing::END
                ),
                [account_id],
            )?;
            tx.commit()?;
            Ok(replaced)
        })
        .await
    }

    /// Finishes the account's pending rotation, if `session_id` began it, in
    /// one transaction: the account takes the pending client id, the
    /// rotation row goes, and every
    /// other session of the account is revoked (their push registrations and
    /// pairings with them). Returns `(old, new)` client ids, `None` if
    /// there is no such rotation or the rotating session was revoked
    /// meanwhile (revokes don't take `sync_writes`). The old id goes into
    /// `pending_purges` in the same transaction, so its purge can't be
    /// forgotten: the caller purges it, then removes the note.
    pub async fn commit_rotation(
        &self,
        account_id: i64,
        session_id: i64,
        now_ms: i64,
    ) -> Result<Option<(Uuid, Uuid)>> {
        self.run(move |conn| {
            let tx = conn.transaction()?;
            let ids = tx
                .query_row(
                    "SELECT a.client_id, r.pending_client_id FROM rotations r
                     JOIN accounts a ON a.id = r.account_id
                     WHERE r.account_id = ?1 AND r.session_id = ?2
                       AND EXISTS (SELECT 1 FROM sessions s
                                   WHERE s.id = ?2 AND s.account_id = ?1)",
                    params![account_id, session_id],
                    |r| Ok((uuid_at(r, 0)?, uuid_at(r, 1)?)),
                )
                .optional()?;
            let Some((old, new)) = ids else {
                return Ok(None);
            };
            tx.execute(
                "UPDATE accounts SET client_id = ?2 WHERE id = ?1",
                params![account_id, new.to_string()],
            )?;
            tx.execute("DELETE FROM rotations WHERE account_id = ?1", [account_id])?;
            insert_pending_purge(&tx, old, "rotation", now_ms)?;
            tx.execute(
                "DELETE FROM sessions WHERE account_id = ?1 AND id != ?2",
                params![account_id, session_id],
            )?;
            tx.commit()?;
            Ok(Some((old, new)))
        })
        .await
    }

    /// Forgets the account's pending rotation. Returns whether there was one.
    pub async fn delete_rotation(&self, account_id: i64) -> Result<bool> {
        self.run(move |conn| {
            Ok(conn.execute("DELETE FROM rotations WHERE account_id = ?1", [account_id])? > 0)
        })
        .await
    }

    // Purges still to do, which the sweeper retries.

    /// Notes that `client`'s sync rows still have to be deleted (`reason`:
    /// `delete`, `rotation` or `unconfirmed`). Noting it twice keeps the
    /// first.
    pub async fn add_pending_purge(
        &self,
        client: Uuid,
        reason: &'static str,
        now_ms: i64,
    ) -> Result<()> {
        self.run(move |conn| insert_pending_purge(conn, client, reason, now_ms))
            .await
    }

    /// The client ids whose purge is pending, oldest first.
    pub async fn pending_purges(&self) -> Result<Vec<Uuid>> {
        self.run(move |conn| {
            let mut stmt = conn
                .prepare("SELECT client_id FROM pending_purges ORDER BY created_ms, client_id")?;
            let rows = stmt.query_map([], |r| uuid_at(r, 0))?;
            Ok(rows.collect::<rusqlite::Result<_>>()?)
        })
        .await
    }

    /// Forgets a pending purge once it has been done.
    pub async fn remove_pending_purge(&self, client: Uuid) -> Result<()> {
        self.run(move |conn| {
            conn.execute(
                "DELETE FROM pending_purges WHERE client_id = ?1",
                [client.to_string()],
            )?;
            Ok(())
        })
        .await
    }

    // Billing.

    pub async fn account_by_uid(&self, uid: Uuid) -> Result<Option<Account>> {
        self.account_where("a.uid = ?1", uid.to_string()).await
    }

    pub async fn account_by_customer(&self, customer: &str) -> Result<Option<Account>> {
        self.account_where("a.stripe_customer = ?1", customer.to_string())
            .await
    }

    /// Stores Stripe's id for the account unless it has one, and returns the one
    /// it has then: the operator CLI and the server don't share locks.
    pub async fn set_stripe_customer(&self, id: i64, customer: String) -> Result<String> {
        self.run(move |conn| {
            let found = conn
                .query_row(
                    "UPDATE accounts SET stripe_customer = COALESCE(stripe_customer, ?2)
                     WHERE id = ?1 RETURNING stripe_customer",
                    params![id, customer],
                    |r| r.get(0),
                )
                .optional()?;
            found.ok_or_else(|| DbError::Other("the account is gone".into()))
        })
        .await
    }

    /// Stores what Stripe said about the account (not its customer id).
    pub async fn set_billing(&self, id: i64, b: Billing) -> Result<()> {
        self.run(move |conn| {
            conn.execute(
                "UPDATE accounts SET stripe_subscription = ?2, stripe_status = ?3,
                     billing_interval = ?4, billing_free = ?5, billing_ends = ?6,
                     paid_until_ms = ?7, trial_used = ?8, billing_checked_ms = ?9,
                     first_paid_ms = ?10
                 WHERE id = ?1",
                params![
                    id,
                    b.subscription,
                    b.status,
                    b.interval,
                    b.free,
                    b.ends,
                    b.paid_until_ms,
                    b.trial_used,
                    b.checked_ms,
                    b.first_paid_ms
                ],
            )?;
            Ok(())
        })
        .await
    }

    pub async fn set_data_deleted(&self, id: i64, now_ms: i64) -> Result<bool> {
        self.set_account(id, "data_deleted_ms", now_ms).await
    }

    /// The day named in the notice `kind` the account got about `for_ms` (or
    /// when it was sent).
    pub async fn billing_notice(
        &self,
        account_id: i64,
        kind: &'static str,
        for_ms: i64,
    ) -> Result<Option<i64>> {
        self.run(move |conn| {
            Ok(conn
                .query_row(
                    "SELECT COALESCE(named_ms, created_ms) FROM billing_notices
                     WHERE account_id = ?1 AND kind = ?2 AND for_ms = ?3",
                    params![account_id, kind, for_ms],
                    |r| r.get(0),
                )
                .optional()?)
        })
        .await
    }

    /// Records a notice; the first one of a kind and paid date stays.
    pub async fn add_billing_notice(
        &self,
        account_id: i64,
        kind: &'static str,
        for_ms: i64,
        named_ms: Option<i64>,
        text: String,
        now_ms: i64,
    ) -> Result<()> {
        self.run(move |conn| {
            conn.execute(
                "INSERT INTO billing_notices (account_id, kind, for_ms, named_ms, text, created_ms)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6) ON CONFLICT DO NOTHING",
                params![account_id, kind, for_ms, named_ms, text, now_ms],
            )?;
            Ok(())
        })
        .await
    }

    /// The account's notices as (kind, text), oldest first.
    pub async fn billing_notices(&self, account_id: i64) -> Result<Vec<(String, String)>> {
        self.run(move |conn| {
            let mut stmt = conn.prepare(
                "SELECT kind, text FROM billing_notices WHERE account_id = ?1 ORDER BY id",
            )?;
            let rows = stmt.query_map([account_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
        })
        .await
    }

    /// The accounts Stripe knows that it was last asked about before
    /// `before_ms`, longest ago first.
    pub async fn billing_due(&self, before_ms: i64) -> Result<Vec<Account>> {
        self.run(move |conn| {
            let mut stmt = conn.prepare(&format!(
                "SELECT {ACCOUNT} FROM accounts a
                 WHERE a.stripe_customer IS NOT NULL
                     AND COALESCE(a.billing_checked_ms, 0) < ?1
                 ORDER BY a.billing_checked_ms, a.id"
            ))?;
            let rows = stmt.query_map([before_ms], |r| account_row(r, 0))?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
        })
        .await
    }

    // The operator CLI.

    /// Every account with its sessions, by email address.
    pub async fn account_summaries(&self) -> Result<Vec<AccountSummary>> {
        self.run(move |conn| {
            let mut stmt = conn.prepare(&format!(
                "SELECT {ACCOUNT}, COUNT(s.id), MAX(s.last_used_ms) FROM accounts a
                 LEFT JOIN sessions s ON s.account_id = a.id
                 GROUP BY a.id ORDER BY a.email"
            ))?;
            let rows = stmt.query_map([], |r| {
                Ok(AccountSummary {
                    account: account_row(r, 0)?,
                    sessions: r.get(ACCOUNT_COLS)?,
                    last_used_ms: r.get(ACCOUNT_COLS + 1)?,
                })
            })?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
        })
        .await
    }

    /// Every client id this database gives a use: the accounts', the
    /// pending rotations' and the decoys'.
    pub async fn known_client_ids(&self) -> Result<std::collections::HashSet<Uuid>> {
        self.run(move |conn| {
            let mut stmt = conn.prepare(
                "SELECT client_id FROM accounts
                 UNION SELECT pending_client_id FROM rotations
                 UNION SELECT decoy_client_id FROM sessions WHERE decoy_client_id IS NOT NULL",
            )?;
            let rows = stmt.query_map([], |r| uuid_at(r, 0))?;
            Ok(rows.collect::<rusqlite::Result<_>>()?)
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounts::secret::{hash_token, new_token};

    const NOW: i64 = 1_000_000_000;
    const MIN: i64 = 60_000;

    fn client(n: u128) -> Uuid {
        Uuid::from_u128(n)
    }

    async fn account(db: &Db, email: &str, n: u128) -> Account {
        db.create_account(email, "$argon2id$fake", client(n), NOW)
            .await
            .unwrap()
    }

    /// A pairing that expires at `NOW + MIN`.
    async fn pairing(db: &Db, account: i64, session: i64) {
        db.run(move |c| {
            c.execute(
                "INSERT INTO pairings (id_hash, account_id, session_id, expires_ms, state)
                 VALUES ('x', ?1, ?2, ?3, 'open')",
                params![account, session, NOW + MIN],
            )?;
            Ok(())
        })
        .await
        .unwrap();
    }

    async fn device(db: &Db, account: i64) -> (Session, String) {
        db.create_session(
            account,
            SessionKind::Device,
            "Pixel",
            Scopes::SYNC,
            None,
            NOW,
        )
        .await
        .unwrap()
    }

    #[tokio::test]
    async fn accounts_roundtrip_and_setters() {
        let db = Db::in_memory().unwrap();
        let a = account(&db, "ana@example.com", 1).await;
        assert_eq!(a.email, "ana@example.com");
        assert!(!a.email_verified && !a.disabled);
        assert_eq!(
            (a.client_id, a.key_format, a.created_ms),
            (client(1), 2, NOW)
        );
        assert_eq!(db.account_by_id(a.id).await.unwrap(), Some(a.clone()));
        assert_eq!(
            db.account_by_client_id(client(1)).await.unwrap(),
            Some(a.clone())
        );
        assert_eq!(db.account_by_client_id(client(2)).await.unwrap(), None);

        db.change_password(a.id, "$argon2id$new", &[], 0)
            .await
            .unwrap();
        assert!(db.set_verified(a.id, true).await.unwrap());
        assert!(db.set_disabled(a.id, true).await.unwrap());
        let b = db.account_by_id(a.id).await.unwrap().unwrap();
        assert_eq!(b.password_hash, "$argon2id$new");
        assert!(b.email_verified && b.disabled);
        assert!(!db.set_disabled(a.id + 100, true).await.unwrap());
    }

    #[tokio::test]
    async fn emails_are_case_folded_and_trimmed() {
        let db = Db::in_memory().unwrap();
        let a = account(&db, " Ana@Example.COM ", 1).await;
        assert_eq!(a.email, "ana@example.com");
        let again = db
            .create_account("ana@example.com", "$argon2id$fake", client(2), NOW)
            .await;
        assert!(matches!(again, Err(DbError::EmailTaken)), "{again:?}");
        assert_eq!(
            db.account_by_email("ANA@example.com ").await.unwrap(),
            Some(a.clone())
        );
        assert_eq!(db.account_by_email("not an email").await.unwrap(), None);
        let bad = db
            .create_account("nope", "$argon2id$fake", client(3), NOW)
            .await;
        assert!(matches!(bad, Err(DbError::EmailInvalid)), "{bad:?}");
    }

    #[tokio::test]
    async fn decoys_are_found_and_swept() {
        let db = Db::in_memory().unwrap();
        let a = account(&db, "ana@example.com", 1).await;
        let (s, token) = device(&db, a.id).await;
        let (decoy, decoy_token) = db.create_decoy(client(9), "phone", NOW).await.unwrap();
        assert_eq!(decoy.client_id, client(9));
        assert_eq!(
            db.lookup_session(&decoy_token, NOW).await.unwrap(),
            Some(Lookup::Decoy(decoy.clone()))
        );
        assert_eq!(
            db.lookup_session(&token, NOW).await.unwrap(),
            Some(Lookup::Real(s, a.clone()))
        );
        assert_eq!(db.lookup_session(&new_token(), NOW).await.unwrap(), None);
        // Not an account's session.
        assert_eq!(db.session_by_token(&decoy_token, NOW).await.unwrap(), None);
        assert_eq!(db.sessions(a.id).await.unwrap().len(), 1);

        assert_eq!(db.delete_decoys(NOW).await.unwrap(), 0);
        assert_eq!(db.delete_decoys(NOW + 1).await.unwrap(), 1);
        assert_eq!(db.lookup_session(&decoy_token, NOW).await.unwrap(), None);
    }

    #[tokio::test]
    async fn sweep_deletes_expired_tokens_and_used_links() {
        const DAY: i64 = 24 * 60 * MIN;
        let db = Db::in_memory().unwrap();
        let a = account(&db, "ana@example.com", 1).await;
        let mk = |expires: Option<i64>| {
            db.create_session(a.id, SessionKind::Token, "t", Scopes::SYNC, expires, NOW)
        };
        let (dead, _) = mk(Some(NOW + MIN)).await.unwrap();
        let (live, live_token) = mk(Some(NOW + 10 * DAY)).await.unwrap();
        let (forever, _) = mk(None).await.unwrap();
        let (device, _) = device(&db, a.id).await;
        for s in [dead.id, live.id] {
            db.run(move |c| {
                c.execute(
                    "INSERT INTO registrations
                         (account_id, session_id, transport, endpoint, updated_at, seq)
                     VALUES (1, ?1, 'unifiedpush', 'https://push.example.com/x', 0, 0)",
                    [s],
                )?;
                Ok(())
            })
            .await
            .unwrap();
        }
        let now = NOW + 9 * DAY;
        let week = 7 * DAY;
        let (_, old_invite) = db
            .create_invite(Some(a.id), NOW + 30 * DAY, NOW)
            .await
            .unwrap();
        let (_, new_invite) = db
            .create_invite(Some(a.id), NOW + 30 * DAY, NOW)
            .await
            .unwrap();
        let (_, unused) = db
            .create_invite(Some(a.id), NOW + 30 * DAY, NOW)
            .await
            .unwrap();
        db.run({
            let (o, n) = (hash_token(&old_invite), hash_token(&new_invite));
            move |c| {
                use_invite(c, &o, NOW)?;
                use_invite(c, &n, now - DAY)
            }
        })
        .await
        .unwrap();
        db.create_email_token(a.id, EmailPurpose::Verify, NOW + MIN, NOW)
            .await
            .unwrap();
        pairing(&db, a.id, live.id).await;

        let d = db.delete_dead_rows(now, week).await.unwrap();
        assert_eq!(
            d,
            DeadRows {
                sessions: 1,
                invites: 1,
                email_tokens: 1,
                pairings: 1
            }
        );
        let kept: Vec<i64> = db
            .sessions(a.id)
            .await
            .unwrap()
            .iter()
            .map(|s| s.id)
            .collect();
        assert!(kept.contains(&live.id) && kept.contains(&forever.id) && kept.contains(&device.id));
        assert!(!kept.contains(&dead.id));
        assert!(
            db.session_by_token(&live_token, now)
                .await
                .unwrap()
                .is_some()
        );
        // The dead token's registration is gone with it, the live one's stays.
        let regs: Vec<i64> = db
            .run(|c| {
                let mut st = c.prepare("SELECT session_id FROM registrations")?;
                Ok(st
                    .query_map([], |r| r.get(0))?
                    .collect::<rusqlite::Result<_>>()?)
            })
            .await
            .unwrap();
        assert_eq!(regs, vec![live.id]);
        // Invites: the 1-day-old used one and the unused one remain.
        let left: i64 = db
            .run(|c| Ok(c.query_row("SELECT COUNT(*) FROM invites", [], |r| r.get(0))?))
            .await
            .unwrap();
        assert_eq!(left, 2);
        let _ = unused;
        // Nothing more to delete.
        assert_eq!(
            db.delete_dead_rows(now, week).await.unwrap(),
            DeadRows {
                sessions: 0,
                invites: 0,
                email_tokens: 0,
                pairings: 0
            }
        );
    }

    #[tokio::test]
    async fn unverified_accounts_can_be_swept() {
        let db = Db::in_memory().unwrap();
        let a = account(&db, "ana@example.com", 1).await;
        let b = account(&db, "bo@example.com", 2).await;
        db.set_verified(b.id, true).await.unwrap();
        assert!(db.unverified_before(NOW).await.unwrap().is_empty());
        assert_eq!(
            db.unverified_before(NOW + 1).await.unwrap(),
            vec![a.clone()]
        );
        assert!(!db.delete_unverified_account(b.id).await.unwrap());
        assert!(db.delete_unverified_account(a.id).await.unwrap());
        assert_eq!(db.account_by_id(a.id).await.unwrap(), None);
        assert!(db.account_by_id(b.id).await.unwrap().is_some());
    }

    #[tokio::test]
    async fn session_lookup_by_token_only() {
        let db = Db::in_memory().unwrap();
        let a = account(&db, "ana@example.com", 1).await;
        let (s, token) = device(&db, a.id).await;
        assert_eq!(token.len(), 43);
        // Device sessions have every scope and never expire.
        assert_eq!(
            (s.kind, s.scopes, s.expires_ms),
            (SessionKind::Device, Scopes::ALL, None)
        );
        let (found, owner) = db.session_by_token(&token, NOW).await.unwrap().unwrap();
        assert_eq!((found, owner), (s.clone(), a));
        assert_eq!(db.session_by_token(&new_token(), NOW).await.unwrap(), None);
        // Not by its hash either.
        assert_eq!(
            db.session_by_token(&hash_token(&token), NOW).await.unwrap(),
            None
        );

        // No column of any row holds the token itself.
        let conn = db.conn.clone();
        let values: Vec<String> = tokio::task::spawn_blocking(move || {
            let conn = conn.lock().unwrap();
            let mut stmt = conn.prepare("SELECT * FROM sessions").unwrap();
            let columns = stmt.column_count();
            let mut rows = stmt.query([]).unwrap();
            let mut out = Vec::new();
            while let Some(row) = rows.next().unwrap() {
                for i in 0..columns {
                    let v: rusqlite::types::Value = row.get(i).unwrap();
                    out.push(format!("{v:?}"));
                }
            }
            out
        })
        .await
        .unwrap();
        assert_eq!(values.len(), 10);
        assert!(values.iter().any(|v| v.contains(&hash_token(&token))));
        let leaked = values.iter().filter(|v| v.contains(&token)).count();
        assert_eq!(leaked, 0);
    }

    #[tokio::test]
    async fn expired_token_sessions_are_ignored() {
        let db = Db::in_memory().unwrap();
        let a = account(&db, "ana@example.com", 1).await;
        let scopes = Scopes::parse(&["account:read".to_string()]).unwrap();
        let (s, token) = db
            .create_session(
                a.id,
                SessionKind::Token,
                "agent",
                scopes,
                Some(NOW + MIN),
                NOW,
            )
            .await
            .unwrap();
        assert_eq!((s.kind, s.scopes), (SessionKind::Token, scopes));
        assert!(
            db.session_by_token(&token, NOW + MIN - 1)
                .await
                .unwrap()
                .is_some()
        );
        assert_eq!(db.session_by_token(&token, NOW + MIN).await.unwrap(), None);
    }

    #[tokio::test]
    async fn touch_writes_at_most_once_a_minute() {
        let db = Db::in_memory().unwrap();
        let a = account(&db, "ana@example.com", 1).await;
        let (s, token) = device(&db, a.id).await;
        assert!(!db.touch_session(s.id, NOW + MIN - 1).await.unwrap());
        assert!(db.touch_session(s.id, NOW + MIN).await.unwrap());
        assert!(!db.touch_session(s.id, NOW + MIN + 1).await.unwrap());
        let (s, _) = db.session_by_token(&token, NOW).await.unwrap().unwrap();
        assert_eq!(s.last_used_ms, NOW + MIN);
    }

    #[tokio::test]
    async fn deleted_ids_are_not_reused() {
        let db = Db::in_memory().unwrap();
        let a = account(&db, "ana@example.com", 1).await;
        let (s, _) = device(&db, a.id).await;
        assert!(db.revoke_session(s.id).await.unwrap());
        let (next, _) = device(&db, a.id).await;
        assert!(next.id > s.id, "{} reused", s.id);
        assert!(db.delete_account(a.id).await.unwrap());
        let b = account(&db, "bo@example.com", 2).await;
        assert!(b.id > a.id, "{} reused", a.id);
    }

    #[test]
    fn a_session_is_real_or_a_decoy() {
        let db = Db::in_memory().unwrap();
        let conn = db.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO accounts (email, password_hash, client_id, key_format, created_ms)
             VALUES ('a@b', 'h', 'c', 2, 0)",
            [],
        )
        .unwrap();
        let insert = |account: &str, decoy: &str, kind: &str, hash: &str| {
            conn.execute(
                &format!(
                    "INSERT INTO sessions (account_id, decoy_client_id, token_hash, kind, name,
                         scopes, created_ms, last_used_ms)
                     VALUES ({account}, {decoy}, '{hash}', '{kind}', 'n', 'sync', 0, 0)"
                ),
                [],
            )
        };
        assert!(insert("NULL", "'d'", "decoy", "h1").is_ok());
        assert!(insert("1", "NULL", "device", "h2").is_ok());
        assert!(insert("1", "'d'", "device", "h3").is_err());
        assert!(insert("NULL", "NULL", "decoy", "h4").is_err());
        assert!(insert("1", "NULL", "other", "h5").is_err());
    }

    #[tokio::test]
    async fn revoking_deletes_sessions() {
        let db = Db::in_memory().unwrap();
        let a = account(&db, "ana@example.com", 1).await;
        let b = account(&db, "bo@example.com", 2).await;
        let mut ids = Vec::new();
        let mut tokens = Vec::new();
        for _ in 0..4 {
            let (s, t) = device(&db, a.id).await;
            ids.push(s.id);
            tokens.push(t);
        }
        let (other, other_token) = device(&db, b.id).await;

        assert!(db.revoke_session(ids[0]).await.unwrap());
        assert!(!db.revoke_session(ids[0]).await.unwrap());
        assert_eq!(db.session_by_token(&tokens[0], NOW).await.unwrap(), None);

        // Only the account's own listed sessions, never `except`.
        let n = db
            .revoke_listed(a.id, &[ids[1], ids[2], other.id], ids[2])
            .await
            .unwrap();
        assert_eq!(n, 1);
        let left: Vec<i64> = db
            .sessions(a.id)
            .await
            .unwrap()
            .iter()
            .map(|s| s.id)
            .collect();
        assert_eq!(left, vec![ids[2], ids[3]]);

        // A reset revokes them all, and only this account's. It needs a live
        // reset link.
        let link = |purpose| db.create_email_token(a.id, purpose, NOW + MIN, NOW);
        let (_, verify) = link(EmailPurpose::Verify).await.unwrap();
        let (_, reset) = link(EmailPurpose::Reset).await.unwrap();
        for (token, now) in [(&verify, NOW), (&reset, NOW + MIN)] {
            assert_eq!(
                db.email_token_account(token, EmailPurpose::Reset, now)
                    .await
                    .unwrap(),
                None
            );
            assert!(!db.reset_password(token, "new", now).await.unwrap());
        }
        assert_eq!(db.sessions(a.id).await.unwrap().len(), 2);
        assert_eq!(
            db.email_token_account(&reset, EmailPurpose::Reset, NOW)
                .await
                .unwrap(),
            Some(a.id)
        );
        assert!(db.reset_password(&reset, "new", NOW).await.unwrap());
        assert!(!db.reset_password(&reset, "newer", NOW).await.unwrap());
        assert!(db.sessions(a.id).await.unwrap().is_empty());
        assert!(
            db.session_by_token(&other_token, NOW)
                .await
                .unwrap()
                .is_some()
        );
    }

    #[tokio::test]
    async fn single_use_records_are_taken_once() {
        let db = Db::in_memory().unwrap();
        let a = account(&db, "ana@example.com", 1).await;

        // An invite signs up one account, before it expires.
        let signup = |code: String, email: &'static str, n: u128, now_ms: i64| {
            let db = db.clone();
            async move {
                db.create_account_with_invite(&code, email, "$argon2id$fake", client(n), now_ms)
                    .await
            }
        };
        let (inv, code) = db.create_invite(None, NOW + MIN, NOW).await.unwrap();
        assert_eq!(inv.created_by, None);
        signup(code.clone(), "inv1@example.com", 101, NOW)
            .await
            .unwrap();
        assert!(matches!(
            signup(code, "inv2@example.com", 102, NOW).await,
            Err(DbError::InviteInvalid)
        ));
        let (_, code) = db.create_invite(Some(a.id), NOW + MIN, NOW).await.unwrap();
        assert!(matches!(
            signup(code, "inv3@example.com", 103, NOW + MIN).await,
            Err(DbError::InviteInvalid)
        ));
        assert!(matches!(
            signup(new_token(), "inv4@example.com", 104, NOW).await,
            Err(DbError::InviteInvalid)
        ));

        let (et, token) = db
            .create_email_token(a.id, EmailPurpose::Reset, NOW + MIN, NOW)
            .await
            .unwrap();
        // The purpose must match.
        assert_eq!(
            db.take_email_token(&token, EmailPurpose::Verify, NOW)
                .await
                .unwrap(),
            None
        );
        assert_eq!(
            db.take_email_token(&token, EmailPurpose::Reset, NOW)
                .await
                .unwrap(),
            Some(et)
        );
        assert_eq!(
            db.take_email_token(&token, EmailPurpose::Reset, NOW)
                .await
                .unwrap(),
            None
        );
        let (_, token) = db
            .create_email_token(a.id, EmailPurpose::Verify, NOW + MIN, NOW)
            .await
            .unwrap();
        assert_eq!(
            db.take_email_token(&token, EmailPurpose::Verify, NOW + MIN)
                .await
                .unwrap(),
            None
        );
    }

    #[tokio::test]
    async fn a_second_rotation_replaces_the_first() {
        let db = Db::in_memory().unwrap();
        let a = account(&db, "ana@example.com", 1).await;
        let (s, _) = device(&db, a.id).await;
        assert_eq!(db.rotation(a.id).await.unwrap(), None);
        assert_eq!(
            db.begin_rotation(a.id, client(10), s.id, NOW)
                .await
                .unwrap(),
            None
        );
        assert_eq!(
            db.rotation(a.id).await.unwrap(),
            Some(Rotation {
                account_id: a.id,
                pending_client_id: client(10),
                session_id: s.id,
                started_ms: NOW,
            })
        );
        assert_eq!(
            db.begin_rotation(a.id, client(11), s.id, NOW + 1)
                .await
                .unwrap(),
            Some(client(10))
        );
        assert_eq!(
            db.rotation(a.id)
                .await
                .unwrap()
                .map(|r| r.pending_client_id),
            Some(client(11))
        );
        assert_eq!(db.rotation_by_pending(client(10)).await.unwrap(), None);
        assert_eq!(
            db.rotation_by_pending(client(11)).await.unwrap(),
            db.rotation(a.id).await.unwrap()
        );
        assert!(db.delete_rotation(a.id).await.unwrap());
        assert_eq!(db.rotation_by_pending(client(11)).await.unwrap(), None);
        assert!(!db.delete_rotation(a.id).await.unwrap());
        assert_eq!(db.rotation(a.id).await.unwrap(), None);
    }

    #[tokio::test]
    async fn committing_a_rotation_switches_the_account_and_revokes_the_rest() {
        let db = Db::in_memory().unwrap();
        let a = account(&db, "ana@example.com", 1).await;
        let b = account(&db, "bo@example.com", 2).await;
        let (rotating, _) = device(&db, a.id).await;
        let (other, _) = device(&db, a.id).await;
        let (b_session, _) = device(&db, b.id).await;
        db.begin_rotation(a.id, client(10), rotating.id, NOW)
            .await
            .unwrap();

        // Only the session that began it.
        assert_eq!(db.commit_rotation(a.id, other.id, NOW).await.unwrap(), None);
        assert_eq!(
            db.commit_rotation(b.id, b_session.id, NOW).await.unwrap(),
            None
        );
        assert!(db.pending_purges().await.unwrap().is_empty());
        assert_eq!(
            db.commit_rotation(a.id, rotating.id, NOW).await.unwrap(),
            Some((client(1), client(10)))
        );
        assert_eq!(db.pending_purges().await.unwrap(), [client(1)]);
        let after = db.account_by_id(a.id).await.unwrap().unwrap();
        assert_eq!((after.client_id, after.key_format), (client(10), 2));
        assert_eq!(db.rotation(a.id).await.unwrap(), None);
        let ids = |s: Vec<Session>| s.into_iter().map(|s| s.id).collect::<Vec<_>>();
        assert_eq!(ids(db.sessions(a.id).await.unwrap()), [rotating.id]);
        assert_eq!(ids(db.sessions(b.id).await.unwrap()), [b_session.id]);
        assert_eq!(
            db.account_by_id(b.id).await.unwrap().unwrap().client_id,
            client(2)
        );
        // Done once.
        assert_eq!(
            db.commit_rotation(a.id, rotating.id, NOW).await.unwrap(),
            None
        );
    }

    #[tokio::test]
    async fn commit_refuses_a_revoked_rotating_session() {
        let db = Db::in_memory().unwrap();
        let a = account(&db, "ana@example.com", 1).await;
        let (rotating, _) = device(&db, a.id).await;
        db.begin_rotation(a.id, client(10), rotating.id, NOW)
            .await
            .unwrap();
        db.revoke_session(rotating.id).await.unwrap();
        assert_eq!(
            db.commit_rotation(a.id, rotating.id, NOW).await.unwrap(),
            None
        );
        let after = db.account_by_id(a.id).await.unwrap().unwrap();
        assert_eq!(after.client_id, client(1));
        assert!(db.rotation(a.id).await.unwrap().is_some());
    }

    #[tokio::test]
    async fn deleting_an_account_cascades() {
        let db = Db::in_memory().unwrap();
        let a = account(&db, "ana@example.com", 1).await;
        let b = account(&db, "bo@example.com", 2).await;
        let (s, token) = device(&db, a.id).await;
        let (_, kept) = device(&db, b.id).await;
        db.create_invite(Some(a.id), NOW + MIN, NOW).await.unwrap();
        db.create_email_token(a.id, EmailPurpose::Verify, NOW + MIN, NOW)
            .await
            .unwrap();
        pairing(&db, a.id, s.id).await;
        db.begin_rotation(a.id, client(10), s.id, NOW)
            .await
            .unwrap();
        let free = FreeSignup {
            promotion: "promo_1".into(),
            consent: "I agree.".into(),
            agreed_ms: NOW,
        };
        db.add_free_signup(a.id, free).await.unwrap();

        assert!(db.delete_account(a.id).await.unwrap());
        assert!(!db.delete_account(a.id).await.unwrap());
        assert_eq!(db.account_by_id(a.id).await.unwrap(), None);
        assert_eq!(db.session_by_token(&token, NOW).await.unwrap(), None);
        assert_eq!(db.rotation(a.id).await.unwrap(), None);
        let conn = db.conn.clone();
        let counts: Vec<i64> = tokio::task::spawn_blocking(move || {
            let conn = conn.lock().unwrap();
            [
                "sessions",
                "invites",
                "email_tokens",
                "pairings",
                "rotations",
                "free_signups",
            ]
            .iter()
            .map(|t| {
                conn.query_row(&format!("SELECT COUNT(*) FROM {t}"), [], |r| r.get(0))
                    .unwrap()
            })
            .collect()
        })
        .await
        .unwrap();
        // Bo's device session is all that's left.
        assert_eq!(counts, vec![1, 0, 0, 0, 0, 0]);
        assert!(db.session_by_token(&kept, NOW).await.unwrap().is_some());
        // The address is free again.
        account(&db, "ana@example.com", 3).await;
    }

    #[tokio::test]
    async fn reopening_keeps_the_data_and_the_schema_version() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("velvet-server.sqlite3");
        // A first start that stopped early leaves only an empty version table.
        Connection::open(&path)
            .unwrap()
            .execute("CREATE TABLE schema_version (version INTEGER NOT NULL)", [])
            .unwrap();
        let db = Db::open(&path).unwrap();
        account(&db, "ana@example.com", 1).await;
        drop(db);
        let db = Db::open(&path).unwrap();
        assert!(
            db.account_by_email("ana@example.com")
                .await
                .unwrap()
                .is_some()
        );
        let conn = db.conn.clone();
        let version: i64 = tokio::task::spawn_blocking(move || {
            let conn = conn.lock().unwrap();
            conn.query_row("SELECT version FROM schema_version", [], |r| r.get(0))
                .unwrap()
        })
        .await
        .unwrap();
        assert_eq!(version, SCHEMA_VERSION);
    }

    #[tokio::test]
    async fn account_debug_hides_the_password_hash() {
        let db = Db::in_memory().unwrap();
        let a = account(&db, "ana@example.com", 1).await;
        let shown = format!("{a:?}");
        assert!(!shown.contains("$argon2id$fake"), "{shown}");
        assert!(shown.contains("password_hash: \"<redacted>\""), "{shown}");
        assert!(shown.contains("ana@example.com"), "{shown}");
    }

    #[tokio::test]
    async fn vapid_key_is_created_once() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("velvet-server.sqlite3");
        let db = Db::open(&path).unwrap();
        let first = db.vapid_key().unwrap();
        assert_eq!(db.vapid_key().unwrap(), first);
        crate::webpush::VapidKey::from_pkcs8(&first).expect("a usable key");
        drop(db);
        let db = Db::open(&path).unwrap();
        assert_eq!(db.vapid_key().unwrap(), first);
    }

    #[tokio::test]
    async fn new_accounts_get_a_uid() {
        let db = Db::in_memory().unwrap();
        let a = account(&db, "ana@example.com", 1).await;
        let b = account(&db, "bo@example.com", 2).await;
        assert_ne!(a.uid, b.uid);
        assert_ne!(a.uid, a.client_id);
        let again = db.account_by_id(a.id).await.unwrap().unwrap();
        assert_eq!(again.uid, a.uid);
    }

    #[test]
    fn older_schemas_are_refused_and_left_unchanged() {
        // 0: tables, but no version.
        for version in 0..OLDEST_VERSION {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("velvet-server.sqlite3");
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE accounts (id INTEGER PRIMARY KEY, email TEXT NOT NULL);
                 INSERT INTO accounts VALUES (1, 'ana@example.com');",
            )
            .unwrap();
            if version > 0 {
                conn.execute_batch(&format!(
                    "CREATE TABLE schema_version (version INTEGER NOT NULL);
                     INSERT INTO schema_version (version) VALUES ({version});"
                ))
                .unwrap();
            }
            drop(conn);
            let before = std::fs::read(&path).unwrap();
            let err = Db::open(&path).err().expect("refused");
            assert_eq!(
                err.to_string(),
                "this database is from a release before 0.7.0; start 0.14.0 once, then this version"
            );
            assert!(std::fs::read(&path).unwrap() == before, "version {version}");
        }
    }

    #[tokio::test]
    async fn a_version_5_database_is_brought_up_to_date() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("velvet-server.sqlite3");
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch(SCHEMA).unwrap();
        conn.execute_batch(
            "CREATE TABLE schema_version (version INTEGER NOT NULL);
             INSERT INTO schema_version (version) VALUES (5);
             INSERT INTO accounts (email, email_verified, password_hash, client_id, key_format,
                 created_ms, uid)
             VALUES ('ana@example.com', 1, 'x', '00000000-0000-0000-0000-000000000001', 2, 7,
                 '00000000-0000-0000-0000-000000000002');
             INSERT INTO sessions (account_id, token_hash, kind, name, scopes, created_ms,
                 last_used_ms)
             VALUES (1, 'h', 'device', 'phone', 'sync', 7, 7);",
        )
        .unwrap();
        drop(conn);
        // The second time there is nothing left to do.
        for _ in 0..2 {
            let db = Db::open(&path).unwrap();
            let a = db.account_by_email("ana@example.com").await.unwrap();
            let a = a.expect("kept");
            assert!(a.email_verified);
            assert_eq!((a.id, a.client_id, a.created_ms), (1, client(1), 7));
            assert_eq!(a.billing, Billing::default());
            assert_eq!(db.sessions(1).await.unwrap().len(), 1);
        }
        // The same tables as a new database.
        let schema = |path: &Path| -> Vec<String> {
            let conn = Connection::open(path).unwrap();
            let mut stmt = conn
                .prepare("SELECT sql FROM sqlite_master WHERE sql IS NOT NULL ORDER BY name")
                .unwrap();
            let rows = stmt.query_map([], |r| r.get(0)).unwrap();
            rows.collect::<rusqlite::Result<_>>().unwrap()
        };
        let fresh = dir.path().join("fresh.sqlite3");
        Db::open(&fresh).unwrap();
        assert_eq!(schema(&path), schema(&fresh));
    }

    #[test]
    fn a_newer_schema_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("velvet-server.sqlite3");
        Db::open(&path).unwrap();
        Connection::open(&path)
            .unwrap()
            .execute("UPDATE schema_version SET version = 99", [])
            .unwrap();
        let err = Db::open(&path).err().expect("refused");
        assert!(err.to_string().contains("99"), "{err}");
    }
}
