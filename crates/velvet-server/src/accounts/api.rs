//! The account API, `<prefix>/account/api/*`: JSON in and out, bodies at most
//! 16 KiB.
//!
//! Callers authenticate with `Authorization: Bearer <session token>`
//! ([`caller`]); a token session also needs the scope each call names.
//! Changing the password needs a device session and the current password.
//! Errors are `{"error": "<code>", "message": "<text>"}` ([`ApiError`]).
//!
//! Argon2 runs on blocking threads. Sign-in for an unknown address verifies
//! against a dummy hash of the same cost, so it takes as long as a wrong
//! password.
//!
//! Email (with SMTP): signup mails a verification link, `reset/request` a
//! reset link (to verified addresses only); mail is sent in the background.
//! While confirmation is on ([`AppState::confirmation_on`]), an unconfirmed
//! account's sessions and decoys (signup with a taken address) get `403
//! email_unconfirmed` everywhere but `logout` and `verify/resend`, and
//! signing in to an unconfirmed account answers as a wrong password.

use std::net::{IpAddr, Ipv6Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::extract::{ConnectInfo, Path, Request, State};
use axum::http::request::Parts;
use axum::http::{Extensions, HeaderMap, HeaderValue, StatusCode, header};
use axum::middleware;
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use ring::rand::{SecureRandom, SystemRandom};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::json;
use tokio::sync::OwnedRwLockReadGuard;
use tracing::error;
use uuid::Uuid;

use super::db::{Account, DbError, EmailPurpose, Lookup, Session, SessionKind};
use super::scopes::Scopes;
use super::secret::{
    MAX_EMAIL_BYTES, check_name, check_password_rules, hash_password, normalize_email,
    normalize_new_email, verify_password,
};
use super::{pairing, passkeys, rotation, second_step};
use crate::billing;
use crate::config::SignupMode;
use crate::gate::json_response;
use crate::signout::{Notice, session_ids};
use crate::{AppState, mail, ms};

/// Most bytes in a request body.
pub const MAX_BODY: usize = 16 * 1024;

/// The key format every account is on; re-exported so the handlers (and
/// `rotation`) answer with it without reaching into `db`.
pub(crate) use super::db::KEY_FORMAT;

pub(super) const MINUTE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(60 * 60);
const DAY: Duration = Duration::from_secs(24 * 60 * 60);
const DAY_MS: i64 = 24 * 60 * 60 * 1000;

/// The routes, relative to `<prefix>/account/api`; `billing/*` with `billing`.
pub(crate) fn router(billing: bool) -> Router<Arc<AppState>> {
    let router = if billing {
        Router::new()
            .route("/billing/plan", get(billing::plan))
            .route("/billing/checkout", post(billing::checkout))
            .route("/billing/portal", post(billing::portal))
            .route("/billing/cancel", post(billing::cancel))
            .route("/billing/cancel/request", post(billing::cancel_request))
            .route("/billing/withdraw", post(billing::withdraw))
            .route("/billing/waiting", post(billing::wait))
            .route("/billing/waiting/confirm", post(billing::wait_confirm))
            .route("/billing/waiting/remove", post(billing::wait_remove))
    } else {
        Router::new()
    };
    router
        .route("/info", get(info))
        .route("/signup", post(signup))
        .route("/login", post(login))
        .route("/logout", post(logout))
        .route("/me", get(me))
        .route("/sessions", get(sessions))
        .route("/sessions/{id}", delete(revoke))
        .route("/tokens", post(tokens))
        .route("/password", post(password))
        .route("/password/check", post(password_check))
        .route("/second-step", get(second_step::status))
        .route("/second-step/app", post(second_step::app))
        .route("/second-step/app/confirm", post(second_step::confirm))
        .route(
            "/second-step/recovery-codes",
            post(second_step::recovery_codes),
        )
        .route("/second-step/off", post(second_step::off))
        .route("/second-step/passkeys", post(passkeys::add))
        .route("/second-step/passkeys/confirm", post(passkeys::confirm))
        .route("/second-step/passkeys/remove", post(passkeys::remove))
        .route("/login/second-step", post(login_options))
        .route("/verify", post(verify_email))
        .route("/verify/resend", post(resend))
        .route("/reset/request", post(reset_request))
        .route("/reset/confirm", post(reset_confirm))
        .route("/pair", post(pairing::create))
        .route("/pair/join", post(pairing::join))
        .route("/pair/wait", post(pairing::wait))
        .route("/pair/status", post(pairing::status))
        .route("/pair/approve", post(pairing::approve))
        .route("/pair/deny", post(pairing::deny))
        .route("/rotate/begin", post(rotation::begin))
        .route("/rotate/commit", post(rotation::commit))
        .route("/rotate/abort", post(rotation::abort))
        .route("/delete", post(rotation::delete))
        // Answers hold tokens and account details.
        .layer(middleware::map_response(crate::sync::api::no_store))
}

/// An error answer: `{"error": code, "message": ...}`, plus `scope` for
/// `missing_scope` and `Retry-After` for `rate_limited`.
#[derive(Debug)]
pub(crate) struct ApiError {
    status: StatusCode,
    code: &'static str,
    scope: Option<&'static str>,
    retry_after: Option<u64>,
}

impl ApiError {
    pub(crate) fn new(status: StatusCode, code: &'static str) -> ApiError {
        ApiError {
            status,
            code,
            scope: None,
            retry_after: None,
        }
    }

    /// The text for this error.
    pub(crate) fn message(&self) -> &'static str {
        message(self.code)
    }

    pub(crate) fn internal() -> ApiError {
        ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "internal")
    }
}

