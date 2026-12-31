//! Signing in (`velvet login`), syncing through the session, signing out.
//!
//! Secrets never reach a message: the session token stays in
//! `session.token` (or `VELVET_TOKEN`), the key in `encryption.key` (or
//! `VELVET_KEY`), and every sync error the core returns is already redacted.

use crate::files::{
    self, AccountFile, LastAccount, read_last_account, read_last_client, read_server,
    write_last_account, write_last_client,
};
use crate::{host_of, print_json, prompt, taskrc};
use anyhow::{Result, anyhow, bail};
use chrono::Utc;
use std::path::{Path, PathBuf};
use uuid::Uuid;
use velvet_core::VelvetError;
use velvet_core::account::{
    AccountApi, EXPIRY_DATE_FORMAT, ReqwestHttp, SessionInfo, SignedIn, TokenExpiry,
};
use velvet_core::engine::{Engine, EngineConfig, is_choose_join};
use velvet_core::join::JoinMode;
use velvet_core::key::{EncryptionKey, KeyFormat, parse_key};
use velvet_core::link_device::{Joiner, LinkState, Linker, POLL};
use velvet_core::linking::{LinkCode, Linked};
use velvet_core::min_app;
use velvet_core::pairing::SCHEME;
use velvet_core::problem::{SyncProblem, why_sync_failed};
use velvet_core::repair::{Need, Repair};
use velvet_core::rotation::{self, Committed, PendingOutcome, pending_outcome};
use velvet_core::subscription;
use velvet_core::sync::{
    KeyCheck, ServerProbe, ServerUrl, Session, SyncConfig, SyncOutcome, check_key,
    check_moved_session, probe, redact, session_url,
};
use velvet_core::taskwarrior::{self, TOKEN_NAME};

const SAVE_THESE: &str =
    "Save these in your password manager. Without them, nobody can recover your tasks.";
const CONFIRM_OR_PASSWORD: &str =
    "Couldn't sign in. Check your password, or confirm your email first.";
const SIGNED_OUT: &str = "Signed out. Sign in again to keep syncing. Run `velvet login`.";
const NO_ACCOUNT_READ: &str = "set VELVET_CLIENT_ID, or give the token the account:read scope";
fn api(server: &ServerUrl) -> Result<AccountApi<ReqwestHttp>> {
    Ok(AccountApi::new(server.clone(), ReqwestHttp::new()?))
}

/// `velvet CLI on <computer name>`, at most 100 characters.
pub fn default_device_name() -> String {
    let host = ["COMPUTERNAME", "HOSTNAME"]
        .iter()
        .filter_map(|v| std::env::var(v).ok())
        .map(|s| s.trim().to_string())
        .find(|s| !s.is_empty())
        .unwrap_or_else(|| "this computer".to_string());
    format!("velvet CLI on {host}").chars().take(100).collect()
}

/// What a wrong-credentials answer says: the spec's sentence when the
/// server requires confirmed addresses (an unconfirmed one can't sign in
/// either), else the server's own message.
pub fn wrong_credentials_text(email_confirmation: bool, server_message: &str) -> String {
    if email_confirmation {
        CONFIRM_OR_PASSWORD.to_string()
    } else {
        server_message.to_string()
    }
}

/// "N changes from this device were added after the key change."
pub fn changes_added(n: usize) -> String {
    if n == 1 {
        "1 change from this device was added after the key change.".to_string()
    } else {
        format!("{n} changes from this device were added after the key change.")
    }
}

/// "N changes from this device weren't added": a rejoin's other count.
pub fn changes_left_out(n: usize) -> String {
    if n == 1 {
        "1 change from this device wasn't added: the account has a newer version, or deleted it."
            .to_string()
    } else {
        format!(
            "{n} changes from this device weren't added: the account has newer versions, or deleted them."
        )
    }
}

/// What a rejoin did with this device's changes: added, and left out.
#[derive(Debug, Clone, Copy, Default)]
struct Replayed {
    applied: usize,
    left_out: usize,
}

impl Replayed {
    fn print(self) {
        if self.applied > 0 {
            println!("{}", changes_added(self.applied));
        }
        if self.left_out > 0 {
            println!("{}", changes_left_out(self.left_out));
        }
    }
}

impl From<&SyncOutcome> for Replayed {
    fn from(o: &SyncOutcome) -> Self {
        Replayed {
            applied: o.put_back,
            left_out: o.left_out,
        }
    }
}

/// [`Engine::rejoin`], with what it did with this device's changes.
async fn rejoin(
    engine: &Engine,
    cfg: SyncConfig,
) -> velvet_core::Result<(SyncOutcome, Option<Replayed>)> {
    let out = engine.rejoin(cfg).await?;
    let did = Replayed::from(&out);
    Ok((out, Some(did)))
}

/// How `velvet login` treats this device's tasks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoginMode {
    Upload,
    Join(JoinMode),
}

/// The answer to the cross-account question, given as a flag.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocalTasks {
    /// `--add-local-tasks`: add this device's tasks to the account.
    Add,
    /// `--remove-local-tasks`: remove them from this device first.
    Remove,
}

pub struct LoginArgs {
    pub server: Option<String>,
    pub email: Option<String>,
    pub key_stdin: bool,
    pub device_name: Option<String>,
    pub mode: Option<LoginMode>,
    /// The key, already known (another device sent it).
    pub key: Option<String>,
    /// Signed in with a setup code (`velvet join`), which works once.
    pub paired: bool,
    /// The cross-account question's answer, when given as a flag.
    pub local: Option<LocalTasks>,
}

/// Whether to ask what happens to this device's tasks before signing in to
/// another account. The rule Tasks 7 and 8 port: ask when the device has a
/// local task or list, it stored a previous account (`last_uid`, or on a
/// device upgraded from 0.5 its `last_client`), and the new account differs:
/// its `uid` differs from `last_uid`, or, when either uid is unknown, its
/// `client_id` differs from `last_client`, unless `same_email_and_server`
/// (the stored account's email, ignoring case, and server are the ones being
/// signed in to: a key replacement on another device changed the client id,
/// not the account). A device that never synced never asks.
pub fn asks_about_other_account(
    has_local: bool,
    last_uid: Option<Uuid>,
    last_client: Option<Uuid>,
    uid: Option<Uuid>,
    client_id: Uuid,
    same_email_and_server: bool,
) -> bool {
    if !has_local {
        return false;
    }
    match (last_uid, uid) {
        (Some(l), Some(u)) => l != u,
        // A 0.5 server sends no uid, and a device upgraded from 0.5 stored
        // none: only the client id can tell. A key replacement changes it
        // within one account, so a missing uid alone never asks, nor does
        // the same email on the same server.
        _ => !same_email_and_server && last_client.is_some_and(|l| l != client_id),
    }
}

const OTHER_ACCOUNT_TITLE: &str = "This device has tasks from another account";

/// Whether this replica holds a task or list.
fn has_local_data(engine: &Engine) -> bool {
    let idx = engine.snapshot();
    idx.tasks
        .values()
        .any(|t| t.status != velvet_core::TaskStatus::Deleted)
        || idx.lists.values().any(|l| !l.deleted)
}

/// The cross-account question, before anything changes: the answer (a flag,
/// else asked on a terminal), or `None` when it isn't asked. Cancelling, or no
/// terminal and no flag, is an error.
fn other_account_answer(
    engine: &Engine,
    dir: &Path,
    args: &LoginArgs,
    server: &ServerUrl,
    email: &str,
    signed: &SignedIn,
) -> Result<Option<LocalTasks>> {
    let last_account = read_last_account(dir);
    let last_uid = last_account.as_ref().and_then(|a| a.uid);
    let same_email_and_server = last_account
        .as_ref()
        .is_some_and(|a| a.email.trim().eq_ignore_ascii_case(email.trim()))
        && read_server(dir).is_some_and(|s| s.url == *server);
    if !asks_about_other_account(
        has_local_data(engine),
        last_uid,
        read_last_client(dir),
        signed.uid,
        signed.client_id,
        same_email_and_server,
    ) {
        return Ok(None);
    }
    if let Some(l) = args.local {
        return Ok(Some(l));
    }
    let discard = matches!(args.mode, Some(LoginMode::Join(JoinMode::KeepRemote)));
    let other = last_account
        .map(|a| a.email)
        .or_else(|| files::read_account(dir).map(|a| a.email))
        .unwrap_or_else(|| "another account".to_string());
    let body = format!(
        "The tasks on this device last synced with {other}. What should happen to them before you sign in to {email}?"
    );
    if !prompt::stdin_is_terminal() {
        let rerun = if args.paired {
            "Make a new setup code (this one is used up) and run `velvet join <code>`"
        } else {
            "Rerun `velvet login`"
        };
        bail!(
            "{OTHER_ACCOUNT_TITLE}. {body} {rerun} with --add-local-tasks (add them to {email}) or --remove-local-tasks (remove them from this device)."
        );
    }
    eprintln!("{OTHER_ACCOUNT_TITLE}");
    eprintln!("{body}");
    eprintln!("1. Add them to {email}");
    eprintln!("2. Remove them from this device (changes that never synced are lost)");
    eprintln!("3. Cancel");
    match prompt::line("Choose 1, 2 or 3 [3]: ")?.as_str() {
        "1" if discard => bail!("--keep-server discards this device's tasks. Nothing was changed."),
        "1" => Ok(Some(LocalTasks::Add)),
        "2" => Ok(Some(LocalTasks::Remove)),
        _ => bail!("Cancelled. Nothing was changed."),
    }
}

/// The server for `velvet login` without `--server`: the saved one.
fn saved_server(dir: &Path) -> Option<ServerUrl> {
    read_server(dir)
        .map(|s| s.url)
        .or_else(|| files::read_account(dir).and_then(|a| ServerUrl::parse(&a.server).ok()))
}

/// The error for a failed `login` call.
async fn login_error(api: &AccountApi<ReqwestHttp>, e: VelvetError) -> anyhow::Error {
    match e {
        VelvetError::Account { code, message, .. } if code == "wrong_credentials" => {
            let confirm = api.info().await.is_ok_and(|i| i.email_confirmation);
            anyhow!(wrong_credentials_text(confirm, &message))
        }
        VelvetError::Account { code, .. } if code.starts_with("http_") => {
            anyhow!("That address isn't a Velvet server.")
        }
        VelvetError::SyncUnreachable(_) => anyhow!("Couldn't reach that address."),
        e => e.into(),
    }
}

pub async fn login(engine: &Engine, dir: &Path, json: bool, args: LoginArgs) -> Result<()> {
    let server = match &args.server {
        Some(s) => ServerUrl::parse(s)?,
        None => saved_server(dir)
            .ok_or_else(|| anyhow!("no server set: run `velvet login --server <url>`"))?,
    };
    if args.key_stdin {
        // The key comes on stdin, so nothing else may: the password is read
        // from the terminal (stdin only when there is none, its first line).
        if prompt::stdin_is_terminal() {
            bail!(
                "--key-stdin reads the key from piped stdin. Without a pipe, leave it out and type the key at the hidden prompt."
            );
        }
        if args.email.is_none() {
            bail!("--key-stdin needs --email.");
        }
    }
    let email = match &args.email {
        Some(e) => e.trim().to_string(),
        None => prompt::line("Email: ")?,
    };
    let password = if args.key_stdin {
        match prompt::tty_secret("Password: ")? {
            Some(p) => p,
            None => prompt::stdin_secret("Password: ")?,
        }
    } else {
        prompt::secret("Password: ")?
    };
    let device = args.device_name.clone().unwrap_or_else(default_device_name);
    let api = api(&server)?;
    min_app::supported(&api).await?;
    let mut signed = api.login(&email, &password, &device, None).await;
    if let Err(VelvetError::Account { code, .. }) = &signed
        && code == "second_step_required"
    {
        // Passkeys work on the web only.
        eprintln!(
            "Only have a passkey? Use `velvet join` with a setup code from a signed-in device (Settings, Set up another device)."
        );
        let label = "Code from your authenticator app, or a recovery code: ";
        let code = if args.key_stdin {
            match prompt::tty_secret(label)? {
                Some(c) => c,
                None => prompt::stdin_secret(label)?,
            }
        } else {
            prompt::line(label)?
        };
        signed = api.login(&email, &password, &device, Some(&code)).await;
    }
    let signed = match signed {
        Ok(s) => s,
        Err(e) => return Err(login_error(&api, e).await),
    };
    let password = Some(password.as_str());
    complete(
        engine, dir, json, &args, &server, &email, password, signed, &api,
    )
    .await
}

