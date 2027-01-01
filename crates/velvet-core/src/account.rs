//! The account API client: `<server>/account/api/*` on velvet-server
//! (`deploy/server/README.md`, "Account API").
//!
//! The transport is the [`Http`] trait, so the same client runs over
//! `reqwest` ([`ReqwestHttp`], feature `native`) and over the browser's
//! `fetch`. Every call maps a refusal to a [`VelvetError`] the same way
//! ([`error_of`]); messages never hold a session token.

use crate::error::{Result, VelvetError};
use crate::key::KeyFormat;
use crate::sync::{ServerUrl, Session, redact};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

/// One request. `bearer` is a session token; with a `body` the content type
/// is JSON. `Debug` hides the token and the body (it may hold a password).
#[derive(Clone, PartialEq, Eq)]
pub struct HttpRequest {
    pub method: &'static str,
    pub url: String,
    pub bearer: Option<String>,
    pub body: Option<Vec<u8>>,
}

impl std::fmt::Debug for HttpRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HttpRequest")
            .field("method", &self.method)
            .field("url", &redact(&self.url))
            .field("bearer", &self.bearer.as_ref().map(|_| "<redacted>"))
            .field(
                "body",
                &self.body.as_ref().map(|b| format!("<{} bytes>", b.len())),
            )
            .finish()
    }
}

/// An answer: the status, the body and `Retry-After` in seconds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    pub status: u16,
    pub body: Vec<u8>,
    pub retry_after: Option<u64>,
}

/// Sends a request. A failure to get any answer is `SyncUnreachable`, with
/// a redacted message.
#[async_trait::async_trait(?Send)]
pub trait Http {
    async fn call(&self, req: HttpRequest) -> Result<HttpResponse>;
}

/// [`Http`] over `reqwest`: a 10 s connect timeout, a 60 s timeout, no
/// redirects followed.
#[cfg(feature = "native")]
#[derive(Debug, Clone)]
pub struct ReqwestHttp {
    client: reqwest::Client,
}

#[cfg(feature = "native")]
fn unreachable(e: reqwest::Error) -> VelvetError {
    VelvetError::SyncUnreachable(redact(&e.to_string()))
}

#[cfg(feature = "native")]
impl ReqwestHttp {
    pub fn new() -> Result<ReqwestHttp> {
        use std::time::Duration;
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(60))
            .build()
            .map_err(unreachable)?;
        Ok(ReqwestHttp { client })
    }
}

#[cfg(feature = "native")]
#[async_trait::async_trait(?Send)]
impl Http for ReqwestHttp {
    async fn call(&self, req: HttpRequest) -> Result<HttpResponse> {
        use reqwest::header::{CONTENT_TYPE, RETRY_AFTER};
        let method = reqwest::Method::from_bytes(req.method.as_bytes())
            .map_err(|_| VelvetError::InvalidInput(format!("bad HTTP method {}", req.method)))?;
        let mut builder = self.client.request(method, &req.url);
        if let Some(token) = &req.bearer {
            builder = builder.bearer_auth(token);
        }
        if let Some(body) = req.body {
            builder = builder.header(CONTENT_TYPE, "application/json").body(body);
        }
        let resp = builder.send().await.map_err(unreachable)?;
        let status = resp.status().as_u16();
        let retry_after = resp
            .headers()
            .get(RETRY_AFTER)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.trim().parse().ok());
        let body = resp.bytes().await.map_err(unreachable)?.to_vec();
        Ok(HttpResponse {
            status,
            body,
            retry_after,
        })
    }
}

/// `GET info`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ServerInfo {
    /// `closed`, `invite` or `open`.
    pub signup: String,
    pub smtp: bool,
    pub email_confirmation: bool,
    pub version: String,
    /// Whether the server sends pushes (0.7 and later).
    #[serde(default)]
    pub push: bool,
    /// The server's VAPID public key, base64url (`None` from an older server).
    #[serde(default)]
    pub vapid_public_key: Option<String>,
    /// Whether it sells sync.
    #[serde(default)]
    pub billing: bool,
    /// The oldest app it supports (0.17 and later; see [`crate::min_app`]).
    #[serde(default)]
    pub min_app: Option<String>,
}

/// A new device session (`signup`, `login`, `pair/wait`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignedIn {
    pub session: Session,
    /// The account's stable id (`None` from a server older than 0.6).
    pub uid: Option<Uuid>,
    pub client_id: Uuid,
    pub key_format: KeyFormat,
}

/// `GET me`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Me {
    pub email: String,
    pub email_verified: bool,
    /// The account's stable id (`None` from a server older than 0.6).
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub uid: Option<Uuid>,
    pub client_id: Uuid,
    pub key_format: u8,
    /// `None` on a server without subscriptions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub billing: Option<Billing>,
}

/// `GET second-step`: two-step sign-in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct SecondStep {
    /// There is an authenticator app. With one or a passkey, it is on.
    pub app: bool,
    #[serde(default)]
    pub passkeys: Vec<Passkey>,
    /// How many recovery codes are left.
    pub recovery_codes: u32,
    /// The host passkeys can be made for, if the server's address allows any.
    #[serde(default)]
    pub rp_id: Option<String>,
}

/// One of the account's passkeys.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Passkey {
    pub id: String,
    pub name: String,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub created_ms: i64,
}

/// What a browser needs to make a passkey. Bytes are base64url, here and in
/// the other passkey types.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct PasskeySetup {
    pub challenge: String,
    pub rp_id: String,
    pub algorithms: Vec<i32>,
    pub user_id: String,
    pub user_name: String,
    /// The ids of those the account has.
    pub exclude: Vec<String>,
}

/// A passkey a browser made.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct NewPasskey {
    pub name: String,
    pub id: String,
    pub client_data: String,
    pub authenticator_data: String,
    pub public_key: String,
}

