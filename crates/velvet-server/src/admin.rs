//! The operator CLI, `velvet-server admin <command>`: works on the databases
//! in `DATA_DIR` directly, so no running server is needed, and it is safe
//! next to one (both databases are SQLite in WAL mode; writes wait for each
//! other through SQLite's locking and busy timeout).
//!
//! - `create-user <email>`: an account with no password, and a set-password
//!   link for its owner (a reset link, which also confirms the address).
//! - `invite [--expires <days>]`: an invite link (`SIGNUP=invite`), or the
//!   signup link (`SIGNUP=open`).
//! - `reset-link <email>`: a password reset link to pass on.
//! - `second-step-off <email>`: turns two-step sign-in off, for someone who lost
//!   their app and their recovery codes. Make sure it is them first.
//! - `disable <email>`, `enable <email>`.
//! - `delete <email> --yes`: purges the account's sync data, then deletes it.
//!   Its subscription is cancelled first.
//! - `comp <email>`: a free subscription, for good.
//! - `list`: every account. ACCOUNT ID goes into a Stripe customer's metadata
//!   (`velvet_account`) to link one made in the dashboard.
//! - `billing-refresh`: asks Stripe again what every account has paid for.
//! - `waiting`: how many people asked to hear when it opens, by country.
//! - `tell-waiting <country> --postal <address>`: emails those of one country
//!   that it is sold there now, and deletes their addresses.
//! - `orphans`: client ids in the sync database no account owns. Deletes
//!   nothing.

use std::fmt::Display;
use std::io::Write;

use chrono::{TimeZone, Utc};
use uuid::Uuid;

use crate::accounts::api::new_client_id;
use crate::accounts::db::{Account, DbError, EmailPurpose};
use crate::accounts::rotation::{lock_account, purge_and_delete};
use crate::accounts::secret::{dummy_hash, normalize_email, normalize_new_email};
use crate::billing::Comped;
use crate::{AppState, Config, SignupMode, VelvetServer, billing, mail, ms, now_ms};

const USAGE: &str = "usage: velvet-server admin <command>
  create-user <email>
  invite [--expires <days>]
  reset-link <email>
  second-step-off <email>
  disable <email>
  enable <email>
  delete <email> --yes
  comp <email>
  list
  billing-refresh
  waiting
  tell-waiting <country> --postal <address>
  orphans";

/// Runs one command (`args` are the words after `admin`) on the databases in
/// `cfg.data_dir`, writing its output to `out`. The error is the message
/// for the operator. Drives its own runtime: call it outside one (or from a
/// blocking thread).
pub fn run(args: &[String], cfg: &Config, out: &mut impl Write) -> Result<(), String> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("starting the runtime failed: {e}"))?;
    runtime.block_on(command(args, cfg, out))
}

async fn command(args: &[String], cfg: &Config, out: &mut impl Write) -> Result<(), String> {
    let Some((name, rest)) = args.split_first() else {
        return Err(USAGE.into());
    };
    let service = VelvetServer::new(cfg.clone())?;
    let state = &*service.state;
    match name.as_str() {
        "create-user" => {
            let a = Parsed::new(rest, &[], &[])?;
            create_user(state, out, a.one_positional()?).await
        }
        "invite" => {
            let a = Parsed::new(rest, &["--expires"], &[])?;
            a.no_positional()?;
            invite(state, out, a.value("--expires")).await
        }
        "reset-link" => {
            let a = Parsed::new(rest, &[], &[])?;
            reset_link(state, out, a.one_positional()?).await
        }
        "second-step-off" => {
            let a = Parsed::new(rest, &[], &[])?;
            second_step_off(state, out, a.one_positional()?).await
        }
        "disable" | "enable" => {
            let a = Parsed::new(rest, &[], &[])?;
            let account = find(state, a.one_positional()?).await?;
            let disable = name == "disable";
            state
                .db
                .set_disabled(account.id, disable)
                .await
                .map_err(failed)?;
            let done = if disable { "Disabled" } else { "Enabled" };
            say(out, format!("{done} {}.", account.email))
        }
        "delete" => {
            let a = Parsed::new(rest, &[], &["--yes"])?;
            delete(state, out, a.one_positional()?, a.has("--yes")).await
        }
        "list" => {
            Parsed::new(rest, &[], &[])?.no_positional()?;
            list(state, out).await
        }
        "comp" => {
            let a = Parsed::new(rest, &[], &[])?;
            comp(state, out, a.one_positional()?).await
        }
        "billing-refresh" => {
            Parsed::new(rest, &[], &[])?.no_positional()?;
            billing_refresh(state, out).await
        }
        "waiting" => {
            Parsed::new(rest, &[], &[])?.no_positional()?;
            for (country, n) in state.db.waiting_counts().await.map_err(failed)? {
                say(out, format!("{country}  {n}"))?;
            }
            Ok(())
        }
        "tell-waiting" => {
            let a = Parsed::new(rest, &["--postal"], &[])?;
            let country = a.one_positional()?;
            let postal = a.value("--postal").map(str::trim).filter(|p| !p.is_empty());
            let postal = postal.ok_or(
                "--postal: give the postal address of whoever sends this. The email has to name it.",
            )?;
            let (sent, kept) = billing::tell_waiting(state, country, postal).await?;
            say(out, format!("Sent {}.", count(sent, "email")))?;
            match kept {
                0 => Ok(()),
                n => Err(format!("{n} couldn't be sent. Run it again for those.")),
            }
        }
        "orphans" => {
            Parsed::new(rest, &[], &[])?.no_positional()?;
            orphans(state, out).await
        }
        _ => Err(USAGE.into()),
    }
}