/// The rest of a sign-in (login or pairing) with the new session `signed`.
/// On failure nothing is saved and the session is revoked.
#[allow(clippy::too_many_arguments)]
async fn complete(
    engine: &Engine,
    dir: &Path,
    json: bool,
    args: &LoginArgs,
    server: &ServerUrl,
    email: &str,
    password: Option<&str>,
    signed: SignedIn,
    api: &AccountApi<ReqwestHttp>,
) -> Result<()> {
    let session = signed.session.clone();
    match signed_in(engine, dir, json, args, server, email, password, signed).await {
        Ok(()) => Ok(()),
        Err(e) => {
            // Nothing was saved: don't leave the new session behind.
            let _ = api.logout(&session).await;
            Err(e)
        }
    }
}

/// Where the key for a sign-in came from.
enum KeySource {
    /// Given (env, prompt) or already on this device.
    Given,
    /// Generated for an account with no data: its words are shown.
    Generated,
}

/// The key for `signed`'s account: a preset one, `VELVET_KEY` or a saved key
/// of the same client id, else the prompt.
fn pick_key(
    dir: &Path,
    args: &LoginArgs,
    server: &ServerUrl,
    email: &str,
    signed: &SignedIn,
) -> Result<(EncryptionKey, KeySource)> {
    let for_account = |text: &str| -> Result<EncryptionKey> {
        let parsed = parse_key(text).map_err(|e| {
            // A setup code pasted where the key goes: the core says so,
            // the CLI says what to run.
            let pair = text
                .trim()
                .get(..SCHEME.len())
                .is_some_and(|p| p.eq_ignore_ascii_case(SCHEME));
            if pair {
                anyhow!("{e}. Run `velvet join <code>` instead.")
            } else {
                e.into()
            }
        })?;
        Ok(parsed.key)
    };
    if let Some(k) = &args.key {
        return Ok((for_account(k)?, KeySource::Given));
    }
    // A `velvet key rotate` whose commit went through unnoticed.
    if let Ok(Some(p)) = files::read_pending_key(dir)
        && p.client_id == signed.client_id
    {
        return Ok((p.key, KeySource::Given));
    }
    if let Some(k) = env("VELVET_KEY") {
        return Ok((for_account(&k)?, KeySource::Given));
    }
    let account = files::read_account(dir);
    if account
        .as_ref()
        .is_some_and(|a| a.client_id == signed.client_id)
        && let Some(key) = files::read_encryption_key(dir)?
    {
        return Ok((key, KeySource::Given));
    }
    if account.is_some_and(|a| a.client_id != signed.client_id && same_account(&a, server, email)) {
        // Another device's new key, or an older one if a restored server was
        // put back by a device that has that.
        eprintln!("This account now uses a different encryption key. A signed-in device shows it.");
    }
    let label = "Encryption key (24 words or the key; empty for a new account): ";
    let answer = if args.key_stdin {
        prompt::stdin_secret(label)?
    } else {
        prompt::secret(label)?
    };
    if answer.trim().is_empty() {
        return Ok((EncryptionKey::generate(), KeySource::Generated));
    }
    Ok((for_account(&answer)?, KeySource::Given))
}

/// This device's own key, when it opens the account though the server has it
/// under another client id: the server was restored from a backup to before the
/// key was replaced. Then `password` puts the account back under this key
/// ([`rotation::put_back`]), and `signed` gets its new client id; or another
/// device did that already.
async fn key_after_a_restore(
    engine: &Engine,
    dir: &Path,
    server: &ServerUrl,
    email: &str,
    password: Option<&str>,
    signed: &mut SignedIn,
) -> Result<Option<EncryptionKey>> {
    let account = files::read_account(dir).filter(|a| same_account(a, server, email));
    let Some(account) = account.filter(|a| a.client_id != signed.client_id) else {
        return Ok(None);
    };
    let Some(key) = files::read_encryption_key(dir)? else {
        return Ok(None);
    };
    let (session, format) = (&signed.session, signed.key_format);
    let cfg = SyncConfig::session(server, session, signed.client_id, &key, format, false);
    if let Some(password) = password
        && read_last_client(dir) == Some(account.client_id)
        && engine
            .knows_account(signed.client_id, Some(account.client_id))
            .await?
    {
        let api = api(server)?;
        let ours = account.client_id;
        let done = rotation::put_back(engine, &api, session, password, &cfg, ours).await?;
        (signed.client_id, signed.key_format) = done;
        eprintln!("Your server was restored to before you changed your key. Your tasks are back.");
        return Ok(Some(key));
    }
    Ok(matches!(check_key(&cfg).await, Ok(KeyCheck::Unlocks)).then_some(key))
}

#[allow(clippy::too_many_arguments)]
async fn signed_in(
    engine: &Engine,
    dir: &Path,
    json: bool,
    args: &LoginArgs,
    server: &ServerUrl,
    email: &str,
    password: Option<&str>,
    mut signed: SignedIn,
) -> Result<()> {
    let local = other_account_answer(engine, dir, args, server, email, &signed)?;
    let same = match args.mode.is_none() && args.key.is_none() && env("VELVET_KEY").is_none() {
        true => key_after_a_restore(engine, dir, server, email, password, &mut signed).await?,
        false => None,
    };
    let client_id = signed.client_id;
    let (key, source) = match same {
        Some(key) => (key, KeySource::Given),
        None => pick_key(dir, args, server, email, &signed)?,
    };
    let known = engine
        .knows_account(client_id, read_last_client(dir))
        .await?;
    let cfg = SyncConfig::session(
        server,
        &signed.session,
        client_id,
        &key,
        signed.key_format,
        false,
    );
    let generated = matches!(source, KeySource::Generated);
    let found = match check_key(&cfg).await {
        Ok(KeyCheck::NoData) => KeyCheck::NoData,
        // An empty answer makes a key only for an account with no data.
        Ok(KeyCheck::Unlocks) | Err(VelvetError::WrongKey) if generated => {
            bail!("This account already has tasks: enter its 24 words or its key.")
        }
        Ok(found) => found,
        Err(e @ (VelvetError::SyncRejected(_) | VelvetError::NotSubscribed)) => {
            return Err(rejected_why(engine, server, &signed.session, client_id, e).await);
        }
        Err(e) => return Err(e.into()),
    };
    let words = generated.then(|| key.to_words());
    if let Some(w) = &words
        && !json
    {
        println!("{SAVE_THESE}");
        println!();
        println!("{w}");
        println!();
    }

    // Chosen above, applied only now that the key is known to be right.
    let removed = local == Some(LocalTasks::Remove);
    // A cleared replica has no earlier account to rejoin or compare with.
    let last = if removed { None } else { read_last_client(dir) };
    let account = files::read_account(dir);
    let here = server.as_str();
    let mismatch = || {
        anyhow!(
            "This server's tasks don't match this device's. Run `velvet login --server {here} --rejoin` (keeps this device's changes) or `velvet login --server {here} --keep-server`."
        )
    };
    // A rejoin refused because the account holds other tasks: the other
    // choices, with no rejoin to recommend.
    let other_tasks = || anyhow!(other_tasks_question(args.paired));
    let explain = |e: VelvetError| match e {
        e if velvet_core::join::is_other_tasks(&e) => other_tasks(),
        VelvetError::HistoryMismatch(_) => mismatch(),
        e => e.into(),
    };
    if removed {
        engine.clear().await?;
    }
    // A sign-in after another device replaced the key: same account, new id.
    let rotated = !removed
        && account
            .as_ref()
            .is_some_and(|a| a.client_id != client_id && same_account(a, server, email));
    let mut replayed = None;
    let outcome = match args.mode {
        Some(LoginMode::Upload) => {
            let url = session_url(server, &signed.session);
            match engine.upload_to_server(cfg).await {
                Err(VelvetError::InvalidInput(_))
                    if probe(&url, client_id).await == Ok(ServerProbe::HasData) =>
                {
                    bail!(
                        "This server already has your account's tasks: run `velvet login` without `--upload`."
                    )
                }
                out => out.map_err(explain)?,
            }
        }
        Some(LoginMode::Join(JoinMode::Rejoin)) => {
            let (out, did) = rejoin(engine, cfg).await.map_err(explain)?;
            replayed = did;
            out
        }
        Some(LoginMode::Join(mode)) => engine.join(cfg, last, Some(mode)).await.map_err(explain)?,
        None if last == Some(client_id) || (known && !removed) => {
            // This replica synced this account before: what the server lost
            // since, it puts back.
            engine.join(cfg, last, None).await.map_err(explain)?
        }
        // "Add them" says to keep both: nothing more to ask.
        None if local == Some(LocalTasks::Add) => {
            let joined = match engine.join(cfg.clone(), last, None).await {
                Err(e) if is_choose_join(&e) => engine.join(cfg, last, Some(JoinMode::Merge)).await,
                joined => joined,
            };
            joined.map_err(explain)?
        }
        None if rotated => {
            let (out, did) = rejoin(engine, cfg).await.map_err(explain)?;
            replayed = did;
            out
        }
        None => {
            // A device that synced this server under another client id may
            // hold the same tasks under a replaced key: always ask then,
            // even when every task id is already on the server (the join
            // would otherwise go ahead as with another account's). Not for an
            // upload of its own that stopped halfway.
            let here_before = synced_here(dir, server, last);
            let replaced =
                here_before && last.is_some_and(|l| l != client_id) && found == KeyCheck::Unlocks;
            let check = engine.check_join(cfg.clone(), last).await?;
            if check.ask || (replaced && !check.same_account) {
                return Err(anyhow!(if args.paired {
                    join_question_paired(here_before)
                } else {
                    join_question(here_before)
                }));
            }
            engine.join(cfg, last, None).await.map_err(explain)?
        }
    };

    // Saved only now, after the join succeeded; the session last, so a
    // failure before it revokes a session nothing refers to.
    files::write_encryption_key(dir, &key)?;
    files::write_account(
        dir,
        &AccountFile {
            server: server.as_str().to_string(),
            email: email.to_string(),
            client_id,
            key_format: signed.key_format as u8,
        },
    )?;
    write_last_client(dir, client_id);
    write_last_account(
        dir,
        &LastAccount {
            uid: signed.uid,
            email: email.to_string(),
        },
    );
    files::write_session(dir, &signed.session)?;
    // A pending key is settled by the account's client id, unless that is
    // still the old one: then a commit may be in flight, and only an abort
    // makes it final (`velvet sync` or `velvet key rotate --abort`).
    // A pending key of another account (another server or email) is never
    // dropped: it may be the only copy of that account's new key.
    if let Ok(Some(p)) = files::read_pending_key(dir) {
        let outcome = pending_outcome(p.client_id, p.old_client_id, false, Some(client_id));
        let this_account = account
            .as_ref()
            .is_some_and(|a| same_account(a, server, email));
        let done = match outcome {
            PendingOutcome::Keep => Ok(()),
            PendingOutcome::Drop if !this_account => {
                files::set_pending_key_aside(dir).map(|name| {
                    eprintln!(
                        "The new key of a key replacement for another account was kept as {name}."
                    )
                })
            }
            _ => files::remove(dir, files::PENDING_KEY_FILE).map(|_| ()),
        };
        if let Err(e) = done {
            eprintln!("warning: {e}");
        }
    }
    // Signed in from here on: what's left only warns.
    if let Err(e) = files::write_server(dir, server, Some(Utc::now())) {
        eprintln!("warning: {e}");
    }
    if json {
        let mut v = serde_json::json!({
            "email": email,
            "server": server.as_str(),
            "changed": outcome.changed,
            "put_back": if replayed.is_some() { 0 } else { outcome.put_back },
            "applied": replayed.map_or(0, |r| r.applied),
            "left_out": outcome.left_out,
        });
        if let Some(w) = words {
            v["words"] = serde_json::json!(w);
        }
        return print_json(&v);
    }
    print_changes(&outcome, replayed);
    println!("Signed in as {email} on {}.", host_of(server));
    Ok(())
}

/// A non-empty environment variable.
fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.trim().is_empty())
}

/// `VELVET_KEY_FORMAT`, which is optional: 2, the only format, when unset.
fn env_key_format() -> Result<KeyFormat> {
    match env("VELVET_KEY_FORMAT").as_deref().map(str::trim) {
        None | Some("2") => Ok(KeyFormat::Raw),
        Some("1") => {
            bail!(
                "VELVET_KEY_FORMAT 1 is no longer supported (Velvet 0.5); use 2 or leave it unset"
            )
        }
        Some(_) => bail!("VELVET_KEY_FORMAT must be 2"),
    }
}

/// What a session sync needs.
pub struct SessionSync {
    server: ServerUrl,
    session: Session,
    client_id: Uuid,
    format: KeyFormat,
    key: EncryptionKey,
    /// From `VELVET_TOKEN`: nothing about the session is saved or deleted.
    from_env: bool,
    /// When the server was last asked whether it moved.
    checked: Option<chrono::DateTime<Utc>>,
    /// A pending key from `velvet key rotate` was just adopted: the replica
    /// rejoins the new history.
    finish_rotation: bool,
}