/// The message for each error code.
fn message(code: &str) -> &'static str {
    match code {
        "signed_out" => "Not signed in, or the session was revoked.",
        "missing_scope" => "This token lacks the scope this call needs.",
        "device_required" => "This needs a signed-in device, not a token.",
        "wrong_password" => "The password is wrong.",
        "wrong_credentials" => "The email address or password is wrong.",
        "second_step_required" => "This account has two-step sign-in on.",
        "wrong_code" => "That code isn't right.",
        "wrong_passkey" => "That passkey didn't work.",
        "passkey_refused" => "That passkey couldn't be added.",
        "passkeys_unavailable" => "This server's address doesn't allow passkeys.",
        "too_many_codes" => "Too many wrong codes. Use a recovery code, or try again tomorrow.",
        "setup_expired" => "This setup has expired. Start again.",
        "second_step_off" => "Two-step sign-in is off.",
        "account_disabled" => "This account is disabled.",
        "signup_closed" => "This server doesn't take signups.",
        "invite_invalid" => "The invite code is missing, used or expired.",
        "email_taken" => "An account already has this email address.",
        "email_invalid" => "That isn't an email address.",
        "name_invalid" => "The name must be 1 to 100 characters.",
        "password_too_short" => "The password is too short.",
        "password_too_long" => "The password is too long.",
        "unknown_scope" => "Unknown scope.",
        "scope_exceeds_caller" => "A token can't have scopes its creator lacks.",
        "expiry_exceeds_caller" => "A token can't outlive the token that creates it.",
        "expires_invalid" => "Expiry must be 30 or 90 days, or a future time.",
        "rate_limited" => "Too many tries. Wait and try again.",
        "not_found" => "Not found.",
        "email_unconfirmed" => "Confirm your email address first.",
        "pairing_gone" => "This setup code has expired. Make a new one.",
        "pairing_used" => {
            "Another device used this code. On your other device, choose Don't link, then make a new code."
        }
        "pairing_approved" => "The device is linked already. Sign it out in Settings.",
        "key_changed" => "The encryption key was replaced meanwhile. Make a new code.",
        "no_rotation" => "No key replacement is in progress for this device.",
        "rotation_incomplete" => "Upload the tasks under the new key first.",
        "token_invalid" => "The link is invalid, used or expired.",
        "body_too_large" => "The request body is too large.",
        "bad_request" => "The request body isn't valid JSON for this call.",
        "already_open" => "Velvet Tasks Sync is open in your country now.",
        "already_subscribed" => "This account already has a subscription.",
        "code_invalid" => "This link can't be used any more.",
        "no_subscription" => "This account has no subscription.",
        "billing_unavailable" => "Billing can't be reached. Try again later.",
        "mail_failed" => "The email couldn't be sent. Try again later.",
        "busy" => "The server is busy. Try again in a few seconds.",
        _ => "The server failed.",
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let mut body = json!({ "error": self.code, "message": message(self.code) });
        if let Some(scope) = self.scope {
            body["scope"] = json!(scope);
        }
        let mut resp = json_response(self.status, body);
        if let Some(secs) = self.retry_after {
            resp.headers_mut()
                .insert(header::RETRY_AFTER, HeaderValue::from(secs));
        }
        resp
    }
}

impl From<DbError> for ApiError {
    fn from(e: DbError) -> ApiError {
        match e {
            DbError::EmailTaken => ApiError::new(StatusCode::CONFLICT, "email_taken"),
            DbError::EmailInvalid => ApiError::new(StatusCode::BAD_REQUEST, "email_invalid"),
            DbError::InviteInvalid => ApiError::new(StatusCode::FORBIDDEN, "invite_invalid"),
            DbError::Other(e) => {
                error!(error = %e, "account API: database failed");
                ApiError::internal()
            }
        }
    }
}

pub(crate) type ApiResult = Result<Response, ApiError>;

/// The authenticated caller.
pub(crate) struct Caller {
    pub(crate) session: Session,
    pub(crate) account: Account,
}

impl Caller {
    /// `403 missing_scope` unless the session has `scope` (one scope).
    pub(crate) fn need(&self, scope: Scopes) -> Result<(), ApiError> {
        if self.session.scopes.contains(scope) {
            return Ok(());
        }
        Err(ApiError {
            scope: scope.names().first().copied(),
            ..ApiError::new(StatusCode::FORBIDDEN, "missing_scope")
        })
    }
}

/// Any caller, a decoy included ([`any_caller`]).
#[allow(clippy::large_enum_variant)] // one at a time, never kept
pub(crate) enum AnyCaller {
    Real(Caller),
    /// A decoy session's id.
    Decoy(i64),
}

/// The session named by `Authorization: Bearer <token>`, of an account with
/// a confirmed address (or confirmation off): `401 signed_out` if missing,
/// unknown, revoked or expired; `403 account_disabled`; `403
/// email_unconfirmed` for a decoy or an unconfirmed account.
pub(crate) async fn caller(state: &AppState, headers: &HeaderMap) -> Result<Caller, ApiError> {
    match any_caller(state, headers).await? {
        AnyCaller::Real(c) if !state.unconfirmed(&c.account) => Ok(c),
        _ => Err(ApiError::new(StatusCode::FORBIDDEN, "email_unconfirmed")),
    }
}