/// What an account can sign in with after its password.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct SecondStepOptions {
    pub app: bool,
    pub passkey: Option<PasskeyRequest>,
}

/// For a browser to ask for one of the account's passkeys.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct PasskeyRequest {
    pub challenge: String,
    pub rp_id: String,
    pub credentials: Vec<String>,
}

/// A passkey's answer to a [`PasskeyRequest`].
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct PasskeyAnswer {
    pub id: String,
    pub client_data: String,
    pub authenticator_data: String,
    pub signature: String,
}

/// A new secret for an authenticator app, not in use until confirmed. No
/// `Debug`: it is one.
#[derive(Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct AppSetup {
    /// To type in.
    pub secret: String,
    /// For a QR code.
    pub uri: String,
}

#[derive(Deserialize)]
struct RecoveryCodes {
    recovery_codes: Option<Vec<String>>,
}

/// The account's subscription, in [`Me`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Billing {
    /// What the server allows: `on`, `read_only`, `off`, or `never` (it was
    /// never subscribed).
    pub sync: String,
    /// What to tell the person while sync isn't `on`, in the server's words.
    #[serde(default)]
    pub sync_message: Option<String>,
    /// `none`, or the subscription's status in Stripe.
    #[serde(default)]
    pub status: String,
    /// What it renews by: `month` or `year`.
    #[serde(default)]
    pub interval: Option<String>,
    #[serde(default)]
    pub free: bool,
    /// It was cancelled and ends at `paid_until`.
    #[serde(default)]
    pub ends: bool,
    /// In milliseconds.
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub paid_until: Option<i64>,
    #[serde(default)]
    pub trial_used: bool,
    /// What to say before the account is deleted.
    #[serde(default)]
    pub delete_warning: Option<String>,
    /// The refund policy's address.
    #[serde(default)]
    pub refund_policy: Option<String>,
    /// The web page to subscribe and to manage the subscription.
    #[serde(default)]
    pub page: Option<String>,
}

/// `GET billing/plan`: what a server that sells sync asks for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Plan {
    pub month: Price,
    pub year: Price,
    pub trial_days: u32,
    pub refund_days: u32,
    /// Two-letter codes of where it is sold; `None`: everywhere.
    pub countries: Option<Vec<String>>,
    pub terms: Option<String>,
    pub refund_policy: Option<String>,
    /// Where people write to about billing.
    pub support: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Price {
    /// In the currency's smallest unit.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub amount: i64,
    /// Lowercase, as Stripe has it: `usd`.
    pub currency: String,
}

/// What a person ordered on the plan page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Order {
    /// `month` or `year`.
    pub interval: String,
    /// What they agreed to, as they read it.
    pub consent: String,
    /// A free link's code.
    pub code: Option<String>,
    /// Where they live, if the plan lists countries.
    pub country: Option<String>,
}

/// What signing up through a free link says: the account gets a free
/// subscription once its address is confirmed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct FreeLink {
    pub code: String,
    /// What they agreed to, as they read it.
    pub consent: String,
    /// Where they live, if the plan lists countries.
    pub country: Option<String>,
}

/// One entry of `GET sessions`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct SessionInfo {
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub id: i64,
    /// `device` or `token`.
    pub kind: String,
    pub name: String,
    pub scopes: Vec<String>,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub created_ms: i64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub last_used_ms: i64,
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub expires_ms: Option<i64>,
    /// Whether this is the calling session.
    pub current: bool,
}

/// When an agent token expires.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenExpiry {
    Never,
    /// 30 or 90 (the server refuses other values).
    Days(u32),
    /// A time, in milliseconds since the epoch.
    At(i64),
}

/// `TokenExpiry::through_date`'s refusal of a string that isn't a date.
pub const EXPIRY_DATE_FORMAT: &str = "The expiry date must be a date (YYYY-MM-DD).";
/// `TokenExpiry::through_date`'s refusal of a past date.
pub const EXPIRY_DATE_PAST: &str = "The expiry date can't be before today.";

impl TokenExpiry {
    /// A token that works through `date` (`YYYY-MM-DD`, the last day it
    /// works) in `tz`: it expires at 00:00 on the next day there, or, when
    /// that midnight falls in a DST gap, at the first instant after the gap.
    /// A midnight that happens twice (a DST fall-back at midnight) is the
    /// earlier of the two instants. Today is the earliest date; an earlier
    /// one is refused. The CLI (in local time) and the web (in the
    /// browser's zone) both use this.
    pub fn through_date<Tz: chrono::TimeZone>(
        date: &str,
        tz: &Tz,
        now: chrono::DateTime<chrono::Utc>,
    ) -> Result<TokenExpiry> {
        use chrono::{Duration, LocalResult, NaiveDate, NaiveTime};
        let date = date.trim();
        let day = (date.len() == 10)
            .then(|| NaiveDate::parse_from_str(date, "%Y-%m-%d").ok())
            .flatten()
            .ok_or_else(|| VelvetError::InvalidInput(EXPIRY_DATE_FORMAT.into()))?;
        if day < now.with_timezone(tz).date_naive() {
            return Err(VelvetError::InvalidInput(EXPIRY_DATE_PAST.into()));
        }
        let next = day
            .succ_opt()
            .ok_or_else(|| VelvetError::InvalidInput(EXPIRY_DATE_FORMAT.into()))?
            .and_time(NaiveTime::MIN);
        // A gap is at most a day long; step through it a minute at a time.
        for m in 0..=24 * 60 {
            match tz.from_local_datetime(&(next + Duration::minutes(m))) {
                LocalResult::Single(t) | LocalResult::Ambiguous(t, _) => {
                    return Ok(TokenExpiry::At(t.timestamp_millis()));
                }
                LocalResult::None => {}
            }
        }
        Err(VelvetError::InvalidInput(EXPIRY_DATE_FORMAT.into()))
    }
}