/// The session to sync with, if there is one: `VELVET_TOKEN`, else
/// `session.token`. With `VELVET_TOKEN` the server is `VELVET_SERVER` and the
/// account `VELVET_CLIENT_ID` (and `VELVET_KEY_FORMAT`), else the files, else
/// `me`. The key is `VELVET_KEY`, else `encryption.key`.
pub async fn session_sync(dir: &Path) -> Result<Option<SessionSync>> {
    let (session, from_env) = match env("VELVET_TOKEN") {
        Some(t) => (
            Session::new(t.trim().to_string())
                .map_err(|_| anyhow!("VELVET_TOKEN isn't a valid token"))?,
            true,
        ),
        None => match files::read_session(dir)? {
            Some(s) => (s, false),
            None => return Ok(None),
        },
    };
    let setting = read_server(dir);
    let env_server = if from_env { env("VELVET_SERVER") } else { None };
    let (server, checked) = match (env_server, setting) {
        (Some(s), _) => (ServerUrl::parse(s.trim())?, None),
        (None, Some(s)) => (s.url, s.checked),
        (None, None) => match files::read_account(dir) {
            Some(a) => (ServerUrl::parse(&a.server)?, None),
            None => bail!("no server set: set VELVET_SERVER, or run `velvet login --server <url>`"),
        },
    };
    // Before a pending key is settled.
    min_app::supported(&api(&server)?).await?;
    // A `velvet key rotate` that didn't learn its commit's outcome.
    let finish_rotation = !from_env && settle_for_sync(dir, &server, &session).await?;
    let account = files::read_account(dir);
    let from_vars = if from_env {
        match env("VELVET_CLIENT_ID") {
            Some(id) => {
                let id = Uuid::parse_str(id.trim())
                    .map_err(|_| anyhow!("VELVET_CLIENT_ID isn't a client id"))?;
                Some((id, env_key_format()?))
            }
            None => None,
        }
    } else {
        None
    };
    let (client_id, format) = match (from_vars, &account) {
        (Some(v), _) => v,
        (None, Some(a)) => (a.client_id, KeyFormat::from_u8(a.key_format)?),
        (None, None) => match api(&server)?.me(&session).await {
            Ok(me) => (me.client_id, KeyFormat::from_u8(me.key_format)?),
            Err(VelvetError::Account { code, .. }) if code == "missing_scope" => {
                bail!(NO_ACCOUNT_READ)
            }
            Err(VelvetError::SignedOut) => {
                if !from_env {
                    files::remove(dir, files::SESSION_FILE)?;
                }
                bail!(SIGNED_OUT)
            }
            Err(e) => return Err(e.into()),
        },
    };
    let key = match env("VELVET_KEY") {
        Some(k) => parse_key(&k)?.key,
        None => files::read_encryption_key(dir)?.ok_or_else(|| {
            anyhow!("No encryption key on this device. Run `velvet login`, or set VELVET_KEY.")
        })?,
    };
    Ok(Some(SessionSync {
        server,
        session,
        client_id,
        format,
        key,
        from_env,
        checked,
        finish_rotation,
    }))
}

/// `velvet sync --rejoin` or `--keep-server` on a signed-in device (`None`
/// in [`sync`]: an ordinary sync).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncMode {
    Rejoin,
    KeepServer,
}

/// Syncs the session route. First asks whether the server moved, if that
/// was last done over a day ago or the last sync failed.
pub async fn sync(
    engine: &Engine,
    dir: &Path,
    json: bool,
    s: SessionSync,
    mode: Option<SyncMode>,
) -> Result<()> {
    let (outcome, replayed, _) = sync_now(engine, dir, s, mode).await?;
    if json {
        return print_json(&serde_json::json!({
            "changed": outcome.changed,
            "sent": outcome.sent,
            "put_back": if replayed.is_some() { 0 } else { outcome.put_back },
            "applied": replayed.map_or(0, |r| r.applied),
            "left_out": outcome.left_out,
        }));
    }
    print_changes(&outcome, replayed);
    println!("{}", crate::sync_summary(&outcome));
    Ok(())
}

/// [`sync`] without a word about what it did, and what it synced with.
async fn sync_now(
    engine: &Engine,
    dir: &Path,
    mut s: SessionSync,
    mode: Option<SyncMode>,
) -> Result<(SyncOutcome, Option<Replayed>, SyncConfig)> {
    let mode = if s.finish_rotation && mode.is_none() {
        Some(SyncMode::Rejoin)
    } else {
        mode
    };
    let last = read_last_client(dir);
    if mode != Some(SyncMode::KeepServer)
        && let Some(last) = last
        && last != s.client_id
    {
        bail!(
            "This device last synced with another account. Run `velvet login` to choose which tasks to keep."
        );
    }
    let now = Utc::now();
    let due = s
        .checked
        .is_none_or(|t| t > now || now - t > chrono::Duration::days(1));
    if due {
        // An unreachable server answers `None`, so the check is marked done
        // here; a sync that then fails clears the mark again (below).
        // Any error means "couldn't ask": it neither moves nor marks it done.
        if let Ok(found) = check_moved_session(&s.server, &s.session, s.client_id).await {
            if let Some(new) = found {
                eprintln!(
                    "Your server moved to {}. Velvet now syncs there.",
                    host_of(&new)
                );
                s.server = new;
                if !s.from_env
                    && let Some(mut a) = files::read_account(dir)
                {
                    a.server = s.server.as_str().to_string();
                    files::write_account(dir, &a)?;
                }
            }
            s.checked = Some(now);
        }
    }
    if !s.from_env {
        files::write_server(dir, &s.server, s.checked)?;
    }
    let cfg = SyncConfig::session(&s.server, &s.session, s.client_id, &s.key, s.format, false);
    let with = cfg.clone();
    let result = match mode {
        None if last == Some(s.client_id) => {
            let synced = engine.sync_own(cfg).await;
            synced.map(|o| (o, None))
        }
        None => engine.sync(cfg).await.map(|o| (o, None)),
        Some(SyncMode::Rejoin) => rejoin(engine, cfg).await,
        Some(SyncMode::KeepServer) => engine
            .join(cfg, last, Some(JoinMode::KeepRemote))
            .await
            .map(|o| (o, None)),
    };
    let (outcome, replayed) = match result {
        Ok(o) => o,
        Err(e) => {
            if !s.from_env {
                // Ask again next time.
                let _ = files::write_server(dir, &s.server, None);
            }
            return Err(sync_error(engine, dir, &s, e).await);
        }
    };
    write_last_client(dir, s.client_id);
    Ok((outcome, replayed, with))
}

/// Says what was done with this device's changes, by a rejoin or for a server
/// that had lost tasks.
fn print_changes(o: &SyncOutcome, replayed: Option<Replayed>) {
    if let Some(replayed) = replayed {
        return replayed.print();
    }
    if o.left_out > 0 {
        println!("{}", changes_left_out(o.left_out));
    }
    match o.put_back {
        0 => {}
        1 => println!("The server was missing 1 change. This device put it back."),
        n => println!("The server was missing {n} changes. This device put them back."),
    }
}

/// The CLI's words for a failed session sync.
async fn sync_error(engine: &Engine, dir: &Path, s: &SessionSync, e: VelvetError) -> anyhow::Error {
    match e {
        VelvetError::SignedOut => {
            if !s.from_env {
                // The key and the tasks stay.
                if let Err(e) = files::remove(dir, files::SESSION_FILE) {
                    eprintln!("warning: {e}");
                }
            }
            anyhow!(SIGNED_OUT)
        }
        VelvetError::SyncRejected(_) | VelvetError::NotSubscribed => {
            rejected_why(engine, &s.server, &s.session, s.client_id, e).await
        }
        VelvetError::RotationInProgress => anyhow!(
            "{e} If you started it on this device, run `velvet key rotate` again or `velvet key rotate --abort`."
        ),
        e if velvet_core::join::is_other_tasks(&e) => anyhow!(
            "This account holds other tasks than the ones this device synced, so `--rejoin` would mix the two. Run `velvet login --server {}` with {OTHER_CHOICES}.",
            s.server
        ),
        VelvetError::HistoryMismatch(_) => anyhow!(
            "This server's tasks don't match this device's. Run `velvet sync --rejoin` (keeps this device's changes) or `velvet sync --keep-server`."
        ),
        VelvetError::UnknownAccount(_) => anyhow!(
            "This server has no tasks for your account. Run `velvet login --server {} --upload` to upload this device's tasks.",
            s.server
        ),
        e => e.into(),
    }
}

/// Why the session route refused: asks `me`.
async fn rejected_why(
    engine: &Engine,
    server: &ServerUrl,
    session: &Session,
    client_id: Uuid,
    e: VelvetError,
) -> anyhow::Error {
    let Ok(api) = api(server) else {
        return e.into();
    };
    let why = why_sync_failed(engine, &api, session, client_id, (&e).into()).await;
    if let Some(message) = why.message {
        return match why.problem {
            SyncProblem::SubscriptionRequired | SyncProblem::SubscriptionLapsed => {
                // With the page: a refused sign-in leaves nothing to ask `velvet account`.
                let billing = api.me(session).await.ok().and_then(|me| me.billing);
                match billing.and_then(|b| {
                    subscription::summary(&b, Utc::now(), EngineConfig::local().tz).open
                }) {
                    Some((_, page)) => anyhow!("{message} {page}"),
                    None => anyhow!(message),
                }
            }
            _ => anyhow!(message),
        };
    }
    match why.problem {
        SyncProblem::SignedOut if why.restored => anyhow!(
            "Your server was restored to before you changed your key. Run `velvet login` to put your tasks back."
        ),
        SyncProblem::SignedOut if why.account_now.is_some() => anyhow!(
            "This account's encryption key was replaced. Run `velvet login` with the new key."
        ),
        SyncProblem::SignedOut => anyhow!(SIGNED_OUT),
        SyncProblem::EmailUnconfirmed => VelvetError::EmailUnconfirmed.into(),
        SyncProblem::Disabled => {
            anyhow!("This account is disabled. Ask the server's operator.")
        }
        // Renewed in between, or not the server's own answer.
        _ if e == VelvetError::NotSubscribed => {
            anyhow!("The server refused this sync (HTTP 402). Try again.")
        }
        _ => {
            // (A token without account:read can't ask: then the refusal is all there is.)
            let lacks_sync = api.sessions(session).await.is_ok_and(|all| {
                all.iter()
                    .any(|s| s.current && !s.scopes.iter().any(|sc| sc == "sync"))
            });
            if lacks_sync {
                return anyhow!(
                    "This token lacks the sync scope: create a token with the sync scope to sync."
                );
            }
            e.into()
        }
    }
}

/// Whether this device synced this server before (a `last_client_id`, and
/// the saved server is this one): then the account's tasks are likely this
/// device's own, under a new key.
fn synced_here(dir: &Path, server: &ServerUrl, last: Option<Uuid>) -> bool {
    last.is_some() && read_server(dir).is_some_and(|s| s.url == *server)
}

/// Whether `a` is the account `email` on `server`.
fn same_account(a: &AccountFile, server: &ServerUrl, email: &str) -> bool {
    a.email.eq_ignore_ascii_case(email) && ServerUrl::parse(&a.server).is_ok_and(|s| s == *server)
}

/// The question when both this device and the account have tasks.
/// `recommend_rejoin`: this device synced this server before.
pub fn join_question(recommend_rejoin: bool) -> String {
    question_with(
        recommend_rejoin,
        "Rerun `velvet login`",
        "rerun `velvet login`",
    )
}

/// [`join_question`] after `velvet join`: its setup code is used up.
pub fn join_question_paired(recommend_rejoin: bool) -> String {
    let rerun = "make a new setup code (this one is used up) and run `velvet join <code>`";
    question_with(recommend_rejoin, &capitalized(rerun), rerun)
}

fn capitalized(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}

const OTHER_CHOICES: &str =
    "--merge (keeps both sides' tasks) or --keep-server (discards this device's tasks)";

/// The question after a rejoin was refused because the account holds none
/// of the tasks this device synced (another account, or this one deleted
/// and created again): the choices other than `--rejoin`. `paired`: after
/// `velvet join`, whose code is used up.
pub fn other_tasks_question(paired: bool) -> String {
    let rerun = if paired {
        "Make a new setup code (this one is used up) and run `velvet join <code>`"
    } else {
        "Rerun `velvet login`"
    };
    format!(
        "This account holds other tasks than the ones this device synced (it may have been deleted and created again), so `--rejoin` would mix the two. {rerun} with {OTHER_CHOICES}."
    )
}