/// Like [`caller`], but unconfirmed accounts and decoys pass too.
pub(crate) async fn any_caller(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<AnyCaller, ApiError> {
    let token = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split_once(' '))
        .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("bearer"))
        .map(|(_, token)| token.trim())
        .filter(|t| !t.is_empty());
    let Some(token) = token else {
        return Err(ApiError::new(StatusCode::UNAUTHORIZED, "signed_out"));
    };
    let now = state.now_ms();
    let (session, account) = match state.db.lookup_session(token, now).await? {
        None => return Err(ApiError::new(StatusCode::UNAUTHORIZED, "signed_out")),
        Some(Lookup::Decoy(decoy)) => {
            state.db.touch_session(decoy.id, now).await?;
            return Ok(AnyCaller::Decoy(decoy.id));
        }
        Some(Lookup::Real(session, account)) => (session, account),
    };
    if account.disabled {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "account_disabled"));
    }
    state.db.touch_session(session.id, now).await?;
    Ok(AnyCaller::Real(Caller { session, account }))
}

/// The body as `T`: `413` past [`MAX_BODY`], `400 bad_request` if it isn't
/// such JSON.
pub(crate) async fn read_json<T: DeserializeOwned>(body: Body) -> Result<T, ApiError> {
    let bytes = axum::body::to_bytes(body, MAX_BODY)
        .await
        .map_err(|_| ApiError::new(StatusCode::PAYLOAD_TOO_LARGE, "body_too_large"))?;
    serde_json::from_slice(&bytes)
        .map_err(|_| ApiError::new(StatusCode::BAD_REQUEST, "bad_request"))
}

/// [`read_json`]; no body is `T`'s default.
pub(crate) async fn read_json_or_default<T: DeserializeOwned + Default>(
    body: Body,
) -> Result<T, ApiError> {
    let bytes = axum::body::to_bytes(body, MAX_BODY)
        .await
        .map_err(|_| ApiError::new(StatusCode::PAYLOAD_TOO_LARGE, "body_too_large"))?;
    match bytes.is_empty() {
        true => Ok(T::default()),
        false => read_json(Body::from(bytes)).await,
    }
}

/// The client's IP for rate limits: the rightmost `X-Forwarded-For` entry
/// with `TRUST_FORWARDED`, else the socket peer. IPv6 addresses are keyed by
/// their /64 (`2001:db8:1:2::/64`), IPv4-mapped ones as IPv4; a forwarded
/// value that isn't an IP is kept as it is.
pub(crate) fn client_ip(trust_forwarded: bool, headers: &HeaderMap, ext: &Extensions) -> String {
    if trust_forwarded {
        let forwarded = headers
            .get_all("x-forwarded-for")
            .iter()
            .next_back()
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.rsplit(',').next())
            .map(str::trim)
            .filter(|ip| !ip.is_empty());
        if let Some(ip) = forwarded {
            return ip
                .parse::<IpAddr>()
                .map_or_else(|_| ip.to_string(), rate_limit_key);
        }
    }
    ext.get::<ConnectInfo<SocketAddr>>()
        .map(|ConnectInfo(addr)| rate_limit_key(addr.ip()))
        .unwrap_or_else(|| "unknown".to_string())
}

/// IPv4 as is; IPv4-mapped IPv6 as its IPv4; other IPv6 as its /64.
fn rate_limit_key(ip: IpAddr) -> String {
    match ip {
        IpAddr::V4(v4) => v4.to_string(),
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => v4.to_string(),
            None => {
                let masked = Ipv6Addr::from(u128::from(v6) & (!0u128 << 64));
                format!("{masked}/64")
            }
        },
    }
}

/// Counts a try against `key`: `429 rate_limited` past `limit` per `window`.
pub(crate) fn limit(
    state: &AppState,
    key: &str,
    limit: u32,
    window: Duration,
) -> Result<(), ApiError> {
    if state.limiter.check(key, limit, window) {
        return Ok(());
    }
    Err(ApiError {
        retry_after: Some(window.as_secs()),
        ..ApiError::new(StatusCode::TOO_MANY_REQUESTS, "rate_limited")
    })
}

/// Runs Argon2 (or anything CPU-heavy) off the async workers.
pub(super) async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> T + Send + 'static,
) -> Result<T, ApiError> {
    tokio::task::spawn_blocking(f).await.map_err(|e| {
        error!(error = %e, "account API: blocking task failed");
        ApiError::internal()
    })
}

/// `503 busy` with `Retry-After: 5`, for when no permit came free in time.
fn busy() -> ApiError {
    ApiError {
        retry_after: Some(5),
        ..ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "busy")
    }
}

/// Waits for a hashing permit for up to `Limits::permit_wait`. The permit is
/// owned so it can move into the blocking task: it must outlive a cancelled
/// request, since the Argon2 run (and its memory) does.
async fn hash_permit(state: &AppState) -> Result<tokio::sync::OwnedSemaphorePermit, ApiError> {
    let acquire = state.hash_permits.clone().acquire_owned();
    match tokio::time::timeout(state.cfg.limits.permit_wait, acquire).await {
        Ok(Ok(permit)) => Ok(permit),
        Ok(Err(_)) => Err(ApiError::internal()),
        Err(_) => Err(busy()),
    }
}