async fn create_user(state: &AppState, out: &mut impl Write, email: &str) -> Result<(), String> {
    let email =
        normalize_new_email(email).map_err(|_| format!("{email} isn't an email address."))?;
    // No password matches the dummy hash: the owner sets one with the link.
    let account = match state
        .db
        .create_account(
            &email,
            &dummy_hash(&state.cfg.limits),
            new_client_id(),
            now_ms(),
        )
        .await
    {
        Ok(account) => account,
        Err(DbError::EmailTaken) => return Err(format!("An account with {email} already exists.")),
        Err(e) => return Err(failed(e)),
    };
    let lifetime = state.cfg.limits.set_password_link;
    let link = reset_token(state, &account, lifetime).await?;
    say(
        out,
        format!(
            "Created {}. Set-password link (valid {}): {link}",
            account.email,
            days(lifetime)
        ),
    )
}

async fn invite(
    state: &AppState,
    out: &mut impl Write,
    expires: Option<&str>,
) -> Result<(), String> {
    let web = &state.cfg.web_url;
    match state.cfg.signup {
        SignupMode::Closed => {
            Err("Signup is closed. Set SIGNUP=invite or SIGNUP=open, or use create-user.".into())
        }
        SignupMode::Open => say(out, format!("Signup is open: {web}/#/signup")),
        SignupMode::Invite => {
            let lifetime = match expires {
                None => state.cfg.limits.invite,
                Some(v) => v
                    .trim()
                    .trim_end_matches('d')
                    .parse::<u64>()
                    .ok()
                    .filter(|&n| n > 0)
                    .map(|n| std::time::Duration::from_secs(n * 24 * 60 * 60))
                    .ok_or_else(|| format!("--expires {v}: give a number of days, such as 7."))?,
            };
            let now = now_ms();
            let (_, code) = state
                .db
                .create_invite(None, now + ms(lifetime), now)
                .await
                .map_err(failed)?;
            say(
                out,
                format!(
                    "Invite link (valid {}): {}",
                    days(lifetime),
                    mail::invite_link(web, &code)
                ),
            )
        }
    }
}

async fn reset_link(state: &AppState, out: &mut impl Write, email: &str) -> Result<(), String> {
    let account = find(state, email).await?;
    let lifetime = state.cfg.limits.admin_reset_link;
    let link = reset_token(state, &account, lifetime).await?;
    say(
        out,
        format!(
            "Reset link for {} (valid {}): {link}",
            account.email,
            count(lifetime.as_secs() / (60 * 60), "hour")
        ),
    )
}