fn question_with(recommend_rejoin: bool, rerun_cap: &str, rerun: &str) -> String {
    let rejoin = "--rejoin (same tasks under a new key: keeps this device's changes)";
    let rest = OTHER_CHOICES;
    if recommend_rejoin {
        format!(
            "This account already has tasks and so does this device, which synced with this server before: its key was probably replaced. {rerun_cap} with {rejoin} (recommended), or {rest}."
        )
    } else {
        format!(
            "This account already has tasks and so does this device: {rerun} with {rejoin}, {rest}."
        )
    }
}

/// `velvet logout [--remove-data] [--yes]`.
pub async fn logout(dir: &Path, json: bool, remove_data: bool, yes: bool) -> Result<()> {
    if remove_data
        && !prompt::confirm(
            "Remove this device's tasks and encryption key? Tasks that haven't synced are lost.",
            yes,
        )?
    {
        bail!("Nothing was removed. To remove this device's data, confirm, or pass `--yes`.");
    }
    let session = files::read_session(dir).ok().flatten();
    let had_session = dir.join(files::SESSION_FILE).exists();
    if let Some(session) = &session {
        match saved_server(dir) {
            Some(server) => match api(&server)?.logout(session).await {
                Ok(()) | Err(VelvetError::SignedOut) => {}
                Err(e) => eprintln!(
                    "warning: couldn't revoke this device's session on the server ({e}); it's removed from this device"
                ),
            },
            None => {
                eprintln!("warning: no server set; the session is removed from this device only")
            }
        }
    }
    let mut removed: Vec<String> = Vec::new();
    if files::remove(dir, files::SESSION_FILE)? && remove_data {
        removed.push(files::SESSION_FILE.to_string());
    }
    if remove_data {
        // The CLI's files, the engine's (its database, a wipe's backups and
        // marker, the pending-upload record), then the leftovers: pending
        // keys set aside and crashed writes' temporary files. Only this
        // directory, never below it.
        let leftovers: Vec<String> = match std::fs::read_dir(dir) {
            Ok(entries) => entries
                .filter_map(|e| e.ok())
                .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
                .filter_map(|e| e.file_name().into_string().ok())
                .filter(|n| files::is_leftover(n))
                .collect(),
            Err(_) => Vec::new(),
        };
        let all = files::CLI_FILES
            .iter()
            .filter(|f| **f != files::SESSION_FILE)
            .map(|f| f.to_string())
            .chain(velvet_core::engine::sqlite_data_files())
            .chain(leftovers);
        for f in all {
            if files::remove(dir, &f)? {
                removed.push(f);
            }
        }
    }
    if json {
        return print_json(&serde_json::json!({
            "signed_out": had_session,
            "removed": removed,
        }));
    }
    if had_session {
        println!("Signed out.");
    } else {
        println!("This device wasn't signed in.");
    }
    if remove_data {
        if removed.is_empty() {
            println!("Nothing else to remove.");
        } else {
            println!("Removed: {}", removed.join(", "));
        }
    }
    Ok(())
}

/// The error for `velvet server <url>`: the server is set by signing in.
pub fn server_change_refused(dir: &Path) -> anyhow::Error {
    if !dir.join(files::SESSION_FILE).exists() {
        return anyhow!("To set the server, sign in to it: run `velvet login --server <url>`.");
    }
    let host = saved_server(dir)
        .map(|s| host_of(&s).to_string())
        .unwrap_or_else(|| "a server".to_string());
    anyhow!(
        "You're signed in to {host}. To use another server, run `velvet login --server <url>` (add `--upload` to upload this device's tasks to an empty account)."
    )
}

/// The server `velvet server` shows: the setting, else the account's.
pub fn shown_server(dir: &Path) -> Option<ServerUrl> {
    saved_server(dir)
}

// ---- Pairing, the account, devices and tokens, the password, Taskwarrior,
// the key (show, rotate) and deleting the account.

const NOT_SIGNED_IN: &str = "Not signed in. Run `velvet login`.";
const DEVICE_ONLY: &str = "This needs this device's own session (`velvet login`), not an agent token: unset VELVET_TOKEN.";
const BARE_KEY: &str =
    "Use `velvet login` with a key, or paste a setup code from another device's Settings.";
const EXPORT_FIRST: &str = "Export your tasks first: `velvet export tasks.json`.";
const ROTATE_EXPLAIN: &str = "Replacing the encryption key protects future data only: anyone who synced with the old key keeps what they have. Your other devices are signed out, and each needs the new key to sign in again.";
/// The scopes a token can have (`deploy/server/README.md`).
pub const SCOPES: [&str; 4] = ["sync", "account:read", "devices:write", "tokens:write"];

/// This device's session, for the account API: `VELVET_TOKEN` (its server is
/// `VELVET_SERVER`, else the saved one), else `session.token`.
struct Signed {
    server: ServerUrl,
    session: Session,
    from_env: bool,
    api: AccountApi<ReqwestHttp>,
}

fn signed(dir: &Path) -> Result<Signed> {
    let (session, from_env) = match env("VELVET_TOKEN") {
        Some(t) => (
            Session::new(t.trim().to_string())
                .map_err(|_| anyhow!("VELVET_TOKEN isn't a valid token"))?,
            true,
        ),
        None => match files::read_session(dir)? {
            Some(s) => (s, false),
            None => bail!(NOT_SIGNED_IN),
        },
    };
    let env_server = if from_env { env("VELVET_SERVER") } else { None };
    let server = match (env_server, saved_server(dir)) {
        (Some(s), _) => ServerUrl::parse(s.trim())?,
        (None, Some(s)) => s,
        (None, None) => {
            bail!("no server set: set VELVET_SERVER, or run `velvet login --server <url>`")
        }
    };
    Ok(Signed {
        api: api(&server)?,
        server,
        session,
        from_env,
    })
}

impl Signed {
    /// The CLI's words for an account API (or sync) error. A sign-out
    /// deletes `session.token`; the key and the tasks stay.
    fn err(&self, dir: &Path, e: VelvetError) -> anyhow::Error {
        match e {
            VelvetError::SignedOut => {
                if !self.from_env
                    && let Err(e) = files::remove(dir, files::SESSION_FILE)
                {
                    eprintln!("warning: {e}");
                }
                anyhow!(SIGNED_OUT)
            }
            VelvetError::Account { code, .. } if code == "device_required" => anyhow!(DEVICE_ONLY),
            e => e.into(),
        }
    }

    /// Password changes, key rotation and deletion need a device session.
    fn device_only(&self) -> Result<()> {
        if self.from_env {
            bail!(DEVICE_ONLY);
        }
        Ok(())
    }

    async fn me(&self, dir: &Path) -> Result<velvet_core::account::Me> {
        self.api
            .me(&self.session)
            .await
            .map_err(|e| self.err(dir, e))
    }

    /// The account's client id and key format: `me`, else `account.json`.
    /// With `VELVET_TOKEN`: `me`, else `VELVET_CLIENT_ID` (and `VELVET_KEY_FORMAT`).
    async fn client(&self, dir: &Path) -> Result<(Uuid, u8)> {
        let e = match self.api.me(&self.session).await {
            Ok(me) => return Ok((me.client_id, me.key_format)),
            Err(e) => e,
        };
        if matches!(e, VelvetError::SignedOut) {
            return Err(self.err(dir, e));
        }
        if self.from_env {
            if let Some(id) = env("VELVET_CLIENT_ID") {
                let id = Uuid::parse_str(id.trim())
                    .map_err(|_| anyhow!("VELVET_CLIENT_ID isn't a client id"))?;
                return Ok((id, env_key_format()? as u8));
            }
            if matches!(&e, VelvetError::Account { code, .. } if code == "missing_scope") {
                bail!("{e}: {NO_ACCOUNT_READ}");
            }
        } else if let Some(a) = files::read_account(dir) {
            return Ok((a.client_id, a.key_format));
        }
        Err(self.err(dir, e))
    }
}

/// This device's key: `VELVET_KEY`, else `encryption.key`.
fn local_key(dir: &Path) -> Result<EncryptionKey> {
    match env("VELVET_KEY") {
        Some(k) => Ok(parse_key(&k)?.key),
        None => files::read_encryption_key(dir)?.ok_or_else(|| {
            anyhow!("No encryption key on this device. Run `velvet login`, or set VELVET_KEY.")
        }),
    }
}

/// `velvet join [<code>]`: a setup code (from `velvet pair` or
/// Settings → Account and devices → Set up another device).
pub async fn join(
    engine: &Engine,
    dir: &Path,
    json: bool,
    code: Option<String>,
    device_name: Option<String>,
    mode: Option<JoinMode>,
    local: Option<LocalTasks>,
) -> Result<()> {
    let text = match code {
        Some(c) if c != "-" => c,
        _ => prompt::secret("Setup code: ")?,
    };
    let code = match LinkCode::parse(&text) {
        Ok(p) => p,
        // A key where the code goes is pointed to login.
        Err(e) => match parse_key(&text) {
            Ok(_) => bail!(BARE_KEY),
            Err(_) => return Err(e.into()),
        },
    };
    let server = code.server();
    let device = device_name.clone().unwrap_or_else(default_device_name);
    min_app::supported(&api(&server)?).await?;
    let mut joiner = Joiner::start(api(&server)?, &code, &device)
        .await
        .map_err(join_error)?;
    eprintln!("Choose {} on your other device.", joiner.number());
    let start = std::time::Instant::now();
    let (signed, linked) = loop {
        wait_to_link(start)?;
        if let Some(got) = joiner.poll().await? {
            break got;
        }
    };
    let args = LoginArgs {
        server: Some(server.as_str().to_string()),
        email: Some(linked.email.clone()),
        key_stdin: false,
        device_name,
        mode: mode.map(LoginMode::Join),
        key: Some(linked.key.to_raw()),
        paired: true,
        local,
    };
    let (email, api) = (&linked.email, api(&server)?);
    complete(engine, dir, json, &args, &server, email, None, signed, &api).await
}

fn join_error(e: VelvetError) -> anyhow::Error {
    match e {
        VelvetError::Account { code, .. } if code.starts_with("http_") => {
            anyhow!("That address isn't a Velvet server.")
        }
        VelvetError::SyncUnreachable(_) => anyhow!("Couldn't reach that address."),
        e => e.into(),
    }
}

/// `velvet pair`: links another device: a setup code, then the number that the
/// device shows. With `json`, a line for each step: `{code}`,
/// `{device_name, numbers}` (then a number is read, or `n`), `{linked: true}`.
pub async fn pair(dir: &Path, json: bool) -> Result<()> {
    let s = signed(dir)?;
    let key = local_key(dir)?;
    let me = s.me(dir).await?;
    let linked = Linked {
        key,
        key_format: KeyFormat::from_u8(me.key_format)?,
        client_id: me.client_id,
        email: me.email,
    };
    let mut linker = Linker::start(api(&s.server)?, s.session.clone())
        .await
        .map_err(|e| s.err(dir, e))?;
    if json {
        println!("{}", serde_json::json!({ "code": linker.code() }));
    } else {
        eprintln!(
            "On the new device, run `velvet join` and paste this code, or paste it in Velvet's sign-in screen:"
        );
        println!("{}", linker.code());
    }
    let start = std::time::Instant::now();
    loop {
        match linker.poll().await.map_err(|e| s.err(dir, e))? {
            LinkState::Open | LinkState::Linking => wait_to_link(start)?,
            LinkState::Asks {
                device_name,
                numbers,
            } => {
                if json {
                    println!(
                        "{}",
                        serde_json::json!({ "device_name": device_name, "numbers": numbers })
                    );
                }
                let Some(number) = chosen(&device_name, numbers) else {
                    linker.deny().await.map_err(|e| s.err(dir, e))?;
                    bail!("The device wasn't linked.");
                };
                let sent = linker.choose(number, &linked).await;
                sent.map_err(|e| s.err(dir, e))?;
            }
            LinkState::Linked => break,
        }
    }
    if json {
        println!("{}", serde_json::json!({ "linked": true }));
    } else {
        println!("Device linked.");
    }
    Ok(())
}

/// Waits until the next poll. The server says when a code has expired, unless
/// it can't be reached: codes last 10 minutes, and an approval 2 more.
fn wait_to_link(start: std::time::Instant) -> Result<()> {
    if start.elapsed().as_secs() > 15 * 60 {
        bail!("This setup code has expired. Make a new one.");
    }
    std::thread::sleep(POLL);
    Ok(())
}