async fn hash(state: &AppState, password: String) -> Result<String, ApiError> {
    let limits = state.cfg.limits.clone();
    let permit = hash_permit(state).await?;
    blocking(move || {
        let _permit = permit; // released when the hash is done, not when the request is
        hash_password(&password, &limits)
    })
    .await?
    .map_err(|e| {
        error!(error = %e, "account API: hashing failed");
        ApiError::internal()
    })
}

async fn verify(state: &AppState, password: String, phc: String) -> Result<bool, ApiError> {
    let permit = hash_permit(state).await?;
    blocking(move || {
        let _permit = permit;
        verify_password(&password, &phc)
    })
    .await
}

/// `400` with the password rule `password` breaks.
fn password_rules(state: &AppState, password: &str) -> Result<(), ApiError> {
    let min = state.cfg.limits.password_min_length as usize;
    check_password_rules(password, min).map_err(|code| ApiError::new(StatusCode::BAD_REQUEST, code))
}

/// A random (version 4) client id, from `ring`.
pub(crate) fn new_client_id() -> Uuid {
    let mut bytes = [0u8; 16];
    SystemRandom::new()
        .fill(&mut bytes)
        .expect("the system's random number generator failed");
    uuid::Builder::from_random_bytes(bytes).into_uuid()
}

pub(super) fn json(status: StatusCode, body: serde_json::Value) -> ApiResult {
    Ok(json_response(status, body))
}

pub(super) fn no_content() -> ApiResult {
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// The caller ([`caller`]), if a device session: `403 device_required` for
/// a token.
pub(crate) async fn device_caller(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<Caller, ApiError> {
    let caller = caller(state, headers).await?;
    if caller.session.kind != SessionKind::Device {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "device_required"));
    }
    Ok(caller)
}

/// Counts a guess for the account with `email` (`RATE_LOGIN_PER_MIN`).
pub(super) fn limit_login(state: &AppState, parts: &Parts, email: &str) -> Result<(), ApiError> {
    let ip = client_ip(state.cfg.trust_forwarded, &parts.headers, &parts.extensions);
    let per_min = state.cfg.limits.rate_login_per_min;
    limit(state, &format!("login:{ip}:{email}"), per_min, MINUTE)
}

/// Checks `password` against the account's: `401 wrong_password`. Guesses
/// count like signing in (`RATE_LOGIN_PER_MIN`).
pub(super) async fn check_password(
    state: &AppState,
    parts: &Parts,
    account: &Account,
    password: String,
) -> Result<(), ApiError> {
    limit_login(state, parts, &account.email)?;
    if !verify(state, password, account.password_hash.clone()).await? {
        return Err(ApiError::new(StatusCode::UNAUTHORIZED, "wrong_password"));
    }
    Ok(())
}

/// `{token, uid, client_id, key_format}` for a new device session.
pub(super) async fn device_session(
    state: &AppState,
    account: &Account,
    name: &str,
    status: StatusCode,
) -> ApiResult {
    let (_, token) = state
        .db
        .create_session(
            account.id,
            SessionKind::Device,
            name,
            Scopes::ALL,
            None,
            state.now_ms(),
        )
        .await?;
    json(
        status,
        json!({
            "token": token,
            "uid": account.uid,
            "client_id": account.client_id,
            "key_format": account.key_format,
        }),
    )
}

// Handlers.

/// The oldest app that works with this server; an older one doesn't sync until
/// it is updated. Raise it only when an older app would do harm or fail: it
/// stops the sync of everyone who hasn't updated.
const MIN_APP: &str = "0.16.0";

async fn info(State(state): State<Arc<AppState>>) -> ApiResult {
    let mut info = json!({
        "signup": state.cfg.signup.as_str(),
        "smtp": state.mailer.is_some(),
        "email_confirmation": state.confirmation_on(),
        "version": env!("CARGO_PKG_VERSION"),
        "push": true,
        "vapid_public_key": state.vapid.public_key_b64(),
        "min_app": MIN_APP,
    });
    if state.billing.is_some() {
        info["billing"] = json!(true);
    }
    json(StatusCode::OK, info)
}

#[derive(Deserialize)]
struct SignupBody {
    email: String,
    password: String,
    #[serde(default)]
    invite: Option<String>,
    /// From a free link. With `SIGNUP=closed` it lets someone in.
    #[serde(default)]
    free: Option<billing::FreeLink>,
    device_name: String,
}