async fn delete(
    state: &AppState,
    out: &mut impl Write,
    email: &str,
    yes: bool,
) -> Result<(), String> {
    let account = find(state, email).await?;
    if !yes {
        let billed = match account.billing.customer {
            Some(_) => " and cancels its subscription",
            None => "",
        };
        return Err(format!(
            "delete removes {} and all its tasks for good{billed}. Run it again with --yes to go ahead.",
            account.email
        ));
    }
    // The running server could still start a checkout: its locks are its own.
    let ended = billing::end_for_deletion(state, &account)
        .await
        .map_err(|e| format!("{} wasn't deleted. {}", account.email, e.message()))?;
    // The running server's `sync_writes` locks are in its own process and
    // don't order this against its writes (they only order this against
    // itself); SQLite's locking does. Each
    // purge is one `BEGIN IMMEDIATE` transaction, which waits (busy timeout)
    // for a write in progress to commit, so no write lands half-purged. A
    // write the server lets through between the purges and the account's
    // deletion can still leave rows under the old id: `orphans` lists them.
    let _writes = lock_account(state, account.id).await.map_err(|_| {
        format!(
            "Deleting {} failed (see the error above); run it again.",
            account.email
        )
    })?;
    // Read again under the lock, as the API's delete does.
    let account = find(state, &account.email).await?;
    purge_and_delete(state, &account).await.map_err(|_| {
        format!(
            "Deleting {} failed (see the error above); run it again.",
            account.email
        )
    })?;
    say(out, format!("Deleted {} and its tasks.", account.email))?;
    // Sent here: this process ends before a background send would.
    if let (Some((subject, body)), Some(mailer)) = (ended.mail, &state.mailer) {
        let sent = mailer.send(&account.email, subject, &body).await;
        let done = match sent {
            Ok(()) => "Cancelled its subscription and sent an email about it.",
            Err(_) => "Cancelled its subscription. The email about it couldn't be sent.",
        };
        say(out, done.to_string())?;
    }
    Ok(())
}

async fn list(state: &AppState, out: &mut impl Write) -> Result<(), String> {
    let summaries = state.db.account_summaries().await.map_err(failed)?;
    let yes_no = |b: bool| if b { "yes" } else { "no" }.to_string();
    let mut rows = vec![
        [
            "EMAIL",
            "VERIFIED",
            "CLIENT ID",
            "SESSIONS",
            "LAST SYNC",
            "ACCOUNT ID",
        ]
        .map(String::from),
    ];
    for s in summaries {
        let last = s
            .last_used_ms
            .and_then(|t| Utc.timestamp_millis_opt(t).single())
            .map_or_else(
                || "-".to_string(),
                |t| t.format("%Y-%m-%d %H:%M UTC").to_string(),
            );
        rows.push([
            s.account.email,
            yes_no(s.account.email_verified),
            s.account.client_id.to_string(),
            s.sessions.to_string(),
            last,
            s.account.uid.to_string(),
        ]);
    }
    let mut widths = [0; 6];
    for row in &rows {
        for (w, cell) in widths.iter_mut().zip(row) {
            *w = (*w).max(cell.chars().count());
        }
    }
    for row in &rows {
        let line: Vec<String> = row
            .iter()
            .zip(widths)
            .map(|(cell, w)| format!("{cell:<w$}"))
            .collect();
        say(out, line.join("  ").trim_end().to_string())?;
    }
    Ok(())
}

async fn second_step_off(
    state: &AppState,
    out: &mut impl Write,
    email: &str,
) -> Result<(), String> {
    let account = find(state, email).await?;
    let email = &account.email;
    let was_on = state
        .db
        .remove_second_step(account.id)
        .await
        .map_err(failed)?;
    if !was_on {
        return say(out, format!("Two-step sign-in is already off for {email}."));
    }
    say(out, format!("Turned two-step sign-in off for {email}."))?;
    // Waited for: this process ends right after.
    if let Some(mailer) = &state.mailer {
        let (subject, body) = mail::second_step_off();
        if mailer.send(email, subject, &body).await.is_err() {
            return say(out, "The email that tells them couldn't be sent.".into());
        }
    }
    Ok(())
}

async fn comp(state: &AppState, out: &mut impl Write, email: &str) -> Result<(), String> {
    let service = state.billing.as_ref().ok_or("Billing is off.")?;
    let account = find(state, email).await?;
    let email = &account.email;
    let done = billing::comp(state, service, &account)
        .await
        .map_err(|e| format!("{email} didn't get a free subscription: {e}"))?;
    match done {
        Comped::Now => say(out, format!("{email} now syncs for free.")),
        Comped::Already => say(out, format!("{email} already syncs for free.")),
        Comped::Pays => Err(format!(
            "{email} has a trial or a paid subscription. Cancel it in Stripe first."
        )),
    }
}