/// The number the person picked, or `None` for no.
fn chosen(device_name: &str, numbers: [u8; 3]) -> Option<u8> {
    eprintln!("Link this device?");
    eprintln!(
        "{device_name} wants to join your account. It will be able to see and change all your tasks."
    );
    let [a, b, c] = numbers;
    loop {
        // No more input is a no.
        let answer = prompt::line(&format!(
            "Type the number it shows ({a}, {b} or {c}), or n for no: "
        ))
        .unwrap_or_else(|_| "n".into());
        match answer.to_lowercase().as_str() {
            "n" | "no" => return None,
            n => {
                if let Some(n) = n.parse().ok().filter(|n| numbers.contains(n)) {
                    return Some(n);
                }
            }
        }
    }
}

fn yes_no(b: bool) -> &'static str {
    if b { "yes" } else { "no" }
}

/// `velvet account`: who this device is signed in as. Never the key.
pub async fn account(dir: &Path, json: bool) -> Result<()> {
    let s = signed(dir)?;
    let me = s.me(dir).await?;
    if json {
        let mut out = serde_json::json!({
            "server": s.server.as_str(),
            "email": me.email,
            "email_verified": me.email_verified,
            "client_id": me.client_id,
            "key_format": me.key_format,
        });
        if let Some(billing) = &me.billing {
            out["billing"] = serde_json::json!(billing);
        }
        return print_json(&out);
    }
    println!("server: {}", s.server);
    println!("email: {}", me.email);
    println!("verified: {}", yes_no(me.email_verified));
    println!("client id: {}", me.client_id);
    println!("key format: {}", me.key_format);
    if let Some(billing) = &me.billing {
        let s = subscription::summary(billing, Utc::now(), EngineConfig::local().tz);
        println!("subscription: {}", s.text);
        if let Some((button, page)) = s.open {
            println!("{}: {page}", button.to_lowercase());
        }
    }
    Ok(())
}

/// `velvet account delete [--yes]`: deletes the account on the server. This
/// device keeps its tasks and its key; it is signed out.
pub async fn account_delete(dir: &Path, json: bool, yes: bool) -> Result<()> {
    let s = signed(dir)?;
    s.device_only()?;
    eprintln!("{EXPORT_FIRST}");
    // What it means for the subscription. (An unconfirmed address has none, and
    // can't ask.)
    let billing = match s.api.me(&s.session).await {
        Ok(me) => me.billing,
        Err(VelvetError::EmailUnconfirmed) => None,
        Err(e) => return Err(s.err(dir, e)),
    };
    if let Some(warning) = billing.and_then(|b| b.delete_warning) {
        eprintln!("{warning}");
    }
    let question = format!(
        "Delete your account on {}? Its tasks are deleted from the server; this device keeps its copy.",
        host_of(&s.server)
    );
    if !prompt::confirm(&question, yes)? {
        bail!("Nothing was deleted. To delete the account, confirm, or pass `--yes`.");
    }
    let password = prompt::secret("Password: ")?;
    s.api
        .delete_account(&s.session, &password)
        .await
        .map_err(|e| s.err(dir, e))?;
    let mut removed = Vec::new();
    for f in [files::SESSION_FILE, files::ACCOUNT_FILE] {
        if files::remove(dir, f)? {
            removed.push(f);
        }
    }
    if json {
        return print_json(&serde_json::json!({ "deleted": true, "removed": removed }));
    }
    println!(
        "Deleted your account on {}. This device keeps its tasks and its key; `velvet logout --remove-data` removes them.",
        host_of(&s.server)
    );
    Ok(())
}

/// `velvet password [--keep <id>…]`: signs out every other session but the
/// kept ones (decision 6: all ticked by default).
pub async fn password(dir: &Path, json: bool, keep: &[i64]) -> Result<()> {
    let s = signed(dir)?;
    s.device_only()?;
    let current = prompt::secret("Current password: ")?;
    let new = prompt::secret("New password: ")?;
    let again = prompt::secret("New password again: ")?;
    if new != again {
        bail!("The new passwords don't match. Password not changed.");
    }
    let email = match files::read_account(dir) {
        Some(a) => a.email,
        None => s.me(dir).await?.email,
    };
    let local = email.split('@').next().unwrap_or_default().to_string();
    let strength = velvet_core::strength::check(&new, &[&email, &local]);
    if strength.score < 3 {
        match &strength.warning {
            Some(w) => eprintln!("This password is weak: {w}"),
            None => eprintln!("This password is weak: it is easy to guess."),
        }
        for tip in &strength.suggestions {
            eprintln!("- {tip}");
        }
        if !prompt::ask("Use it anyway?")? {
            bail!("Password not changed.");
        }
    }
    let sessions = s
        .api
        .sessions(&s.session)
        .await
        .map_err(|e| s.err(dir, e))?;
    let others: Vec<i64> = sessions
        .iter()
        .filter(|x| !x.current)
        .map(|x| x.id)
        .collect();
    if let Some(k) = keep.iter().find(|k| !others.contains(k)) {
        bail!("No other device or token has id {k} (see `velvet devices`). Password not changed.");
    }
    let revoke: Vec<i64> = others.into_iter().filter(|id| !keep.contains(id)).collect();
    s.api
        .change_password(&s.session, &current, &new, &revoke)
        .await
        .map_err(|e| s.err(dir, e))?;
    let taskwarrior_out = sessions
        .iter()
        .any(|x| is_taskwarrior(x) && revoke.contains(&x.id));
    if json {
        if taskwarrior_out {
            eprintln!("{TASKWARRIOR_PASSWORD}");
        }
        return print_json(&serde_json::json!({ "changed": true, "signed_out": revoke.len() }));
    }
    println!("Password changed.");
    println!("Signed out {} other devices and tokens.", revoke.len());
    if taskwarrior_out {
        println!("{TASKWARRIOR_PASSWORD}");
    }
    Ok(())
}

/// A time in milliseconds since the epoch, for `velvet devices`.
fn shown_time(ms: i64) -> String {
    use chrono::TimeZone;
    match Utc.timestamp_millis_opt(ms).single() {
        Some(t) if ms > 0 => t.format("%Y-%m-%d %H:%M UTC").to_string(),
        _ => "never".to_string(),
    }
}

/// `velvet devices`: the account's devices and tokens; `*` is this one.
pub async fn devices(dir: &Path, json: bool) -> Result<()> {
    let s = signed(dir)?;
    let list = s
        .api
        .sessions(&s.session)
        .await
        .map_err(|e| s.err(dir, e))?;
    if json {
        let v: Vec<_> = list
            .iter()
            .map(|x| {
                serde_json::json!({
                    "id": x.id,
                    "kind": x.kind,
                    "name": x.name,
                    "scopes": x.scopes,
                    "created_ms": x.created_ms,
                    "last_used_ms": x.last_used_ms,
                    "expires_ms": x.expires_ms,
                    "current": x.current,
                })
            })
            .collect();
        return print_json(&v);
    }
    println!(
        "  {:<6} {:<7} {:<30} {:<28} {:<21} EXPIRES",
        "ID", "KIND", "NAME", "SCOPES", "LAST USED"
    );
    for x in &list {
        let scopes = if x.kind == "token" {
            x.scopes.join(",")
        } else {
            "-".to_string()
        };
        let expires = x.expires_ms.map_or_else(|| "never".to_string(), shown_time);
        println!(
            "{} {:<6} {:<7} {:<30} {:<28} {:<21} {expires}",
            if x.current { '*' } else { ' ' },
            x.id,
            x.kind,
            x.name,
            scopes,
            shown_time(x.last_used_ms),
        );
    }
    Ok(())
}

/// `velvet devices revoke <id>`: signs that device or token out.
pub async fn devices_revoke(dir: &Path, json: bool, id: i64) -> Result<()> {
    let s = signed(dir)?;
    let own = s
        .api
        .sessions(&s.session)
        .await
        .ok()
        .and_then(|l| l.into_iter().find(|x| x.current))
        .is_some_and(|x| x.id == id);
    s.api
        .revoke(&s.session, id)
        .await
        .map_err(|e| s.err(dir, e))?;
    if own && !s.from_env {
        files::remove(dir, files::SESSION_FILE)?;
    }
    if json {
        return print_json(&serde_json::json!({ "revoked": id, "signed_out": own }));
    }
    if own {
        println!("Revoked {id}, this device's own session: signed out.");
    } else {
        println!("Revoked {id}.");
    }
    Ok(())
}

/// A token's name: 1 to 100 characters after trimming.
pub fn token_name(name: &str) -> Result<String> {
    let name = name.trim();
    let n = name.chars().count();
    if !(1..=100).contains(&n) {
        bail!("A token's name must be 1 to 100 characters.");
    }
    Ok(name.to_string())
}

/// A token's scopes: `sync` first and always, then the others asked for.
pub fn token_scopes(asked: &[String]) -> Result<Vec<String>> {
    let mut scopes = vec!["sync".to_string()];
    for s in asked {
        let s = s.trim();
        if !SCOPES.contains(&s) {
            bail!("unknown scope {s:?}: use {}", SCOPES.join(", "));
        }
        if !scopes.iter().any(|x| x == s) {
            scopes.push(s.to_string());
        }
    }
    Ok(scopes)
}

/// `--expires`: 30 or 90 (days), or a date (`YYYY-MM-DD`): the last day the
/// token works, in `tz` (local time; `TokenExpiry::through_date`, as the web).
pub fn token_expiry<Tz: chrono::TimeZone>(
    arg: Option<&str>,
    tz: &Tz,
    now: chrono::DateTime<Utc>,
) -> Result<TokenExpiry> {
    let Some(arg) = arg.map(str::trim) else {
        return Ok(TokenExpiry::Never);
    };
    match arg {
        "30" => return Ok(TokenExpiry::Days(30)),
        "90" => return Ok(TokenExpiry::Days(90)),
        _ => {}
    }
    TokenExpiry::through_date(arg, tz, now).map_err(|e| match e {
        VelvetError::InvalidInput(m) if m == EXPIRY_DATE_FORMAT => {
            anyhow!("--expires takes 30, 90 or a date (YYYY-MM-DD).")
        }
        VelvetError::InvalidInput(m) => anyhow!(m),
        e => e.into(),
    })
}

/// `velvet token create <name> [--scope <s>]… [--expires …]`: prints the
/// token once, then the settings an agent needs besides the key.
pub async fn token_create(
    dir: &Path,
    json: bool,
    name: &str,
    scopes: &[String],
    expires: Option<&str>,
) -> Result<()> {
    let s = signed(dir)?;
    let name = token_name(name)?;
    let scopes = token_scopes(scopes)?;
    let expiry = token_expiry(expires, &chrono::Local, Utc::now())?;
    let (client_id, format) = s.client(dir).await?;
    let t = s
        .api
        .create_token(&s.session, &name, &scopes, expiry)
        .await
        .map_err(|e| s.err(dir, e))?;
    if json {
        return print_json(&serde_json::json!({
            "id": t.id,
            "name": name,
            "scopes": scopes,
            "token": t.token.as_str(),
            "server": s.server.as_str(),
            "client_id": client_id,
            "key_format": format,
        }));
    }
    println!("{}", t.token.as_str());
    println!(
        "VELVET_SERVER={} VELVET_CLIENT_ID={client_id} VELVET_KEY_FORMAT={format}",
        s.server
    );
    eprintln!(
        "Token {} ({name}) is shown only this once: set it as VELVET_TOKEN. The agent also needs VELVET_KEY (`velvet key show --yes-show-key`).",
        t.id
    );
    Ok(())
}

/// `velvet token rm <id>`.
pub async fn token_rm(dir: &Path, json: bool, id: i64) -> Result<()> {
    let s = signed(dir)?;
    let list = s.api.sessions(&s.session).await.map_err(|e| {
        s.err(dir, e).context(format!(
            "couldn't check that {id} is a token (`velvet devices revoke {id}` signs out any device or token)"
        ))
    })?;
    match list.iter().find(|x| x.id == id) {
        None => bail!("No token has id {id} (see `velvet devices`)."),
        Some(x) if x.kind != "token" => {
            bail!("{id} is a device, not a token: use `velvet devices revoke {id}`.")
        }
        Some(_) => {}
    }
    s.api
        .revoke(&s.session, id)
        .await
        .map_err(|e| s.err(dir, e))?;
    if json {
        return print_json(&serde_json::json!({ "removed": id }));
    }
    println!("Removed token {id}.");
    Ok(())
}