async fn signup(State(state): State<Arc<AppState>>, req: Request) -> ApiResult {
    let mode = state.cfg.signup;
    let closed = || ApiError::new(StatusCode::FORBIDDEN, "signup_closed");
    if mode == SignupMode::Closed && state.billing.is_none() {
        return Err(closed());
    }
    let (parts, body) = req.into_parts();
    let ip = client_ip(state.cfg.trust_forwarded, &parts.headers, &parts.extensions);
    let per_hour = state.cfg.limits.rate_signup_per_hour;
    limit(&state, &format!("signup:{ip}"), per_hour, HOUR)?;
    let body: SignupBody = read_json(body).await?;
    let code = body.invite.as_deref().filter(|c| !c.is_empty());
    if mode == SignupMode::Closed && body.free.is_none() {
        return Err(closed());
    }
    normalize_new_email(&body.email)
        .map_err(|code| ApiError::new(StatusCode::BAD_REQUEST, code))?;
    password_rules(&state, &body.password)?;
    let device_name = check_name(&body.device_name)?;
    let free = match body.free {
        Some(free) => Some(billing::check_free_link(&state, free).await?),
        None => None,
    };
    // In invite mode the invite is used up in the same transaction as the
    // account (or the decoy), so a refused signup (`409 email_taken`) leaves
    // it unused. A missing or used one is refused before the address is
    // looked at, so nobody without a valid invite can probe addresses.
    let invite = match (mode, code) {
        (SignupMode::Invite, None) => {
            return Err(ApiError::new(StatusCode::FORBIDDEN, "invite_invalid"));
        }
        (SignupMode::Invite, code) => code,
        _ => None,
    };
    let phc = hash(&state, body.password).await?;
    let (id, now) = (new_client_id(), state.now_ms());
    let created = match invite {
        Some(code) => {
            state
                .db
                .create_account_with_invite(code, &body.email, &phc, id, now)
                .await
        }
        None => state.db.create_account(&body.email, &phc, id, now).await,
    };
    let account = match created {
        Ok(account) => account,
        // The same answer, the same Argon2 work: a decoy session.
        Err(DbError::EmailTaken) if state.confirmation_on() => {
            return decoy_signup(&state, &body.email, &device_name, invite).await;
        }
        Err(e) => return Err(e.into()),
    };
    if let Some(free) = free {
        state.db.add_free_signup(account.id, free).await?;
    }
    send_verify_mail(&state, &account).await?;
    device_session(&state, &account, &device_name, StatusCode::CREATED).await
}

/// Signup with a taken address while confirmation is on: a decoy session
/// shaped like a new account's, and at most once a day a notice to the
/// address.
async fn decoy_signup(
    state: &AppState,
    email: &str,
    device_name: &str,
    invite: Option<&str>,
) -> ApiResult {
    let (id, now) = (new_client_id(), state.now_ms());
    // A decoy uses up the invite too: it must look like a real signup.
    let (decoy, token) = match invite {
        Some(code) => {
            state
                .db
                .create_decoy_with_invite(code, id, device_name, now)
                .await?
        }
        None => state.db.create_decoy(id, device_name, now).await?,
    };
    let email =
        normalize_email(email).map_err(|code| ApiError::new(StatusCode::BAD_REQUEST, code))?;
    if state
        .limiter
        .check(&format!("signup-notice:{email}"), 1, DAY)
    {
        let (subject, body) = mail::signup_notice();
        state.send_mail(email, subject, body.to_string());
    }
    json(
        StatusCode::CREATED,
        json!({
            "token": token,
            // Random per answer and not stored: a decoy has no account.
            "uid": new_client_id(),
            "client_id": decoy.client_id,
            "key_format": KEY_FORMAT,
        }),
    )
}

/// Mails `account` a new verification link (with SMTP).
async fn send_verify_mail(state: &AppState, account: &Account) -> Result<(), ApiError> {
    if state.mailer.is_none() {
        return Ok(());
    }
    let now = state.now_ms();
    let expires = now + ms(state.cfg.limits.verify_link);
    let (_, token) = state
        .db
        .create_email_token(account.id, EmailPurpose::Verify, expires, now)
        .await?;
    let (subject, body) = mail::verify_mail(&state.cfg.web_url, &token);
    state.send_mail(account.email.clone(), subject, body);
    Ok(())
}

#[derive(Deserialize)]
struct LoginBody {
    email: String,
    password: String,
    device_name: String,
    /// The second step ([`second_step`]): the app's code or a recovery code.
    #[serde(default)]
    code: Option<String>,
    /// Or a passkey's answer ([`passkeys`]).
    #[serde(default)]
    passkey: Option<passkeys::Answer>,
}

/// The account `email` and `password` are right for, and the key its tries
/// count under.
async fn account_for(
    state: &AppState,
    parts: &Parts,
    email: &str,
    password: String,
) -> Result<(Account, String), ApiError> {
    let ip = client_ip(state.cfg.trust_forwarded, &parts.headers, &parts.extensions);
    let typed = email;
    let limits = &state.cfg.limits;
    // The limiter keeps its keys, so text of any length must not become one.
    let email = normalize_email(typed)
        .ok()
        .filter(|email| email.len() <= MAX_EMAIL_BYTES)
        .unwrap_or_else(|| "invalid".to_string());
    limit(
        state,
        &format!("login-ip:{ip}"),
        limits.rate_login_ip_per_min,
        MINUTE,
    )?;
    let key = format!("login:{ip}:{email}");
    limit(state, &key, limits.rate_login_per_min, MINUTE)?;
    let account = state.db.account_by_email(typed).await?;
    // No account: verify against the dummy all the same.
    let phc = account
        .as_ref()
        .map_or_else(|| state.dummy_hash.clone(), |a| a.password_hash.clone());
    let matched = verify(state, password, phc).await?;
    // An unconfirmed account answers as a wrong password.
    let Some(account) = account.filter(|a| matched && !state.unconfirmed(a)) else {
        return Err(ApiError::new(StatusCode::UNAUTHORIZED, "wrong_credentials"));
    };
    if account.disabled {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "account_disabled"));
    }
    Ok((account, key))
}

#[derive(Deserialize)]
struct LoginOptionsBody {
    email: String,
    password: String,
}