async fn billing_refresh(state: &AppState, out: &mut impl Write) -> Result<(), String> {
    let service = state.billing.as_ref().ok_or("Billing is off.")?;
    let (asked, failed) = billing::refresh_due(state, service, i64::MAX)
        .await
        .map_err(|e| format!("asking Stripe stopped: {e}"))?;
    say(
        out,
        format!(
            "Asked about {}; {failed} failed.",
            count(asked as u64, "account")
        ),
    )
}

async fn orphans(state: &AppState, out: &mut impl Write) -> Result<(), String> {
    let storage = state.sync_storage.clone();
    let clients = tokio::task::spawn_blocking(move || storage.client_ids())
        .await
        .map_err(failed)?
        .map_err(|e| format!("reading the sync database failed: {e:#}"))?;
    let known = state.db.known_client_ids().await.map_err(failed)?;
    let orphans: Vec<Uuid> = clients.into_iter().filter(|c| !known.contains(c)).collect();
    for id in &orphans {
        say(out, id.to_string())?;
    }
    say(
        out,
        format!(
            "{} orphaned client id{}",
            orphans.len(),
            plural(orphans.len() as u64)
        ),
    )
}

/// The account with `email`, or an error naming it.
async fn find(state: &AppState, email: &str) -> Result<Account, String> {
    state
        .db
        .account_by_email(email)
        .await
        .map_err(failed)?
        .ok_or_else(|| {
            let shown = normalize_email(email).unwrap_or_else(|_| email.trim().to_string());
            format!("No account with {shown}.")
        })
}

/// A new reset link for `account`, valid for `lifetime`.
async fn reset_token(
    state: &AppState,
    account: &Account,
    lifetime: std::time::Duration,
) -> Result<String, String> {
    let now = now_ms();
    let (_, token) = state
        .db
        .create_email_token(account.id, EmailPurpose::Reset, now + ms(lifetime), now)
        .await
        .map_err(failed)?;
    Ok(mail::reset_link(&state.cfg.web_url, &token))
}

fn days(d: std::time::Duration) -> String {
    count(d.as_secs() / (24 * 60 * 60), "day")
}

/// `7 days`, `1 day`.
fn count(n: u64, unit: &str) -> String {
    format!("{n} {unit}{}", plural(n))
}

fn plural(n: u64) -> &'static str {
    if n == 1 { "" } else { "s" }
}

fn failed(e: impl Display) -> String {
    format!("the database failed: {e}")
}

fn say(out: &mut impl Write, line: String) -> Result<(), String> {
    writeln!(out, "{line}").map_err(|e| format!("writing the output failed: {e}"))
}

/// A command's arguments: positionals, flags with a value (`valued`) and
/// flags without (`switches`). Anything else is an error.
struct Parsed<'a> {
    positional: Vec<&'a str>,
    values: Vec<(&'a str, &'a str)>,
    switches: Vec<&'a str>,
}

impl<'a> Parsed<'a> {
    fn new(args: &'a [String], valued: &[&str], switches: &[&str]) -> Result<Parsed<'a>, String> {
        let mut parsed = Parsed {
            positional: Vec::new(),
            values: Vec::new(),
            switches: Vec::new(),
        };
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            let arg = arg.as_str();
            if valued.contains(&arg) {
                let value = args.next().ok_or_else(|| format!("{arg} needs a value."))?;
                parsed.values.push((arg, value.as_str()));
            } else if switches.contains(&arg) {
                parsed.switches.push(arg);
            } else if arg.starts_with("--") {
                return Err(format!("Unknown option {arg}.\n{USAGE}"));
            } else {
                parsed.positional.push(arg);
            }
        }
        Ok(parsed)
    }

    fn one_positional(&self) -> Result<&'a str, String> {
        match self.positional[..] {
            [one] => Ok(one),
            _ => Err(USAGE.into()),
        }
    }

    fn no_positional(&self) -> Result<(), String> {
        if self.positional.is_empty() {
            Ok(())
        } else {
            Err(USAGE.into())
        }
    }

    fn value(&self, flag: &str) -> Option<&'a str> {
        self.values
            .iter()
            .rev()
            .find(|(f, _)| *f == flag)
            .map(|(_, v)| *v)
    }

    fn has(&self, switch: &str) -> bool {
        self.switches.contains(&switch)
    }
}