/// `POST tokens`: the agent token, shown once, and its session id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewToken {
    pub token: Session,
    pub id: i64,
}

/// The account API of the server at `server` (the base devices sync
/// through, e.g. `https://tasks.example.com/sync`).
#[derive(Debug, Clone)]
pub struct AccountApi<H: Http> {
    pub server: ServerUrl,
    pub http: H,
}

/// The error body: `{"error", "message", "scope"?}`.
#[derive(Deserialize)]
struct ErrorBody {
    error: String,
    #[serde(default)]
    message: String,
    #[serde(default)]
    scope: Option<String>,
}

/// The error for a non-2xx answer:
/// - `423` is `RotationInProgress`, `401 signed_out` is `SignedOut` and
///   `403 email_unconfirmed` is `EmailUnconfirmed`;
/// - anything else is `Account { status, code, message }`, with the
///   server's code and message, except that `missing_scope` names the scope
///   and `429` says how long to wait; a body that isn't the error JSON gives
///   the code `http_<status>`.
pub fn error_of(resp: &HttpResponse) -> VelvetError {
    let status = resp.status;
    if status == 423 {
        return VelvetError::RotationInProgress;
    }
    let parsed = serde_json::from_slice::<ErrorBody>(&resp.body).ok();
    let code = parsed
        .as_ref()
        .map_or_else(|| format!("http_{status}"), |b| b.error.clone());
    match (status, code.as_str()) {
        (401, "signed_out") => return VelvetError::SignedOut,
        (403, "email_unconfirmed") => return VelvetError::EmailUnconfirmed,
        _ => {}
    }
    let message = if status == 429 && code != "too_many_codes" {
        match resp.retry_after {
            Some(secs) => format!("too many attempts; try again in {secs} seconds"),
            None => "too many attempts; try again later".to_string(),
        }
    } else if code == "missing_scope" {
        match parsed.as_ref().and_then(|b| b.scope.as_deref()) {
            Some(scope) => format!("this token lacks the {scope} scope"),
            None => "this token lacks a scope this call needs".to_string(),
        }
    } else {
        match parsed {
            Some(b) if !b.message.is_empty() => redact(&b.message),
            _ => format!("the server answered HTTP {status}"),
        }
    };
    VelvetError::Account {
        status,
        code,
        message,
    }
}

/// A 2xx answer whose body isn't what the call expects.
fn bad_answer(status: u16) -> VelvetError {
    VelvetError::Account {
        status,
        code: format!("http_{status}"),
        message: "the server's answer isn't what this app expects".to_string(),
    }
}

fn parse<T: DeserializeOwned>(resp: &HttpResponse) -> Result<T> {
    serde_json::from_slice(&resp.body).map_err(|_| bad_answer(resp.status))
}

/// `{token, client_id, key_format}`.
#[derive(Deserialize)]
struct SignedInBody {
    token: String,
    #[serde(default)]
    uid: Option<Uuid>,
    client_id: Uuid,
    key_format: u8,
}

fn signed_in(resp: &HttpResponse) -> Result<SignedIn> {
    let b: SignedInBody = parse(resp)?;
    Ok(SignedIn {
        session: Session::new(b.token).map_err(|_| bad_answer(resp.status))?,
        uid: b.uid,
        client_id: b.client_id,
        key_format: KeyFormat::from_u8(b.key_format).map_err(|_| bad_answer(resp.status))?,
    })
}

impl<H: Http> AccountApi<H> {
    pub fn new(server: ServerUrl, http: H) -> AccountApi<H> {
        AccountApi { server, http }
    }

    pub fn server(&self) -> &ServerUrl {
        &self.server
    }

    /// Sends `method <server>/account/api/<path>`; the answer if it is 2xx,
    /// else [`error_of`].
    async fn send(
        &self,
        method: &'static str,
        path: &str,
        session: Option<&Session>,
        body: Option<serde_json::Value>,
    ) -> Result<HttpResponse> {
        self.send_to(method, &format!("account/api/{path}"), session, body)
            .await
    }

    /// Sends `method <server>/<path>` (`path` from the server's prefix).
    async fn send_to(
        &self,
        method: &'static str,
        path: &str,
        session: Option<&Session>,
        body: Option<serde_json::Value>,
    ) -> Result<HttpResponse> {
        let req = HttpRequest {
            method,
            url: format!("{}/{path}", self.server.as_str()),
            bearer: session.map(|s| s.as_str().to_string()),
            body: body.map(|b| b.to_string().into_bytes()),
        };
        let resp = self.http.call(req).await?;
        if (200..300).contains(&resp.status) {
            Ok(resp)
        } else {
            Err(error_of(&resp))
        }
    }

    pub async fn info(&self) -> Result<ServerInfo> {
        parse(&self.send("GET", "info", None, None).await?)
    }

    pub async fn signup(
        &self,
        email: &str,
        password: &str,
        device_name: &str,
        invite: Option<&str>,
        free: Option<&FreeLink>,
    ) -> Result<SignedIn> {
        let mut body = json!({ "email": email, "password": password, "device_name": device_name });
        if let Some(invite) = invite {
            body["invite"] = json!(invite);
        }
        if let Some(free) = free {
            body["free"] = json!(free);
        }
        signed_in(&self.send("POST", "signup", None, Some(body)).await?)
    }

    /// `code`: the second step's, once the server answered
    /// `second_step_required`: the authenticator app's, or a recovery code.
    pub async fn login(
        &self,
        email: &str,
        password: &str,
        device_name: &str,
        code: Option<&str>,
    ) -> Result<SignedIn> {
        let mut body = json!({ "email": email, "password": password, "device_name": device_name });
        if let Some(code) = code {
            body["code"] = json!(code);
        }
        signed_in(&self.send("POST", "login", None, Some(body)).await?)
    }