/// `POST login/second-step`: once `login` answered `second_step_required`,
/// what the account can use.
async fn login_options(State(state): State<Arc<AppState>>, req: Request) -> ApiResult {
    let (parts, body) = req.into_parts();
    let body: LoginOptionsBody = read_json(body).await?;
    let (account, key) = account_for(&state, &parts, &body.email, body.password).await?;
    state.limiter.uncount(&key); // no guess: the sign-in comes next
    json(StatusCode::OK, passkeys::options(&state, &account).await?)
}

async fn login(State(state): State<Arc<AppState>>, req: Request) -> ApiResult {
    let (parts, body) = req.into_parts();
    let body: LoginBody = read_json(body).await?;
    let device_name = check_name(&body.device_name)?;
    let (account, key) = account_for(&state, &parts, &body.email, body.password).await?;
    // Only now: nobody without the password learns that there is a second step.
    let checked = second_step::check(
        &state,
        &account,
        body.code.as_deref(),
        body.passkey.as_ref(),
    )
    .await;
    if let Err(e) = checked {
        if e.code == "second_step_required" {
            state.limiter.uncount(&key); // no guess: the app asks for the code next
        }
        return Err(e);
    }
    device_session(&state, &account, &device_name, StatusCode::OK).await
}

async fn logout(State(state): State<Arc<AppState>>, headers: HeaderMap) -> ApiResult {
    let id = match any_caller(&state, &headers).await? {
        AnyCaller::Real(caller) => caller.session.id,
        AnyCaller::Decoy(id) => id,
    };
    state.db.revoke_session(id).await?;
    Notice::own(id).send(&state);
    no_content()
}

async fn me(State(state): State<Arc<AppState>>, headers: HeaderMap) -> ApiResult {
    let caller = caller(&state, &headers).await?;
    caller.need(Scopes::ACCOUNT_READ)?;
    let a = &caller.account;
    let mut me = json!({
        "email": a.email,
        "email_verified": a.email_verified,
        "uid": a.uid,
        "client_id": a.client_id,
        "key_format": a.key_format,
        "second_step": state.db.has_second_step(a.id).await?,
    });
    if let Some(shown) = billing::shown(&state, a).await? {
        me["billing"] = shown;
    }
    json(StatusCode::OK, me)
}

async fn sessions(State(state): State<Arc<AppState>>, headers: HeaderMap) -> ApiResult {
    let caller = caller(&state, &headers).await?;
    caller.need(Scopes::ACCOUNT_READ)?;
    let now = state.now_ms();
    let list: Vec<serde_json::Value> = state
        .db
        .sessions(caller.account.id)
        .await?
        .into_iter()
        .filter(|s| s.expires_ms.is_none_or(|at| at > now))
        .map(|s| {
            json!({
                "id": s.id,
                "kind": match s.kind {
                    SessionKind::Device => "device",
                    SessionKind::Token => "token",
                },
                "name": s.name,
                "scopes": s.scopes,
                "created_ms": s.created_ms,
                "last_used_ms": s.last_used_ms,
                "expires_ms": s.expires_ms,
                "current": s.id == caller.session.id,
            })
        })
        .collect();
    json(StatusCode::OK, json!(list))
}

/// `DELETE sessions/{id}`: the caller itself, or (with `devices:write`)
/// another of the account's sessions. Another account's id is a `404`, like
/// an unknown one.
async fn revoke(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> ApiResult {
    let caller = caller(&state, &headers).await?;
    let not_found = || ApiError::new(StatusCode::NOT_FOUND, "not_found");
    let id: i64 = id.parse().map_err(|_| not_found())?;
    if id == caller.session.id {
        state.db.revoke_session(id).await?;
        Notice::own(id).send(&state);
        return no_content();
    }
    caller.need(Scopes::DEVICES_WRITE)?;
    let ids = session_ids(&state, caller.account.id, caller.session.id, Some(&[id])).await?;
    let notice = Notice::prepare(&state, ids).await;
    let revoked = state
        .db
        .revoke_listed(caller.account.id, &[id], caller.session.id)
        .await?;
    if revoked == 0 {
        return Err(not_found());
    }
    notice.send(&state);
    no_content()
}

#[derive(Deserialize)]
struct TokenBody {
    name: String,
    scopes: Vec<String>,
    #[serde(default)]
    expires_days: Option<i64>,
    #[serde(default)]
    expires_ms: Option<i64>,
}

async fn tokens(State(state): State<Arc<AppState>>, headers: HeaderMap, body: Body) -> ApiResult {
    let caller = caller(&state, &headers).await?;
    caller.need(Scopes::TOKENS_WRITE)?;
    let body: TokenBody = read_json(body).await?;
    let name = check_name(&body.name)?;
    let scopes = Scopes::parse(&body.scopes)
        .map_err(|_| ApiError::new(StatusCode::BAD_REQUEST, "unknown_scope"))?;
    if !caller.session.scopes.contains(scopes) {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "scope_exceeds_caller"));
    }
    let now = state.now_ms();
    let expires_ms = match (body.expires_days, body.expires_ms) {
        (None, None) => None,
        (Some(days @ (30 | 90)), None) => Some(now + days * DAY_MS),
        (None, Some(at)) if at > now => Some(at),
        _ => return Err(ApiError::new(StatusCode::BAD_REQUEST, "expires_invalid")),
    };
    // Nor may it outlive the caller: never-expiring, or past its end.
    if let Some(caller_end) = caller.session.expires_ms
        && expires_ms.is_none_or(|end| end > caller_end)
    {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "expiry_exceeds_caller",
        ));
    }
    let (session, token) = state
        .db
        .create_session(
            caller.account.id,
            SessionKind::Token,
            &name,
            scopes,
            expires_ms,
            now,
        )
        .await?;
    json(
        StatusCode::CREATED,
        json!({ "token": token, "id": session.id }),
    )
}