/// `velvet key show --yes-show-key [--raw]`: the words, or the raw string.
pub fn key_show(dir: &Path, json: bool, yes_show_key: bool, raw: bool) -> Result<()> {
    if !yes_show_key {
        bail!(
            "`velvet key show` prints your encryption key, which unlocks all your tasks: anyone who sees it can read them. To print it, run `velvet key show --yes-show-key` (add `--raw` for the 43-character form)."
        );
    }
    let key = local_key(dir)?;
    let (name, shown) = if raw {
        ("raw", key.to_raw())
    } else {
        ("words", key.to_words())
    };
    if json {
        return print_json(&serde_json::json!({ name: shown }));
    }
    println!("{shown}");
    Ok(())
}

const TASKWARRIOR_RC_FIRST_LINE: &str =
    "# Written by velvet taskwarrior. Run it again to replace this file.";
const TASKWARRIOR_DONE: &str = "Taskwarrior is set up. Run `task sync`.";
const TASKWARRIOR_ROTATED: &str = "Taskwarrior was signed out. To set it up again, run `velvet taskwarrior`, then `velvet taskwarrior --repair`.";
const TASKWARRIOR_PASSWORD: &str =
    "Taskwarrior was signed out. Run `velvet taskwarrior` to set it up again.";

const NO_TASK: &str =
    "Can't run `task`. Run this on the computer (or in the WSL) where Taskwarrior is.";
const NOT_SET_UP: &str = "Taskwarrior isn't set up for this account. Run `velvet taskwarrior`, then `velvet taskwarrior --repair`.";
const NOTHING_TO_REPAIR: &str =
    "Nothing to repair. Run `task sync`. If it fails, run `velvet taskwarrior` first.";
const OTHER_TASKS: &str = "None of Taskwarrior's tasks were ever in this account. Add them to it?";
const NOT_THESE_TASKS: &str = "None of Taskwarrior's tasks were ever in this account, so nothing was changed. To add them, run `velvet taskwarrior --repair --yes`.";
const TASK_SYNC_FAILED: &str = "Taskwarrior couldn't sync, so its database was left as it is. Run `velvet taskwarrior`, then `velvet taskwarrior --repair`.";

/// Whether `x` is a token `velvet taskwarrior` (or the web, or Android) made.
fn is_taskwarrior(x: &SessionInfo) -> bool {
    x.kind == "token" && x.name == TOKEN_NAME
}

/// The home Taskwarrior reads `~/.taskrc` from: `HOME`, else `USERPROFILE`,
/// else the platform's.
fn home_dir() -> Option<PathBuf> {
    env("HOME")
        .or_else(|| env("USERPROFILE"))
        .map(PathBuf::from)
        .or_else(|| directories::BaseDirs::new().map(|d| d.home_dir().to_path_buf()))
}

/// `velvet taskwarrior [--print] [--yes]`: sets Taskwarrior up as a device.
/// A new agent token (`sync`, never expiring), its settings in
/// `taskwarrior.rc` (printed instead with `--print`, which conflicts with
/// `--json` and `--yes`), the earlier token
/// removed, and an `include` line for `taskwarrior.rc` in the taskrc.
pub async fn taskwarrior(dir: &Path, json: bool, print: bool, yes: bool) -> Result<()> {
    // Before anything is made or written: Taskwarrior older than 3.6 stops here.
    let version = task_version();
    if let Some(out) = &version {
        taskwarrior::check_task_version(out).map_err(|e| anyhow!(e))?;
    }
    // Without a `task` to ask (Taskwarrior on another machine), or one that
    // doesn't answer with a version, the setup goes ahead and the
    // requirement is printed.
    let unverified = version
        .as_deref()
        .is_none_or(|v| taskwarrior::parse_task_version(v).is_none());
    let s = signed(dir)?;
    s.device_only()?;
    let key = local_key(dir)?;
    let (client_id, _) = s.client(dir).await?;
    let t = s
        .api
        .create_token(&s.session, TOKEN_NAME, &[], TokenExpiry::Never)
        .await
        .map_err(|e| s.err(dir, e))?;
    let settings = taskwarrior::settings(&s.server, &t.token, &client_id.to_string(), &key);
    let taskrc_text =
        settings.taskrc_with(|report| version.as_ref().and_then(|_| task_report_filter(report)));
    let path = dir.join(files::TASKWARRIOR_RC_FILE);
    // With `--print`, a `taskwarrior.rc` already here gets the new token
    // too (one token per CLI), so the local Taskwarrior keeps working.
    if !print || path.exists() {
        let text = format!("{TASKWARRIOR_RC_FIRST_LINE}\n{taskrc_text}");
        let written = files::write_private(
            dir,
            files::TASKWARRIOR_RC_FILE,
            "Taskwarrior settings file",
            &text,
        );
        if let Err(e) = written {
            // Nothing uses the new token yet.
            let _ = s.api.revoke(&s.session, t.id).await;
            return Err(e);
        }
    }
    // After the new settings are written, so Taskwarrior always has a
    // token that works.
    replace_taskwarrior_token(dir, &s, t.id).await?;
    if print {
        // `--print` conflicts with `--json`.
        print!("{taskrc_text}");
        if unverified {
            eprintln!("{}", taskwarrior::MIN_VERSION_TEXT);
        }
        return Ok(());
    }
    let rc_file = std::path::absolute(&path).unwrap_or(path);
    let line = taskrc::include_line(&rc_file);
    let found = taskrc::find_taskrc(&env, home_dir().as_deref());
    let mut changed = false;
    let mut included = false;
    if let Some(p) = &found {
        let text = std::fs::read_to_string(p)
            .map_err(|e| anyhow!("cannot read {}: {:?}", p.display(), e.kind()))?;
        included = taskrc::has_include(&text, &line);
        let question = format!("Add this line to {}?", p.display());
        if !included && (yes || (!json && prompt::ask_about(&question, &line).unwrap_or(false))) {
            taskrc::replace(p, &taskrc::with_include(&text, &line))?;
            changed = true;
            included = true;
        }
    }
    if json {
        return print_json(&serde_json::json!({
            "rc_file": rc_file,
            "token_id": t.id,
            "token_name": TOKEN_NAME,
            "taskrc": found,
            "taskrc_changed": changed,
        }));
    }
    let result = taskwarrior_report(found, included, &line);
    if unverified {
        println!("{}", taskwarrior::MIN_VERSION_TEXT);
    }
    result
}