    /// What the account can use once `login` failed with
    /// `second_step_required`.
    pub async fn second_step_options(
        &self,
        email: &str,
        password: &str,
    ) -> Result<SecondStepOptions> {
        let body = json!({ "email": email, "password": password });
        parse(
            &self
                .send("POST", "login/second-step", None, Some(body))
                .await?,
        )
    }

    /// `login` with a passkey as the second step.
    pub async fn login_with_passkey(
        &self,
        email: &str,
        password: &str,
        device_name: &str,
        passkey: &PasskeyAnswer,
    ) -> Result<SignedIn> {
        let body = json!({ "email": email, "password": password, "device_name": device_name, "passkey": passkey });
        signed_in(&self.send("POST", "login", None, Some(body)).await?)
    }

    /// Revokes the calling session.
    pub async fn logout(&self, session: &Session) -> Result<()> {
        self.send("POST", "logout", Some(session), None).await?;
        Ok(())
    }

    pub async fn me(&self, session: &Session) -> Result<Me> {
        parse(&self.send("GET", "me", Some(session), None).await?)
    }

    pub async fn plan(&self) -> Result<Plan> {
        parse(&self.send("GET", "billing/plan", None, None).await?)
    }

    /// The address of the payment page for `order`.
    pub async fn checkout(&self, session: &Session, order: &Order) -> Result<String> {
        self.page(Some(session), "billing/checkout", json!(order))
            .await
    }

    /// The address of the page to manage the subscription; `open`: straight at
    /// its `cancel` or `card` step.
    pub async fn portal(&self, session: &Session, open: Option<&str>) -> Result<String> {
        self.page(Some(session), "billing/portal", json!({ "open": open }))
            .await
    }

    /// Asks for an email with a link to cancel (always accepted).
    pub async fn cancel_request(&self, email: &str) -> Result<()> {
        let body = json!({ "email": email });
        self.send("POST", "billing/cancel/request", None, Some(body))
            .await?;
        Ok(())
    }

    /// The address of the page to cancel, with the token from the emailed link.
    pub async fn cancel(&self, token: &str) -> Result<String> {
        self.page(None, "billing/cancel", json!({ "token": token }))
            .await
    }

    /// Withdraws from the contract; `email` gets a receipt.
    pub async fn withdraw(&self, name: &str, email: &str) -> Result<()> {
        let body = json!({ "name": name, "email": email });
        self.send("POST", "billing/withdraw", None, Some(body))
            .await?;
        Ok(())
    }

    /// Asks for an email when it opens in `country`, which is sent a link to
    /// confirm first.
    pub async fn wait(&self, email: &str, country: &str) -> Result<()> {
        let body = json!({ "email": email, "country": country });
        self.send("POST", "billing/waiting", None, Some(body))
            .await?;
        Ok(())
    }

    /// Confirms that, with the token from the emailed link; the country.
    pub async fn wait_confirm(&self, token: &str) -> Result<String> {
        #[derive(Deserialize)]
        struct Waiting {
            country: String,
        }
        let body = json!({ "token": token });
        let resp = self
            .send("POST", "billing/waiting/confirm", None, Some(body))
            .await?;
        let Waiting { country } = parse(&resp)?;
        Ok(country)
    }

    /// Takes the address the link is for off the list.
    pub async fn wait_remove(&self, token: &str) -> Result<()> {
        let body = json!({ "token": token });
        self.send("POST", "billing/waiting/remove", None, Some(body))
            .await?;
        Ok(())
    }

    async fn page(
        &self,
        session: Option<&Session>,
        path: &str,
        body: serde_json::Value,
    ) -> Result<String> {
        #[derive(Deserialize)]
        struct Page {
            url: String,
        }
        let resp = self.send("POST", path, session, Some(body)).await?;
        let Page { url } = parse(&resp)?;
        // The apps open it.
        match url.starts_with("https://") {
            true => Ok(url),
            false => Err(bad_answer(resp.status)),
        }
    }

    pub async fn sessions(&self, session: &Session) -> Result<Vec<SessionInfo>> {
        parse(&self.send("GET", "sessions", Some(session), None).await?)
    }

    /// Revokes session `id`: the caller's own, or another with `devices:write`.
    pub async fn revoke(&self, session: &Session, id: i64) -> Result<()> {
        let path = format!("sessions/{id}");
        self.send("DELETE", &path, Some(session), None).await?;
        Ok(())
    }

    /// A new agent token with `scopes`.
    pub async fn create_token(
        &self,
        session: &Session,
        name: &str,
        scopes: &[String],
        expires: TokenExpiry,
    ) -> Result<NewToken> {
        let mut body = json!({ "name": name, "scopes": scopes });
        match expires {
            TokenExpiry::Never => {}
            TokenExpiry::Days(days) => body["expires_days"] = json!(days),
            TokenExpiry::At(ms) => body["expires_ms"] = json!(ms),
        }
        let resp = self
            .send("POST", "tokens", Some(session), Some(body))
            .await?;
        #[derive(Deserialize)]
        struct Body {
            token: String,
            id: i64,
        }
        let b: Body = parse(&resp)?;
        Ok(NewToken {
            token: Session::new(b.token).map_err(|_| bad_answer(resp.status))?,
            id: b.id,
        })
    }

    /// Sets a new password and revokes the sessions in `revoke` (never the
    /// caller). Needs a device session and the current password.
    pub async fn change_password(
        &self,
        session: &Session,
        current: &str,
        new: &str,
        revoke: &[i64],
    ) -> Result<()> {
        let body = json!({ "password": current, "new_password": new, "revoke": revoke });
        self.send("POST", "password", Some(session), Some(body))
            .await?;
        Ok(())
    }