#[derive(Deserialize)]
struct PasswordBody {
    password: String,
    new_password: String,
    #[serde(default)]
    revoke: Vec<i64>,
}

/// Device + password: sets a new password and revokes the listed sessions
/// of this account, never the caller.
async fn password(State(state): State<Arc<AppState>>, req: Request) -> ApiResult {
    let (parts, body) = req.into_parts();
    let caller = device_caller(&state, &parts.headers).await?;
    let body: PasswordBody = read_json(body).await?;
    password_rules(&state, &body.new_password)?;
    check_password(&state, &parts, &caller.account, body.password).await?;
    let phc = hash(&state, body.new_password).await?;
    let ids = session_ids(
        &state,
        caller.account.id,
        caller.session.id,
        Some(&body.revoke),
    )
    .await?;
    let notice = Notice::prepare(&state, ids).await;
    state
        .db
        .change_password(caller.account.id, &phc, &body.revoke, caller.session.id)
        .await?;
    notice.send(&state);
    no_content()
}

#[derive(Deserialize)]
struct PasswordCheckBody {
    password: String,
}

/// Device + password: `204` if the password is the account's, with no
/// other effect (the web asks before showing the encryption key).
async fn password_check(State(state): State<Arc<AppState>>, req: Request) -> ApiResult {
    let (parts, body) = req.into_parts();
    let caller = device_caller(&state, &parts.headers).await?;
    let body: PasswordCheckBody = read_json(body).await?;
    check_password(&state, &parts, &caller.account, body.password).await?;
    no_content()
}

#[derive(Deserialize)]
struct TokenOnly {
    token: String,
}

fn token_invalid() -> ApiError {
    ApiError::new(StatusCode::BAD_REQUEST, "token_invalid")
}

/// The account's client id's lock, shared: hold it while confirming the
/// address (not across Argon2), so the sweeper's exclusive section can't
/// interleave. `None` if the account is gone.
async fn confirm_lock(
    state: &AppState,
    account_id: i64,
) -> Result<Option<OwnedRwLockReadGuard<()>>, ApiError> {
    Ok(match state.db.account_by_id(account_id).await? {
        Some(account) => Some(state.sync_writes.write_for(account.client_id).await),
        None => None,
    })
}

/// `POST verify {token}`: the verification link confirms the address.
async fn verify_email(State(state): State<Arc<AppState>>, body: Body) -> ApiResult {
    let body: TokenOnly = read_json(body).await?;
    let taken = state
        .db
        .take_email_token(&body.token, EmailPurpose::Verify, state.now_ms())
        .await?
        .ok_or_else(token_invalid)?;
    let writes = confirm_lock(&state, taken.account_id).await?;
    state.db.set_verified(taken.account_id, true).await?;
    drop(writes);
    billing::start_free(&state, taken.account_id).await;
    no_content()
}

/// `POST verify/resend`: any session, decoys included; a new link only for
/// a real account still unverified.
async fn resend(State(state): State<Arc<AppState>>, headers: HeaderMap) -> ApiResult {
    let who = any_caller(&state, &headers).await?;
    let session = match &who {
        AnyCaller::Real(caller) => caller.session.id,
        AnyCaller::Decoy(id) => *id,
    };
    let per_hour = state.cfg.limits.rate_resend_per_hour;
    limit(&state, &format!("resend:{session}"), per_hour, HOUR)?;
    if let AnyCaller::Real(caller) = who
        && !caller.account.email_verified
    {
        send_verify_mail(&state, &caller.account).await?;
    }
    Ok(StatusCode::ACCEPTED.into_response())
}

#[derive(Deserialize)]
struct EmailOnly {
    email: String,
}

/// `POST reset/request {email}`: `202` whether or not the address has an
/// account, or `429` past `RATE_LOGIN_IP_PER_MIN` from one IP. With SMTP, a
/// verified address gets a reset link, at most `RATE_RESET_PER_HOUR` an hour.
async fn reset_request(State(state): State<Arc<AppState>>, req: Request) -> ApiResult {
    let (parts, body) = req.into_parts();
    let ip = client_ip(state.cfg.trust_forwarded, &parts.headers, &parts.extensions);
    let per_min = state.cfg.limits.rate_login_ip_per_min;
    limit(&state, &format!("reset-ip:{ip}"), per_min, MINUTE)?;
    let body: EmailOnly = read_json(body).await?;
    let accepted = Ok(StatusCode::ACCEPTED.into_response());
    if state.mailer.is_none() {
        return accepted;
    }
    let Some(account) = state.db.account_by_email(&body.email).await? else {
        return accepted;
    };
    if !account.email_verified {
        return accepted;
    }
    // Keyed by account, so an address without one takes no memory.
    let per_hour = state.cfg.limits.rate_reset_per_hour;
    if !state
        .limiter
        .check(&format!("reset:{}", account.id), per_hour, HOUR)
    {
        return accepted;
    }
    let now = state.now_ms();
    let expires = now + ms(state.cfg.limits.reset_link);
    let (_, token) = state
        .db
        .create_email_token(account.id, EmailPurpose::Reset, expires, now)
        .await?;
    let (subject, body) = mail::reset_mail(&state.cfg.web_url, &token);
    state.send_mail(account.email, subject, body);
    accepted
}