/// `task --version`'s output, or `None` when `task` can't be run.
fn task_version() -> Option<String> {
    let out = std::process::Command::new("task")
        .arg("--version")
        .stdin(std::process::Stdio::null())
        .output()
        .ok()?;
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// The filter in place for `report`, from `task _get rc.report.<report>.filter`
/// (which reads the same `$TASKRC`): the user's own or Taskwarrior's
/// default. `None` when it can't be read.
fn task_report_filter(report: &str) -> Option<String> {
    task_get(&format!("rc.report.{report}.filter"))
}

/// What `task _get <name>` prints. `None` when it can't be read.
fn task_get(name: &str) -> Option<String> {
    let out = std::process::Command::new("task")
        .args(["_get", name])
        .stdin(std::process::Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success())?;
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// `velvet taskwarrior --repair`: for a Taskwarrior that can't sync any more
/// since the server was restored from a backup or lost the account's tasks, or
/// since the key was replaced (see [`velvet_core::repair`]).
pub async fn taskwarrior_repair(engine: &Engine, dir: &Path, json: bool, yes: bool) -> Result<()> {
    let version = task_version().ok_or_else(|| anyhow!(NO_TASK))?;
    taskwarrior::check_task_version(&version).map_err(|e| anyhow!(e))?;
    if taskwarrior::parse_task_version(&version).is_none() {
        bail!(taskwarrior::MIN_VERSION_TEXT);
    }
    let s = session_sync(dir)
        .await?
        .ok_or_else(|| anyhow!(NOT_SIGNED_IN))?;
    let client_id = task_get("rc.sync.server.client_id").and_then(|id| Uuid::parse_str(&id).ok());
    if client_id != Some(s.client_id) {
        bail!(NOT_SET_UP);
    }
    // Taskwarrior's own answer: it knows $TASKRC, $TASKDATA and includes.
    let data = task_get("rc.data.location").filter(|d| !d.is_empty());
    let data = std::path::absolute(data.ok_or_else(|| anyhow!(NO_TASK))?)?;
    let mut repair = Repair::begin(&data, engine.snapshot().tz).await?;

    // What this device can put back comes first.
    let (outcome, replayed, cfg) = sync_now(engine, dir, s, None).await?;
    if !json {
        print_changes(&outcome, replayed);
    }
    match repair.need(&cfg).await? {
        Need::NeverSynced => bail!("Taskwarrior hasn't synced yet. Run `task sync`."),
        Need::Nothing if json => return print_json(&serde_json::json!({ "repaired": false })),
        Need::Nothing => {
            println!("{NOTHING_TO_REPAIR}");
            return Ok(());
        }
        Need::OtherTasks if !prompt::confirm(OTHER_TASKS, yes)? => {
            bail!("{NOT_THESE_TASKS}")
        }
        Need::OtherTasks | Need::Repair => {}
    }
    let sent = repair.send(&cfg).await?;
    // Everything is in the account now, whatever happens below.
    engine.sync_own(cfg).await?;
    task_sync(&repair.new_database()?)?;
    let old = repair.finish().await?;
    if json {
        return print_json(&serde_json::json!({
            "repaired": true,
            "put_back": sent.put_back,
            "left_out": sent.left_out,
            "old_database": old,
        }));
    }
    match sent.put_back {
        0 => {}
        1 => println!("1 change from Taskwarrior was added to your account."),
        n => println!("{n} changes from Taskwarrior were added to your account."),
    }
    match sent.left_out {
        0 => {}
        1 => println!(
            "1 change from Taskwarrior wasn't added: the account has a newer version, or deleted it."
        ),
        n => println!(
            "{n} changes from Taskwarrior weren't added: the account has newer versions, or deleted them."
        ),
    }
    println!(
        "Taskwarrior syncs again. Its old tasks are in {}",
        old.display()
    );
    Ok(())
}

/// Runs `task sync` with its database in `data`.
fn task_sync(data: &Path) -> Result<()> {
    let out = std::process::Command::new("task")
        .args([
            "rc.hooks=0",
            "rc.confirmation=0",
            "rc.verbose=nothing",
            "sync",
        ])
        .env("TASKDATA", data)
        .stdin(std::process::Stdio::null())
        .output()?;
    if out.status.success() {
        return Ok(());
    }
    // It names the server's URL, token included.
    let why = redact(String::from_utf8_lossy(&out.stderr).trim());
    bail!("{why}\n{TASK_SYNC_FAILED}")
}

/// What `velvet taskwarrior` says at the end.
fn taskwarrior_report(found: Option<PathBuf>, included: bool, line: &str) -> Result<()> {
    match found {
        None => {
            println!(
                "No taskrc found (looked at $TASKRC, ~/.taskrc and $XDG_CONFIG_HOME/task/taskrc)."
            );
            println!(
                "Add this line to your taskrc, or run `velvet taskwarrior --print` to see the settings:"
            );
            println!("{line}");
        }
        Some(_) if included => println!("{TASKWARRIOR_DONE}"),
        Some(p) => println!(
            "{} wasn't changed. Add the line above to it, then run `task sync`.",
            p.display()
        ),
    }
    Ok(())
}

/// Records `id` as Taskwarrior's token in `taskwarrior.json`, after
/// removing the one recorded before. An earlier token that is gone already
/// counts as removed; an id that is no longer a Taskwarrior token is left
/// alone.
async fn replace_taskwarrior_token(dir: &Path, s: &Signed, id: i64) -> Result<()> {
    if let Some(old) = files::read_taskwarrior(dir).filter(|o| o.token_id != id) {
        let old = old.token_id;
        let listed = s
            .api
            .sessions(&s.session)
            .await
            .map(|l| l.into_iter().find(|x| x.id == old));
        let removed = match listed {
            Ok(None) => Ok(()),
            Ok(Some(x)) if !is_taskwarrior(&x) => Ok(()),
            Ok(Some(_)) => match s.api.revoke(&s.session, old).await {
                Err(VelvetError::Account { status: 404, .. }) => Ok(()),
                r => r,
            },
            Err(e) => Err(e),
        };
        match removed {
            Ok(()) => {}
            Err(e @ VelvetError::SignedOut) => return Err(s.err(dir, e)),
            Err(e) => eprintln!(
                "warning: couldn't remove the earlier Taskwarrior token {old} ({e}): run `velvet token rm {old}`"
            ),
        }
    }
    files::write_taskwarrior(dir, &files::TaskwarriorFile { token_id: id })
}

/// `velvet key rotate --abort`: drops a pending rotation (this device's or
/// another's). Nothing pending is fine too. A pending key this device kept
/// is settled after the abort: the abort runs after any commit still in
/// flight, so the account's client id is final then.
pub async fn key_rotate_abort(engine: &Engine, dir: &Path, json: bool) -> Result<()> {
    let s = signed(dir)?;
    s.device_only()?;
    let password = prompt::secret("Password: ")?;
    s.api
        .rotate_abort(&s.session, &password)
        .await
        .map_err(|e| s.err(dir, e))?;
    match settle_pending_key(dir, &s.server, &s.session, Some(&password)).await? {
        Settled::Adopted {
            client_id,
            format,
            key,
        } => {
            let replayed = finish_adopted(engine, &s, client_id, format, &key).await?;
            return report_adopted(json, replayed);
        }
        Settled::Unknown(e) => bail!("{ROTATION_UNKNOWN} Try again when the server answers ({e})."),
        Settled::NeedsAbort => bail!("{ROTATION_UNKNOWN} Run `velvet key rotate --abort` again."),
        Settled::Damaged(why) => {
            // The abort above went through. The file may hold the only copy
            // of a key: move it aside, never delete it.
            let name = files::set_pending_key_aside(dir)?;
            // The abort runs after any commit still in flight, so `me` is
            // final: a different client id means the rotation went through.
            let went_through = match (s.api.me(&s.session).await, files::read_account(dir)) {
                (Ok(me), Some(a)) => me.client_id != a.client_id,
                _ => false,
            };
            if json {
                return print_json(
                    &serde_json::json!({ "aborted": true, "set_aside": name, "rotated": went_through }),
                );
            }
            println!(
                "{why}. It is set aside as {name}; delete it once you're sure it isn't needed."
            );
            if went_through {
                println!(
                    "The key rotation went through: the account has a new key, and this device's copy of it is in {name}. Run `velvet login` with the new key."
                );
            } else {
                println!("No key rotation is pending now: the old key stays in use.");
            }
            return Ok(());
        }
        Settled::Nothing | Settled::Dropped => {}
    }
    if json {
        return print_json(&serde_json::json!({ "aborted": true }));
    }
    println!("No key rotation is pending now: the old key stays in use.");
    Ok(())
}

impl Signed {
    /// The error for a rotation that failed before its commit was sent:
    /// drops it (best effort), so the old key keeps working everywhere.
    async fn not_replaced(&self, password: &str, e: anyhow::Error) -> anyhow::Error {
        let aborted = self.api.rotate_abort(&self.session, password).await.is_ok();
        not_replaced(aborted, e)
    }
}

/// The error for a rotation that failed before its commit was sent, after
/// its abort (`aborted`: whether that went through).
fn not_replaced(aborted: bool, e: anyhow::Error) -> anyhow::Error {
    let next = if aborted {
        "Run `velvet key rotate` to try again."
    } else {
        "Run `velvet key rotate` again or `velvet key rotate --abort`."
    };
    anyhow!("{e:#}. The key wasn't replaced: this device keeps the old key. {next}")
}

/// Makes `key` (the account's new client id and format) this device's key:
/// `encryption.key`, `account.json` and `last_client_id`, then drops the
/// pending key. The replica still needs a rejoin onto the new history.
fn adopt_key(
    dir: &Path,
    server: &ServerUrl,
    email: &str,
    client_id: Uuid,
    format: KeyFormat,
    key: &EncryptionKey,
) -> Result<()> {
    files::write_encryption_key(dir, key)?;
    let mut account = files::read_account(dir).unwrap_or_else(|| AccountFile {
        server: server.as_str().to_string(),
        email: email.to_string(),
        client_id,
        key_format: format as u8,
    });
    account.client_id = client_id;
    account.key_format = format as u8;
    files::write_account(dir, &account)?;
    write_last_client(dir, client_id);
    files::remove(dir, files::PENDING_KEY_FILE)?;
    Ok(())
}

/// What became of a rotation whose outcome this device didn't learn.
pub enum Settled {
    /// No pending key.
    Nothing,
    /// The commit went through: the new key is this device's now, and the
    /// replica must rejoin.
    Adopted {
        client_id: Uuid,
        format: KeyFormat,
        key: EncryptionKey,
    },
    /// It didn't: the pending key was dropped.
    Dropped,
    /// The account still has the old id, but only an abort (it needs the
    /// password) makes that final; the pending key stays.
    NeedsAbort,
    /// Still unknown (the server didn't answer); the pending key stays.
    Unknown(VelvetError),
    /// The pending key file is damaged: it stays where it is, untouched.
    Damaged(String),
}

/// Settles a pending key left by `velvet key rotate` (`encryption.key.pending`).
/// With `password`, aborts first (see [`pending_outcome`]), then asks `me`.
pub async fn settle_pending_key(
    dir: &Path,
    server: &ServerUrl,
    session: &Session,
    password: Option<&str>,
) -> Result<Settled> {
    let p = match files::read_pending_key(dir) {
        Ok(Some(p)) => p,
        Ok(None) => return Ok(Settled::Nothing),
        Err(e) if files::is_damaged_pending_key(&e) => return Ok(Settled::Damaged(e.to_string())),
        Err(e) => return Err(e),
    };
    let api = api(server)?;
    let aborted = match password {
        None => false,
        Some(pw) => match api.rotate_abort(session, pw).await {
            Ok(()) => true,
            Err(e @ VelvetError::Account { .. }) if matches!(&e, VelvetError::Account { code, .. } if code == "wrong_password") =>
            {
                return Err(e.into());
            }
            Err(_) => false,
        },
    };
    let me = api.me(session).await;
    let now = me.as_ref().ok().map(|m| m.client_id);
    match (
        pending_outcome(p.client_id, p.old_client_id, aborted, now),
        me,
    ) {
        (PendingOutcome::Adopt, Ok(m)) => {
            let format = KeyFormat::from_u8(m.key_format)?;
            adopt_key(dir, server, &m.email, p.client_id, format, &p.key)?;
            Ok(Settled::Adopted {
                client_id: p.client_id,
                format,
                key: p.key,
            })
        }
        (PendingOutcome::Drop, _) => {
            files::remove(dir, files::PENDING_KEY_FILE)?;
            Ok(Settled::Dropped)
        }
        (_, Err(e)) => Ok(Settled::Unknown(e)),
        (_, Ok(_)) => Ok(Settled::NeedsAbort),
    }
}

/// Settles a pending key before a sync: whether the replica must rejoin.
/// A rotation that may still be pending blocks the account's writes; on a
/// terminal it is dropped (after the password), else the way to drop it is
/// printed.
pub async fn settle_for_sync(dir: &Path, server: &ServerUrl, session: &Session) -> Result<bool> {
    let mut settled = settle_pending_key(dir, server, session, None).await?;
    if matches!(settled, Settled::NeedsAbort) {
        if prompt::stdin_is_terminal() {
            eprintln!(
                "Your last `velvet key rotate` didn't finish, and it blocks this account's changes from syncing: dropping it."
            );
            let password = prompt::secret("Password: ")?;
            settled = settle_pending_key(dir, server, session, Some(&password)).await?;
        } else {
            eprintln!("warning: {ROTATION_NEEDS_ABORT}");
            return Ok(false);
        }
    }
    Ok(match settled {
        Settled::Adopted { .. } => {
            eprintln!("{ROTATION_FINISHED}");
            true
        }
        Settled::Dropped => {
            eprintln!(
                "Your last `velvet key rotate` didn't go through: this device keeps its key."
            );
            false
        }
        Settled::NeedsAbort => {
            eprintln!("warning: {ROTATION_NEEDS_ABORT}");
            false
        }
        Settled::Unknown(e) => {
            eprintln!("warning: {ROTATION_UNKNOWN} ({e})");
            false
        }
        Settled::Damaged(why) => {
            eprintln!("warning: {why}. Syncing with the saved key. {DAMAGED_PENDING_HELP}");
            false
        }
        Settled::Nothing => false,
    })
}

const DAMAGED_PENDING_HELP: &str = "Run `velvet key rotate --abort` to drop the rotation and set the file aside as encryption.key.pending.damaged.";

const ROTATION_FINISHED: &str =
    "Your last `velvet key rotate` went through: this device now uses the new key.";
const ROTATION_UNKNOWN: &str = "Your last `velvet key rotate` hasn't settled yet (the server didn't say whether it went through); its new key is kept on this device until it does.";
const ROTATION_NEEDS_ABORT: &str = "Your last `velvet key rotate` didn't finish. Run `velvet key rotate --abort` (it asks for your password) to drop it: until then this device's changes can't sync.";

/// The replica's rejoin onto the history of a key adopted from a pending
/// rotation: what it did with this device's changes.
async fn finish_adopted(
    engine: &Engine,
    s: &Signed,
    client_id: Uuid,
    format: KeyFormat,
    key: &EncryptionKey,
) -> Result<Replayed> {
    let cfg = SyncConfig::session(&s.server, &s.session, client_id, key, format, false);
    let moved = engine.rejoin(cfg).await.map_err(|e| {
        anyhow!("{ROTATION_FINISHED} It couldn't sync yet: {e}. Run `velvet sync --rejoin`.")
    })?;
    Ok(Replayed::from(&moved))
}

fn report_adopted(json: bool, replayed: Replayed) -> Result<()> {
    if json {
        return print_json(&serde_json::json!({
            "finished_earlier_rotation": true,
            "applied": replayed.applied,
            "left_out": replayed.left_out,
        }));
    }
    replayed.print();
    println!("{ROTATION_FINISHED}");
    Ok(())
}

/// `velvet key rotate [--yes]` (the spec's "Key rotation", run by
/// [`velvet_core::rotation`]):
/// 1. syncs this device under the old key, then [`rotation::prepare`]
///    uploads the account's tasks under a new key to the pending client id;
/// 2. saves the new key as `encryption.key.pending`, shows its words, then
///    [`rotation::commit`];
/// 3. makes the new key this device's and moves this replica to the new
///    history (a rejoin: nothing of this device's is lost).
///
/// This device's own replica isn't touched before the commit, so any
/// failure before it leaves the old key and the session working; the
/// pending rotation is dropped (`rotate/abort`). If the commit's outcome
/// stays unknown the pending key stays, and the next `velvet sync`, `velvet key
/// rotate` or `velvet key rotate --abort` settles it ([`settle_pending_key`]).
pub async fn key_rotate(engine: &Engine, dir: &Path, json: bool, yes: bool) -> Result<()> {
    if env("VELVET_KEY").is_some() {
        bail!("Unset VELVET_KEY first: after the rotation it would override the new key.");
    }
    let s = signed(dir)?;
    s.device_only()?;
    let mut password = None;
    let mut settled = settle_pending_key(dir, &s.server, &s.session, None).await?;
    if matches!(settled, Settled::NeedsAbort) {
        eprintln!(
            "Your last `velvet key rotate` didn't finish: dropping it first (the server waits for that)."
        );
        let pw = prompt::secret("Password: ")?;
        settled = settle_pending_key(dir, &s.server, &s.session, Some(&pw)).await?;
        password = Some(pw);
    }
    match settled {
        Settled::Nothing | Settled::Dropped => {}
        Settled::Adopted {
            client_id,
            format,
            key,
        } => {
            let replayed = finish_adopted(engine, &s, client_id, format, &key).await?;
            report_adopted(json, replayed)?;
            if !json {
                println!(
                    "Nothing else changed: run `velvet key rotate` again to replace it once more."
                );
            }
            return Ok(());
        }
        Settled::NeedsAbort => bail!("{ROTATION_UNKNOWN} Run `velvet key rotate --abort`."),
        Settled::Unknown(e) => bail!("{ROTATION_UNKNOWN} Try again when the server answers ({e})."),
        Settled::Damaged(why) => bail!("{why}. {DAMAGED_PENDING_HELP}"),
    }
    let me = s.me(dir).await?;
    if files::read_account(dir).is_some_and(|a| a.client_id != me.client_id) {
        bail!(
            "This account's encryption key was replaced on another device. Run `velvet login` with the new key."
        );
    }
    let old_format = KeyFormat::from_u8(me.key_format)?;
    let old_key = local_key(dir)?;
    eprintln!("{ROTATE_EXPLAIN}");
    if !prompt::confirm("Replace the encryption key?", yes)? {
        bail!("Nothing changed. To replace the key, confirm, or pass `--yes`.");
    }
    let password = match password {
        Some(p) => p,
        None => prompt::secret("Password: ")?,
    };
    // The rotation revokes every token, Taskwarrior's too.
    let taskwarrior_out = s
        .api
        .sessions(&s.session)
        .await
        .is_ok_and(|l| l.iter().any(is_taskwarrior));
    let old = |avoid_snapshots| {
        SyncConfig::session(
            &s.server,
            &s.session,
            me.client_id,
            &old_key,
            old_format,
            avoid_snapshots,
        )
    };
    let prepared = rotation::prepare(engine, &s.api, &s.session, &password, &old(false)).await;
    // A rotation left pending (begun here or elsewhere) blocked the first
    // sync's writes; a new one would replace it anyway.
    if matches!(
        &prepared,
        Ok(rotation::Prepared {
            dropped_earlier: true,
            ..
        })
    ) || matches!(&prepared, Err(e) if e.dropped_earlier)
    {
        eprintln!(
            "Another key replacement was pending (started on this device or another, and never finished): dropping it first."
        );
    }
    let read = |e: VelvetError| s.err(dir, e).context("couldn't read this account's tasks");
    let pending_key = match prepared {
        Ok(p) => p.pending,
        Err(e) => {
            use rotation::PrepareStage as Stage;
            return Err(match e.stage {
                Stage::Sync => s
                    .err(dir, e.error)
                    .context("couldn't sync this device first"),
                Stage::DropEarlier | Stage::Begin => s.err(dir, e.error),
                Stage::Read => read(e.error),
                // `prepare` aborted it already.
                Stage::ReadAfterBegin => not_replaced(e.aborted, read(e.error)),
                Stage::Upload => not_replaced(e.aborted, e.error.into()),
            });
        }
    };
    let pending = pending_key.client_id;
    let new_key = pending_key.key.clone();
    // Kept on disk from before the commit until its outcome is known: the
    // server's tasks are under this key once it goes through.
    let saved = files::write_pending_key(dir, &pending_key);
    if let Err(e) = saved {
        let _ = files::remove(dir, files::PENDING_KEY_FILE);
        return Err(s.not_replaced(&password, e).await);
    }
    let words = new_key.to_words();
    // Shown before the commit (on stderr with --json, which keeps stdout
    // for the JSON).
    if json {
        eprintln!("{SAVE_THESE}\n\n{words}\n");
    } else {
        println!("{SAVE_THESE}");
        println!();
        println!("{words}");
        println!();
    }
    let format = match rotation::commit(&s.api, &s.session, &password, &pending_key).await {
        Committed::Done(f) => f,
        Committed::Unknown(e) if rotation::is_other_client_id(&e) => bail!(
            "The server moved the account to a client id this device didn't upload to. {ROTATION_UNKNOWN}"
        ),
        Committed::Dropped(e) => {
            files::remove(dir, files::PENDING_KEY_FILE)?;
            bail!(
                "{e}. The key wasn't replaced: this device keeps the old key (the new words shown above aren't used). Run `velvet key rotate` to try again."
            );
        }
        Committed::Unknown(e) => bail!(
            "Couldn't tell whether the key was replaced ({e}). {ROTATION_UNKNOWN} Run `velvet sync` to finish it."
        ),
    };
    adopt_key(dir, &s.server, &me.email, pending, format, &new_key)?;
    // Its token is gone.
    if let Err(e) = files::remove(dir, files::TASKWARRIOR_FILE) {
        eprintln!("warning: {e}");
    }
    let cfg = SyncConfig::session(&s.server, &s.session, pending, &new_key, format, false);
    let moved = engine.rejoin(cfg).await.map(|o| Replayed::from(&o));
    let moved = moved.map_err(|e| {
        anyhow!(
            "The key was replaced, but this device couldn't switch to it yet: {e}. Run `velvet sync --rejoin`."
        )
    })?;
    if json {
        if taskwarrior_out {
            eprintln!("{TASKWARRIOR_ROTATED}");
        }
        return print_json(&serde_json::json!({
            "client_id": pending,
            "key_format": format as u8,
            "words": words,
            "applied": moved.applied,
            "left_out": moved.left_out,
        }));
    }
    moved.print();
    println!(
        "Replaced the encryption key. Your other devices are signed out: sign in on each with the new words."
    );
    if taskwarrior_out {
        println!("{TASKWARRIOR_ROTATED}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrong_credentials_wording_follows_info() {
        let server = "The email address or password is wrong.";
        assert_eq!(wrong_credentials_text(true, server), CONFIRM_OR_PASSWORD);
        assert_eq!(
            CONFIRM_OR_PASSWORD,
            "Couldn't sign in. Check your password, or confirm your email first."
        );
        assert_eq!(wrong_credentials_text(false, server), server);
    }

    #[test]
    fn changes_added_counts() {
        assert_eq!(
            changes_added(1),
            "1 change from this device was added after the key change."
        );
        assert_eq!(
            changes_added(3),
            "3 changes from this device were added after the key change."
        );
    }

    #[test]
    fn changes_left_out_counts() {
        assert_eq!(
            changes_left_out(1),
            "1 change from this device wasn't added: the account has a newer version, or deleted it."
        );
        assert_eq!(
            changes_left_out(3),
            "3 changes from this device weren't added: the account has newer versions, or deleted them."
        );
    }

    /// `rejected_why` against a canned account API: `me` (unverified, the
    /// same client id), `info` and `sessions` (the caller's scopes).
    fn rejected_with(email_confirmation: bool, scopes: &str) -> String {
        let e = VelvetError::SyncRejected("the server answered 403".into());
        refused_with(e, "null", email_confirmation, scopes)
    }

    /// The same for the error `e`, with `billing` in `me`.
    fn refused_with(
        e: VelvetError,
        billing: &str,
        email_confirmation: bool,
        scopes: &str,
    ) -> String {
        let billing = billing.to_string();
        let id = Uuid::new_v4();
        let scopes = scopes.to_string();
        let url = velvet_core::test_support::http_server(move |path| {
            let body = if path.ends_with("/me") {
                format!(
                    r#"{{"email":"e@example.test","email_verified":false,"client_id":"{id}","key_format":2,"billing":{billing}}}"#
                )
            } else if path.ends_with("/info") {
                format!(
                    r#"{{"signup":"open","smtp":false,"email_confirmation":{email_confirmation},"version":"t"}}"#
                )
            } else {
                format!(
                    r#"[{{"id":1,"kind":"token","name":"agent","scopes":{scopes},"created_ms":0,"last_used_ms":0,"expires_ms":null,"current":true}}]"#
                )
            };
            format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
        });
        let server = ServerUrl::parse(&url).unwrap();
        let session = Session::new("a".repeat(43)).unwrap();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let dir = tempfile::tempdir().unwrap();
            let engine = Engine::open_sqlite(
                dir.path().into(),
                velvet_core::engine::EngineConfig::local(),
            )
            .await
            .unwrap();
            rejected_why(&engine, &server, &session, id, e)
                .await
                .to_string()
        })
    }

    #[test]
    fn unverified_means_unconfirmed_only_where_confirmation_is_required() {
        const CONFIRM: &str =
            "Confirm your email to start syncing. Your tasks are safe on this device.";
        // No email on the server: every account is unverified.
        let no_sync = rejected_with(false, r#"["account:read"]"#);
        assert!(no_sync.contains("sync scope"), "{no_sync}");
        assert!(!no_sync.contains(CONFIRM));
        let other = rejected_with(false, r#"["sync","account:read"]"#);
        assert_eq!(other, "sync rejected: the server answered 403");
        assert_eq!(rejected_with(true, r#"["sync","account:read"]"#), CONFIRM);
    }

    #[test]
    fn without_a_subscription_it_says_what_the_server_says() {
        let e = VelvetError::NotSubscribed;
        let billing = r#"{"sync":"off","sync_message":"Sync is paused.","page":"https://x.test/"}"#;
        let said = refused_with(e.clone(), billing, true, r#"["sync"]"#);
        assert_eq!(said, "Sync is paused. https://x.test/");
        for billing in ["null", r#"{"sync":"on"}"#] {
            let said = refused_with(e.clone(), billing, true, r#"["sync"]"#);
            assert_eq!(said, "The server refused this sync (HTTP 402). Try again.");
        }
    }

    #[test]
    fn join_question_always_offers_rejoin() {
        for recommend in [false, true] {
            let q = join_question(recommend);
            assert!(
                q.contains("--rejoin (same tasks under a new key: keeps this device's changes)"),
                "{q}"
            );
            assert!(q.contains("--merge") && q.contains("--keep-server"));
            assert_eq!(q.contains("(recommended)"), recommend, "{q}");
        }
    }

    #[test]
    fn token_names_scopes_and_expiry() {
        assert_eq!(token_name("  agent ").unwrap(), "agent");
        assert!(token_name(&"é".repeat(100)).is_ok());
        for bad in ["", "   ", &"x".repeat(101)] {
            assert!(token_name(bad).is_err(), "{bad:?}");
        }
        let s = |v: &[&str]| token_scopes(&v.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!(s(&[]).unwrap(), ["sync"]);
        assert_eq!(
            s(&["account:read", "sync", "account:read"]).unwrap(),
            ["sync", "account:read"]
        );
        assert!(
            s(&["admin"])
                .unwrap_err()
                .to_string()
                .contains("unknown scope")
        );
        let now = chrono::DateTime::parse_from_rfc3339("2026-12-11T12:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let la = chrono_tz::America::Los_Angeles;
        assert_eq!(token_expiry(None, &la, now).unwrap(), TokenExpiry::Never);
        assert_eq!(
            token_expiry(Some("30"), &la, now).unwrap(),
            TokenExpiry::Days(30)
        );
        assert_eq!(
            token_expiry(Some(" 90 "), &la, now).unwrap(),
            TokenExpiry::Days(90)
        );
        // A date is the last day it works, in the given zone: it expires as
        // the next day starts there. Today (in Los Angeles) is allowed.
        let at = |s: &str| {
            chrono::DateTime::parse_from_rfc3339(s)
                .unwrap()
                .timestamp_millis()
        };
        assert_eq!(
            token_expiry(Some("2027-01-31"), &la, now).unwrap(),
            TokenExpiry::At(at("2027-02-01T08:00:00Z"))
        );
        assert_eq!(
            token_expiry(Some("2026-12-11"), &la, now).unwrap(),
            TokenExpiry::At(at("2026-12-12T08:00:00Z"))
        );
        for bad in ["45", "2027-1-31", "tomorrow"] {
            let e = token_expiry(Some(bad), &la, now).unwrap_err().to_string();
            assert!(e.contains("--expires takes 30, 90 or a date"), "{bad}: {e}");
        }
        let e = token_expiry(Some("2026-12-10"), &la, now).unwrap_err();
        assert_eq!(e.to_string(), velvet_core::account::EXPIRY_DATE_PAST);
    }

    #[test]
    fn a_paired_join_question_asks_for_a_new_code() {
        for recommend in [false, true] {
            let q = join_question_paired(recommend);
            assert!(
                q.contains("make a new setup code (this one is used up)")
                    || q.contains("Make a new setup code (this one is used up)"),
                "{q}"
            );
            assert!(q.contains("--rejoin (same tasks under a new key"), "{q}");
            assert_eq!(q.contains("(recommended)"), recommend, "{q}");
        }
        // The login wording is unchanged.
        assert!(join_question(false).contains(": rerun `velvet login` with --rejoin"));
        assert!(join_question(true).contains(". Rerun `velvet login` with --rejoin"));
    }

    #[test]
    fn device_name_is_at_most_100_characters() {
        let name = default_device_name();
        assert!(name.starts_with("velvet CLI on "), "{name}");
        assert!(name.chars().count() <= 100);
    }
}

#[cfg(test)]
mod other_account_rule_tests {
    use super::asks_about_other_account as asks;
    use uuid::Uuid;

    #[test]
    fn rule_matrix() {
        let (u1, u2, c1, c2) = (
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
        );
        // Nothing local, or never synced: never.
        assert!(!asks(false, Some(u1), Some(c1), Some(u2), c2, false));
        assert!(!asks(true, None, None, Some(u2), c2, false));
        // Uids known on both sides decide, whatever the client ids.
        assert!(asks(true, Some(u1), Some(c1), Some(u2), c1, false));
        assert!(!asks(true, Some(u1), Some(c1), Some(u1), c2, false));
        // No uid from the server, or none stored: the client id decides.
        assert!(!asks(true, Some(u1), Some(c1), None, c1, false));
        assert!(asks(true, Some(u1), Some(c1), None, c2, false));
        assert!(!asks(true, None, Some(c1), Some(u2), c1, false));
        assert!(asks(true, None, Some(c1), Some(u2), c2, false));
        assert!(asks(true, None, Some(c1), None, c2, false));
        // Same email on the same server, no uid to compare: a key replacement
        // elsewhere changed the client id, not the account.
        assert!(!asks(true, None, Some(c1), None, c2, true));
        assert!(!asks(true, Some(u1), Some(c1), None, c2, true));
        assert!(!asks(true, None, Some(c1), Some(u2), c2, true));
        // Uids known on both sides still decide.
        assert!(asks(true, Some(u1), Some(c1), Some(u2), c2, true));
    }
}