    /// Whether signing in takes a code. Needs a device session, as the rest of
    /// the second step's calls.
    pub async fn second_step(&self, session: &Session) -> Result<SecondStep> {
        parse(&self.send("GET", "second-step", Some(session), None).await?)
    }

    /// A new secret for an authenticator app; `second_step_confirm` puts it to
    /// use.
    pub async fn second_step_app(&self, session: &Session, password: &str) -> Result<AppSetup> {
        self.second_step_post(session, "/app", json!({ "password": password }))
            .await
    }

    /// Turns two-step sign-in on with a code from the app, or moves it to the
    /// new app. The recovery codes, or `None` when the ones there are stay.
    pub async fn second_step_confirm(
        &self,
        session: &Session,
        code: &str,
    ) -> Result<Option<Vec<String>>> {
        let made: RecoveryCodes = self
            .second_step_post(session, "/app/confirm", json!({ "code": code }))
            .await?;
        Ok(made.recovery_codes)
    }

    pub async fn second_step_passkey(
        &self,
        session: &Session,
        password: &str,
    ) -> Result<PasskeySetup> {
        self.second_step_post(session, "/passkeys", json!({ "password": password }))
            .await
    }

    /// Keeps a passkey made for [`second_step_passkey`](Self::second_step_passkey).
    /// The recovery codes, if that turned two-step sign-in on.
    pub async fn second_step_passkey_confirm(
        &self,
        session: &Session,
        made: &NewPasskey,
    ) -> Result<Option<Vec<String>>> {
        let made: RecoveryCodes = self
            .second_step_post(session, "/passkeys/confirm", json!(made))
            .await?;
        Ok(made.recovery_codes)
    }

    pub async fn second_step_passkey_remove(
        &self,
        session: &Session,
        password: &str,
        id: &str,
    ) -> Result<()> {
        let body = json!({ "password": password, "id": id });
        self.send(
            "POST",
            "second-step/passkeys/remove",
            Some(session),
            Some(body),
        )
        .await?;
        Ok(())
    }

    /// New recovery codes; the old ones stop working.
    pub async fn second_step_recovery_codes(
        &self,
        session: &Session,
        password: &str,
    ) -> Result<Vec<String>> {
        let made: RecoveryCodes = self
            .second_step_post(session, "/recovery-codes", json!({ "password": password }))
            .await?;
        Ok(made.recovery_codes.unwrap_or_default())
    }

    pub async fn second_step_off(&self, session: &Session, password: &str) -> Result<()> {
        let body = json!({ "password": password });
        self.send("POST", "second-step/off", Some(session), Some(body))
            .await?;
        Ok(())
    }

    async fn second_step_post<T: serde::de::DeserializeOwned>(
        &self,
        session: &Session,
        path: &str,
        body: serde_json::Value,
    ) -> Result<T> {
        let path = format!("second-step{path}");
        parse(&self.send("POST", &path, Some(session), Some(body)).await?)
    }

    /// Checks the password, nothing else. Needs a device session; a wrong
    /// password is `Account { code: "wrong_password" }`.
    pub async fn check_password(&self, session: &Session, password: &str) -> Result<()> {
        let body = json!({ "password": password });
        self.send("POST", "password/check", Some(session), Some(body))
            .await?;
        Ok(())
    }

    /// Confirms the address with the token from a verification link.
    pub async fn verify(&self, token: &str) -> Result<()> {
        self.send("POST", "verify", None, Some(json!({ "token": token })))
            .await?;
        Ok(())
    }

    /// Asks for a new verification link.
    pub async fn verify_resend(&self, session: &Session) -> Result<()> {
        self.send("POST", "verify/resend", Some(session), None)
            .await?;
        Ok(())
    }

    /// Asks for a password reset link (always accepted).
    pub async fn reset_request(&self, email: &str) -> Result<()> {
        self.send(
            "POST",
            "reset/request",
            None,
            Some(json!({ "email": email })),
        )
        .await?;
        Ok(())
    }

    /// Sets the password with the token from a reset or set-password link;
    /// this confirms the address and revokes every session.
    pub async fn reset_confirm(&self, token: &str, new_password: &str) -> Result<()> {
        let body = json!({ "token": token, "new_password": new_password });
        self.send("POST", "reset/confirm", None, Some(body)).await?;
        Ok(())
    }

    /// Starts linking a new device ([`crate::link_device`]): the pairing's id.
    pub async fn pair(&self, session: &Session) -> Result<String> {
        #[derive(Deserialize)]
        struct Body {
            id: String,
        }
        Ok(parse::<Body>(&self.send("POST", "pair", Some(session), None).await?)?.id)
    }

    /// The new device's message; the token to wait with.
    pub async fn pair_join(&self, id: &str, message: &str) -> Result<String> {
        #[derive(Deserialize)]
        struct Body {
            wait_token: String,
        }
        let body = json!({ "id": id, "message": message });
        let resp = self.send("POST", "pair/join", None, Some(body)).await?;
        Ok(parse::<Body>(&resp)?.wait_token)
    }

    /// The pairing's state, and once `linked` the new session, whose token is
    /// `wait_token`, with the other device's message.
    pub async fn pair_wait(
        &self,
        wait_token: &str,
    ) -> Result<(String, Option<(SignedIn, String)>)> {
        #[derive(Deserialize)]
        struct Body {
            state: String,
            uid: Option<Uuid>,
            client_id: Option<Uuid>,
            key_format: Option<u8>,
            message: Option<String>,
        }
        let body = json!({ "wait_token": wait_token });
        let resp = self.send("POST", "pair/wait", None, Some(body)).await?;
        let b: Body = parse(&resp)?;
        if b.state != "linked" {
            return Ok((b.state, None));
        }
        let bad = || bad_answer(resp.status);
        let signed = SignedIn {
            session: Session::new(wait_token.to_string()).map_err(|_| bad())?,
            uid: b.uid,
            client_id: b.client_id.ok_or_else(bad)?,
            key_format: KeyFormat::from_u8(b.key_format.ok_or_else(bad)?).map_err(|_| bad())?,
        };
        Ok((b.state, Some((signed, b.message.ok_or_else(bad)?))))
    }