#[derive(Deserialize)]
struct ResetBody {
    token: String,
    new_password: String,
}

/// `POST reset/confirm {token, new_password}`: sets the password, confirms
/// the address, revokes every session of the account and uses up its other
/// email links (a second reset link, an operator's set-password link), all in
/// one step. A failed try, `503 busy` included, leaves the link usable.
async fn reset_confirm(State(state): State<Arc<AppState>>, body: Body) -> ApiResult {
    let body: ResetBody = read_json(body).await?;
    password_rules(&state, &body.new_password)?;
    // Before hashing, so an invalid link stays cheap.
    let account = state
        .db
        .email_token_account(&body.token, EmailPurpose::Reset, state.now_ms())
        .await?
        .ok_or_else(token_invalid)?;
    let phc = hash(&state, body.new_password).await?;
    let _writes = confirm_lock(&state, account).await?;
    let ids = session_ids(&state, account, 0, None).await?;
    let notice = Notice::prepare(&state, ids).await;
    if !state
        .db
        .reset_password(&body.token, &phc, state.now_ms())
        .await?
    {
        return Err(token_invalid());
    }
    notice.send(&state);
    no_content()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Above it, the apps released with this server couldn't sync.
    #[test]
    fn the_oldest_app_is_not_above_this_version() {
        let numbers = |v: &str| -> Vec<u64> {
            let release = v.split('-').next().unwrap();
            release.split('.').map(|n| n.parse().unwrap()).collect()
        };
        let min = numbers(MIN_APP);
        assert_eq!(min.len(), 3);
        assert!(min <= numbers(env!("CARGO_PKG_VERSION")));
    }

    fn peer(ip: &str) -> Extensions {
        let mut ext = Extensions::new();
        ext.insert(ConnectInfo(SocketAddr::new(ip.parse().unwrap(), 4000)));
        ext
    }

    fn forwarded(values: &[&str]) -> HeaderMap {
        let mut h = HeaderMap::new();
        for v in values {
            h.append("x-forwarded-for", HeaderValue::from_str(v).unwrap());
        }
        h
    }

    #[test]
    fn client_ip_is_the_peer_unless_forwarding_is_trusted() {
        let h = forwarded(&["1.1.1.1, 2.2.2.2"]);
        assert_eq!(client_ip(false, &h, &peer("10.0.0.1")), "10.0.0.1");
        // The rightmost entry: the one the trusted proxy added.
        assert_eq!(client_ip(true, &h, &peer("10.0.0.1")), "2.2.2.2");
        let h = forwarded(&["1.1.1.1", "3.3.3.3 "]);
        assert_eq!(client_ip(true, &h, &peer("10.0.0.1")), "3.3.3.3");
        // Trusted but missing: the peer.
        assert_eq!(client_ip(true, &HeaderMap::new(), &peer("::1")), "::/64");
        assert_eq!(
            client_ip(false, &HeaderMap::new(), &Extensions::new()),
            "unknown"
        );
    }

    #[test]
    fn ipv6_peers_share_a_key_per_64() {
        let a = client_ip(false, &HeaderMap::new(), &peer("2001:db8:1:2::1"));
        assert_eq!(a, "2001:db8:1:2::/64");
        assert_eq!(
            client_ip(false, &HeaderMap::new(), &peer("2001:db8:1:2:ffff::9")),
            a
        );
        assert_ne!(
            client_ip(false, &HeaderMap::new(), &peer("2001:db8:1:3::1")),
            a
        );
        let none = Extensions::new();
        assert_eq!(
            client_ip(true, &forwarded(&["2001:db8:1:2::1"]), &none),
            "2001:db8:1:2::/64"
        );
        assert_eq!(
            client_ip(true, &forwarded(&["1.1.1.1, 2001:db8:1:2:ffff::9"]), &none),
            "2001:db8:1:2::/64"
        );
        assert_eq!(
            client_ip(true, &forwarded(&["2001:db8:1:3::1"]), &none),
            "2001:db8:1:3::/64"
        );
        // Unparseable forwarded values are kept as they are.
        assert_eq!(
            client_ip(true, &forwarded(&["not-an-ip"]), &none),
            "not-an-ip"
        );
    }

    #[test]
    fn ipv4_mapped_peers_are_keyed_as_ipv4() {
        assert_eq!(
            client_ip(false, &HeaderMap::new(), &peer("::ffff:192.0.2.1")),
            "192.0.2.1"
        );
        assert_eq!(
            client_ip(true, &forwarded(&["::ffff:192.0.2.1"]), &Extensions::new()),
            "192.0.2.1"
        );
    }

    #[test]
    fn errors_have_a_code_and_a_message() {
        let resp = ApiError {
            retry_after: Some(60),
            ..ApiError::new(StatusCode::TOO_MANY_REQUESTS, "rate_limited")
        }
        .into_response();
        assert_eq!(resp.status(), 429);
        assert_eq!(resp.headers()[header::RETRY_AFTER], "60");
    }

    #[test]
    fn client_ids_are_random_v4() {
        let (a, b) = (new_client_id(), new_client_id());
        assert_ne!(a, b);
        assert_eq!(a.get_version_num(), 4);
    }
}