    /// The pairing's state, and the new device's message once there is one.
    pub async fn pair_status(
        &self,
        session: &Session,
        id: &str,
    ) -> Result<(String, Option<String>)> {
        #[derive(Deserialize)]
        struct Body {
            state: String,
            message: Option<String>,
        }
        let body = json!({ "id": id });
        let resp = self.send("POST", "pair/status", Some(session), Some(body));
        let b: Body = parse(&resp.await?)?;
        Ok((b.state, b.message))
    }

    /// `client_id`: whose key `message` holds.
    pub async fn pair_approve(
        &self,
        session: &Session,
        id: &str,
        message: &str,
        device_name: &str,
        client_id: Uuid,
    ) -> Result<()> {
        let body = json!({
            "id": id, "message": message, "device_name": device_name, "client_id": client_id,
        });
        self.send("POST", "pair/approve", Some(session), Some(body))
            .await?;
        Ok(())
    }

    pub async fn pair_deny(&self, session: &Session, id: &str) -> Result<()> {
        let body = json!({ "id": id });
        self.send("POST", "pair/deny", Some(session), Some(body))
            .await?;
        Ok(())
    }

    /// Starts a key rotation: the pending client id.
    pub async fn rotate_begin(&self, session: &Session, password: &str) -> Result<Uuid> {
        let resp = self
            .send(
                "POST",
                "rotate/begin",
                Some(session),
                Some(json!({ "password": password })),
            )
            .await?;
        #[derive(Deserialize)]
        struct Body {
            pending_client_id: Uuid,
        }
        Ok(parse::<Body>(&resp)?.pending_client_id)
    }

    /// Finishes the rotation this session began: the new client id and key format.
    pub async fn rotate_commit(
        &self,
        session: &Session,
        password: &str,
    ) -> Result<(Uuid, KeyFormat)> {
        let resp = self
            .send(
                "POST",
                "rotate/commit",
                Some(session),
                Some(json!({ "password": password })),
            )
            .await?;
        #[derive(Deserialize)]
        struct Body {
            client_id: Uuid,
            key_format: u8,
        }
        let b: Body = parse(&resp)?;
        let format = KeyFormat::from_u8(b.key_format).map_err(|_| bad_answer(resp.status))?;
        Ok((b.client_id, format))
    }

    /// Drops a pending rotation and what was uploaded for it.
    pub async fn rotate_abort(&self, session: &Session, password: &str) -> Result<()> {
        self.send(
            "POST",
            "rotate/abort",
            Some(session),
            Some(json!({ "password": password })),
        )
        .await?;
        Ok(())
    }

    /// Registers this session for UnifiedPush pushes at `endpoint`, encrypted
    /// to the subscription keys `p256dh` and `auth` (base64url).
    pub async fn push_register(
        &self,
        session: &Session,
        endpoint: &str,
        p256dh: &str,
        auth: &str,
    ) -> Result<()> {
        self.send_to(
            "POST",
            "push/register",
            Some(session),
            Some(json!({
                "transport": "unifiedpush",
                "endpoint": endpoint,
                "p256dh": p256dh,
                "auth": auth,
            })),
        )
        .await?;
        Ok(())
    }

    /// Removes this session's push registration.
    pub async fn push_unregister(&self, session: &Session) -> Result<()> {
        self.send_to("DELETE", "push/register", Some(session), None)
            .await?;
        Ok(())
    }

    /// Purges the account's sync data and deletes the account.
    pub async fn delete_account(&self, session: &Session, password: &str) -> Result<()> {
        self.send(
            "POST",
            "delete",
            Some(session),
            Some(json!({ "password": password })),
        )
        .await?;
        Ok(())
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[test]
    fn through_date_ends_after_the_picked_day_in_the_zone() {
        use chrono::{DateTime, TimeZone, Utc};
        let utc = |s: &str| DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc);
        let ms = |s: &str| utc(s).timestamp_millis();
        let la = chrono_tz::America::Los_Angeles;
        // 2026-12-11 12:00 in Los Angeles.
        let now = utc("2026-12-11T20:00:00Z");
        let at = |d: &str, tz: &chrono_tz::Tz| TokenExpiry::through_date(d, tz, now);
        // A later day: 00:00 the day after, in that zone.
        assert_eq!(
            at("2027-01-31", &la).unwrap(),
            TokenExpiry::At(ms("2027-02-01T08:00:00Z"))
        );
        assert_eq!(
            TokenExpiry::through_date("2027-01-31", &Utc, now).unwrap(),
            TokenExpiry::At(ms("2027-02-01T00:00:00Z"))
        );
        // Today is fine, through its end; yesterday is refused.
        assert_eq!(
            at(" 2026-12-11 ", &la).unwrap(),
            TokenExpiry::At(ms("2026-12-12T08:00:00Z"))
        );
        let past = at("2026-12-10", &la).unwrap_err();
        assert!(
            matches!(&past, VelvetError::InvalidInput(m) if m == EXPIRY_DATE_PAST),
            "{past}"
        );
        // "Today" is the zone's: at 20:00Z it is already Dec 12 in Tokyo.
        assert!(at("2026-12-11", &chrono_tz::Asia::Tokyo).is_err());
        for bad in [
            "",
            "tomorrow",
            "2027-1-31",
            "2027-02-30",
            "31/01/2027",
            "30",
        ] {
            let e = at(bad, &la).unwrap_err();
            assert!(
                matches!(&e, VelvetError::InvalidInput(m) if m == EXPIRY_DATE_FORMAT),
                "{bad}: {e}"
            );
        }
        // Santiago starts DST at midnight (00:00 -> 01:00 on 2026-09-06): the
        // first instant after the gap.
        let scl = chrono_tz::America::Santiago;
        let midnight = chrono::NaiveDate::from_ymd_opt(2026, 9, 6)
            .unwrap()
            .and_hms_opt(0, 0, 0)
            .unwrap();
        assert!(
            scl.from_local_datetime(&midnight).single().is_none(),
            "no gap at Santiago's midnight"
        );
        let early = utc("2026-01-01T12:00:00Z");
        assert_eq!(
            TokenExpiry::through_date("2026-09-05", &scl, early).unwrap(),
            TokenExpiry::At(ms("2026-09-06T04:00:00Z"))
        );
        // Havana ends DST at 01:00 -> 00:00 (2026-11-01): that midnight
        // happens twice, and the expiry is the earlier one (still CDT, -4).
        let hav = chrono_tz::America::Havana;
        let midnight = chrono::NaiveDate::from_ymd_opt(2026, 11, 1)
            .unwrap()
            .and_hms_opt(0, 0, 0)
            .unwrap();
        assert!(
            matches!(
                hav.from_local_datetime(&midnight),
                chrono::LocalResult::Ambiguous(..)
            ),
            "Havana's midnight isn't ambiguous"
        );
        assert_eq!(
            TokenExpiry::through_date("2026-10-31", &hav, early).unwrap(),
            TokenExpiry::At(ms("2026-11-01T04:00:00Z"))
        );
    }

    /// Answers every call with one response and records the requests.
    struct Canned {
        resp: HttpResponse,
        seen: RefCell<Vec<HttpRequest>>,
    }

    #[async_trait::async_trait(?Send)]
    impl Http for Canned {
        async fn call(&self, req: HttpRequest) -> Result<HttpResponse> {
            self.seen.borrow_mut().push(req);
            Ok(self.resp.clone())
        }
    }

    fn api(status: u16, body: &str, retry_after: Option<u64>) -> AccountApi<Canned> {
        let resp = HttpResponse {
            status,
            body: body.as_bytes().to_vec(),
            retry_after,
        };
        let server = ServerUrl::parse("http://h.test/sync").unwrap();
        AccountApi::new(
            server,
            Canned {
                resp,
                seen: RefCell::new(vec![]),
            },
        )
    }

    fn token() -> Session {
        Session::new("t".repeat(43)).unwrap()
    }

    async fn err(status: u16, body: &str, retry_after: Option<u64>) -> VelvetError {
        let api = api(status, body, retry_after);
        api.me(&token()).await.unwrap_err()
    }

    fn account(status: u16, code: &str, message: &str) -> VelvetError {
        VelvetError::Account {
            status,
            code: code.into(),
            message: message.into(),
        }
    }

    #[tokio::test]
    async fn errors_map_by_status_and_code() {
        let body = |code: &str| format!(r#"{{"error":"{code}","message":"M"}}"#);
        assert_eq!(
            err(401, &body("signed_out"), None).await,
            VelvetError::SignedOut
        );
        assert_eq!(
            err(403, &body("email_unconfirmed"), None).await,
            VelvetError::EmailUnconfirmed
        );
        assert_eq!(
            err(423, &body("rotation_in_progress"), None).await,
            VelvetError::RotationInProgress
        );
        assert_eq!(err(423, "", None).await, VelvetError::RotationInProgress);
        assert_eq!(
            err(401, &body("wrong_credentials"), None).await,
            account(401, "wrong_credentials", "M")
        );
        assert_eq!(
            err(
                403,
                r#"{"error":"missing_scope","message":"M","scope":"account:read"}"#,
                None
            )
            .await,
            account(
                403,
                "missing_scope",
                "this token lacks the account:read scope"
            )
        );
        assert_eq!(
            err(429, &body("rate_limited"), Some(60)).await,
            account(
                429,
                "rate_limited",
                "too many attempts; try again in 60 seconds"
            )
        );
        assert_eq!(
            err(502, "<html>bad gateway</html>", None).await,
            account(502, "http_502", "the server answered HTTP 502")
        );
        // A 401 without the error JSON is not a sign-out.
        assert_eq!(
            err(401, "", None).await,
            account(401, "http_401", "the server answered HTTP 401")
        );
    }

    #[tokio::test]
    async fn an_unexpected_success_body_is_an_error() {
        let api = api(200, "not json", None);
        let e = api.me(&token()).await.unwrap_err();
        assert!(
            matches!(e, VelvetError::Account { status: 200, ref code, .. } if code == "http_200")
        );
    }

    #[tokio::test]
    async fn requests_carry_the_route_the_token_and_json() {
        let api = api(204, "", None);
        api.revoke(&token(), 7).await.unwrap();
        api.change_password(&token(), "old", "new", &[3])
            .await
            .unwrap();
        let seen = api.http.seen.borrow();
        assert_eq!(seen[0].method, "DELETE");
        assert_eq!(seen[0].url, "http://h.test/sync/account/api/sessions/7");
        assert_eq!(seen[0].bearer.as_deref(), Some(token().as_str()));
        assert_eq!(seen[0].body, None);
        let body: serde_json::Value =
            serde_json::from_slice(seen[1].body.as_ref().unwrap()).unwrap();
        assert_eq!(
            body,
            json!({ "password": "old", "new_password": "new", "revoke": [3] })
        );
        // Debug shows neither the token nor the password.
        let shown = format!("{:?}", seen[1]);
        assert!(
            !shown.contains(token().as_str()) && !shown.contains("old"),
            "{shown}"
        );
    }

    #[test]
    fn info_from_an_older_server_parses() {
        let info: ServerInfo = serde_json::from_value(json!({
            "signup": "open", "smtp": false, "email_confirmation": false, "version": "0.6.0",
        }))
        .unwrap();
        assert!(!info.push);
        assert_eq!(info.vapid_public_key, None);
        assert_eq!(info.min_app, None);
    }

    #[tokio::test]
    async fn push_calls_go_to_the_server_prefix_with_the_keys() {
        let api = api(204, "", None);
        api.push_register(&token(), "http://ep.test/x", "KEY", "AUTH")
            .await
            .unwrap();
        api.push_unregister(&token()).await.unwrap();
        let seen = api.http.seen.borrow();
        assert_eq!(seen[0].method, "POST");
        assert_eq!(seen[0].url, "http://h.test/sync/push/register");
        assert_eq!(seen[0].bearer.as_deref(), Some(token().as_str()));
        let body: serde_json::Value =
            serde_json::from_slice(seen[0].body.as_ref().unwrap()).unwrap();
        assert_eq!(
            body,
            json!({
                "transport": "unifiedpush", "endpoint": "http://ep.test/x",
                "p256dh": "KEY", "auth": "AUTH",
            })
        );
        assert_eq!(seen[1].method, "DELETE");
        assert_eq!(seen[1].url, "http://h.test/sync/push/register");
        assert_eq!(seen[1].body, None);
    }

    #[tokio::test]
    async fn token_expiry_fields() {
        let api = api(
            201,
            &format!(r#"{{"token":"{}","id":4}}"#, "k".repeat(43)),
            None,
        );
        for expiry in [
            TokenExpiry::Never,
            TokenExpiry::Days(30),
            TokenExpiry::At(99),
        ] {
            let t = api
                .create_token(&token(), "n", &["sync".to_string()], expiry)
                .await
                .unwrap();
            assert_eq!(t.id, 4);
        }
        let seen = api.http.seen.borrow();
        let body = |i: usize| -> serde_json::Value {
            serde_json::from_slice(seen[i].body.as_ref().unwrap()).unwrap()
        };
        assert_eq!(body(0), json!({ "name": "n", "scopes": ["sync"] }));
        assert_eq!(body(1)["expires_days"], json!(30));
        assert_eq!(body(2)["expires_ms"], json!(99));
    }

    #[test]
    fn me_without_uid_parses() {
        let body = json!({
            "email": "a@example.test",
            "email_verified": true,
            "client_id": Uuid::nil().to_string(),
            "key_format": 2,
        });
        let me: Me = serde_json::from_value(body).unwrap();
        assert_eq!(me.uid, None);
    }

    #[test]
    fn account_types_serialize_for_the_web() {
        let me = Me {
            email: "a@example.test".into(),
            email_verified: true,
            uid: None,
            client_id: Uuid::nil(),
            key_format: 2,
            billing: None,
        };
        let v = serde_json::to_value(&me).unwrap();
        let mut keys: Vec<_> = v.as_object().unwrap().keys().cloned().collect();
        keys.sort();
        assert_eq!(
            keys,
            ["client_id", "email", "email_verified", "key_format", "uid"]
        );
        assert_eq!(v["key_format"], json!(2));
        assert_eq!(v["client_id"], json!(Uuid::nil().to_string()));

        let s = SessionInfo {
            id: 3,
            kind: "device".into(),
            name: "laptop".into(),
            scopes: vec!["sync".into()],
            created_ms: 10,
            last_used_ms: 20,
            expires_ms: None,
            current: true,
        };
        assert_eq!(
            serde_json::to_value(&s).unwrap(),
            json!({
                "id": 3, "kind": "device", "name": "laptop", "scopes": ["sync"],
                "created_ms": 10, "last_used_ms": 20, "expires_ms": null, "current": true,
            })
        );

        let info = ServerInfo {
            signup: "open".into(),
            smtp: false,
            email_confirmation: true,
            version: "1".into(),
            push: true,
            vapid_public_key: Some("K".into()),
            billing: false,
            min_app: Some("0.16.0".into()),
        };
        assert_eq!(
            serde_json::to_value(&info).unwrap(),
            json!({
                "signup": "open", "smtp": false, "email_confirmation": true, "version": "1",
                "push": true, "vapid_public_key": "K", "billing": false, "min_app": "0.16.0",
            })
        );

        use crate::link_device::LinkState;
        let asks = LinkState::Asks {
            device_name: "Pixel".into(),
            numbers: [27, 64, 81],
        };
        assert_eq!(
            serde_json::to_value(&asks).unwrap(),
            json!({ "state": "asks", "device_name": "Pixel", "numbers": [27, 64, 81] })
        );

        let strength = crate::strength::Strength {
            score: 1,
            warning: Some("w".into()),
            suggestions: vec!["s".into()],
        };
        assert_eq!(
            serde_json::to_value(&strength).unwrap(),
            json!({ "score": 1, "warning": "w", "suggestions": ["s"] })
        );
    }

    #[tokio::test]
    async fn check_password_posts_the_password() {
        let api = api(204, "", None);
        api.check_password(&token(), "pw").await.unwrap();
        let seen = api.http.seen.borrow();
        assert_eq!(seen[0].method, "POST");
        assert_eq!(seen[0].url, "http://h.test/sync/account/api/password/check");
        assert_eq!(seen[0].bearer.as_deref(), Some(token().as_str()));
        let body: serde_json::Value =
            serde_json::from_slice(seen[0].body.as_ref().unwrap()).unwrap();
        assert_eq!(body, json!({ "password": "pw" }));
    }

    #[test]
    fn an_error_body_without_a_message_still_parses() {
        let resp = HttpResponse {
            status: 400,
            body: br#"{"error":"email_invalid"}"#.to_vec(),
            retry_after: None,
        };
        match error_of(&resp) {
            VelvetError::Account {
                status,
                code,
                message,
            } => {
                assert_eq!((status, code.as_str()), (400, "email_invalid"));
                assert_eq!(message, "the server answered HTTP 400");
            }
            e => panic!("{e:?}"),
        }
    }
}
