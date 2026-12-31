//! Billing through Stripe, for a server that sells sync. Off unless the
//! `STRIPE_*` settings are there; then the account API gains `billing/plan`,
//! `billing/checkout` and `billing/portal`, and Stripe calls
//! `<prefix>/billing/webhook`.
//!
//! What an account has paid for is only ever written from Stripe's own answer
//! ([`refresh`]). A webhook's content is never used for it: it only says which
//! customer to ask about. Every account is asked about again once a day
//! ([`refresh_due`]), so a lost webhook is made up for. When Stripe can't be
//! reached, the last answer stays.

mod lapse;
pub(crate) mod stripe;
mod text;

use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::OwnedRwLockWriteGuard;
use tracing::{info, warn};

use crate::AppState;
use crate::accounts::api::{
    ApiError, ApiResult, client_ip, device_caller, limit, read_json, read_json_or_default,
};
use crate::accounts::db::{Account, Billing, DbError, EmailPurpose, FreeSignup};
use crate::accounts::secret::normalize_new_email;
use crate::config::StripeConfig;
use crate::gate::json_response;
use crate::locks::ClientLocks;
use crate::mail;
pub(crate) use lapse::Stage;
use stripe::{Client, StripeError};

const MINUTE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(60 * 60);
const DAY: Duration = Duration::from_secs(24 * 60 * 60);
const HOUR_MS: i64 = 60 * 60 * 1000;
const DAY_MS: i64 = 24 * HOUR_MS;
/// Most bytes in a webhook's body.
const MAX_EVENT: usize = 1024 * 1024;

/// Billing's part of the server's state.
pub(crate) struct Service {
    cfg: StripeConfig,
    client: Client,
    /// One at a time per account (by its `uid`), so that an older answer
    /// never replaces a newer one, and two checkouts don't both go ahead.
    locks: ClientLocks,
    prices: tokio::sync::Mutex<Prices>,
}

/// Stripe's two prices, as [`plan`] shows them, and when to ask again.
#[derive(Default)]
struct Prices {
    ask_at: i64,
    prices: Option<Value>,
}

impl Service {
    pub(crate) fn new(cfg: &StripeConfig) -> Result<Service, String> {
        Ok(Service {
            client: Client::new(&cfg.api, &cfg.key)?,
            cfg: cfg.clone(),
            locks: ClientLocks::default(),
            prices: Default::default(),
        })
    }
}

/// Why asking Stripe about an account failed.
#[derive(Debug)]
pub(crate) enum Failed {
    Stripe(StripeError),
    /// What was paid for is known and stored, but not whether it was refunded,
    /// or the refunded subscription couldn't be cancelled.
    Refund(StripeError),
    Db(DbError),
}

impl std::fmt::Display for Failed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Failed::Stripe(e) => e.fmt(f),
            Failed::Refund(e) => write!(f, "checking for a refund: {e}"),
            Failed::Db(e) => e.fmt(f),
        }
    }
}

impl From<StripeError> for Failed {
    fn from(e: StripeError) -> Failed {
        Failed::Stripe(e)
    }
}

impl From<DbError> for Failed {
    fn from(e: DbError) -> Failed {
        Failed::Db(e)
    }
}

impl From<Failed> for ApiError {
    fn from(e: Failed) -> ApiError {
        match e {
            Failed::Stripe(e) | Failed::Refund(e) => {
                warn!(error = %e, "billing: Stripe failed");
                ApiError::new(StatusCode::BAD_GATEWAY, "billing_unavailable")
            }
            Failed::Db(e) => e.into(),
        }
    }
}

/// Whether Stripe still has the subscription running, paid or not: a second
/// one would charge twice.
fn is_running(status: &str) -> bool {
    matches!(
        status,
        "trialing" | "active" | "past_due" | "unpaid" | "paused"
    )
}

/// How long `sub` is paid for; `old` is what the account had before.
fn paid_until(sub: &Value, old: &Billing) -> Option<i64> {
    let time = |v: &Value| v.as_i64().map(|s| s * 1000);
    let item = &sub["items"]["data"][0];
    let (start, end) = (
        time(&item["current_period_start"]),
        time(&item["current_period_end"]),
    );
    let same = old.subscription.as_deref() == sub["id"].as_str();
    // Last seen running, it may have renewed since: that date is only old.
    let paying = matches!(old.status.as_deref(), Some("trialing" | "active"));
    let paid_before = old.paid_until_ms.filter(|_| same && !paying);
    let earliest = |at: Option<i64>| match (at, paid_before) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    };
    match sub["status"].as_str().unwrap_or_default() {
        "trialing" => time(&sub["trial_end"]).or(end),
        "active" => end,
        // Stripe moves on to the next period before that one is paid.
        "past_due" | "unpaid" | "paused" => earliest(start),
        "canceled" if sub["cancellation_details"]["reason"] == "payment_failed" => earliest(start),
        "canceled" => earliest(time(&sub["ended_at"]).or(end)),
        // Its first payment never went through.
        _ => None,
    }
}

/// Whether `list` shows that `billing`'s subscription has ended and that no
/// other one is running or starting. An empty or cut-off list shows nothing.
fn has_ended(list: &Value, billing: &Billing) -> bool {
    let subs = list["data"].as_array().map_or(&[][..], Vec::as_slice);
    let status = |s: &Value| s["status"].as_str().unwrap_or_default().to_string();
    let known = |s: &&Value| s["id"].as_str() == billing.subscription.as_deref();
    list["has_more"] != true
        && subs
            .iter()
            .find(known)
            .is_some_and(|s| status(s) == "canceled")
        && !subs
            .iter()
            .any(|s| is_running(&status(s)) || status(s) == "incomplete")
}

/// What `billing` becomes with Stripe's list of the customer's subscriptions.
/// An empty list leaves it as it is.
fn read(list: &Value, old: &Billing, free_coupon: Option<&str>) -> Billing {
    let subs = list["data"].as_array().map_or(&[][..], Vec::as_slice);
    let status = |s: &Value| s["status"].as_str().unwrap_or_default().to_string();
    let paid = |s: &Value| paid_until(s, old);
    // The one that counts: running, paid ones first, then the one paid longest.
    let best = subs.iter().max_by_key(|s| {
        let rank = match status(s).as_str() {
            "trialing" | "active" => 3,
            other if is_running(other) => 2,
            "canceled" => 1,
            _ => 0,
        };
        (rank, paid(s), s["created"].as_i64())
    });
    let mut new = old.clone();
    let Some(sub) = best else {
        return new;
    };
    let item = &sub["items"]["data"][0];
    new.paid_until_ms = paid(sub);
    new.subscription = sub["id"].as_str().map(String::from);
    new.interval = item["price"]["recurring"]["interval"]
        .as_str()
        .map(String::from);
    new.ends = sub["cancel_at_period_end"] == true || !sub["cancel_at"].is_null();
    new.free = free_coupon.is_some_and(|free| {
        let discounts = sub["discounts"].as_array().map_or(&[][..], Vec::as_slice);
        discounts.iter().any(|d| {
            let coupon = &d["source"]["coupon"];
            coupon.as_str().or(coupon["id"].as_str()) == Some(free)
        })
    });
    new.trial_used = old.trial_used || subs.iter().any(|s| !s["trial_start"].is_null());
    new.status = Some(status(sub));
    new
}

/// All the customer's subscriptions, ended ones too.
async fn subscriptions(service: &Service, customer: &str) -> Result<Value, StripeError> {
    let query = [
        ("customer", customer),
        ("status", "all"),
        ("limit", "100"),
        ("expand[]", "data.discounts"),
    ];
    service.client.get("subscriptions", &query).await
}

/// When the customer first paid anything. The refund window starts then.
async fn first_payment(service: &Service, customer: &str) -> Result<Option<i64>, StripeError> {
    let query = [("customer", customer), ("status", "paid"), ("limit", "100")];
    let list = service.client.get("invoices", &query).await?;
    let invoices = list["data"].as_array().map_or(&[][..], Vec::as_slice);
    // A trial has an invoice too, of nothing.
    let paid = invoices
        .iter()
        .filter(|i| i["amount_paid"].as_i64().is_some_and(|n| n > 0));
    let at = paid.filter_map(|i| i["status_transitions"]["paid_at"].as_i64());
    Ok(at.min().map(|s| s * 1000))
}

/// Whether the last payment for `subscription` was refunded in full.
async fn refunded(service: &Service, subscription: &str) -> Result<bool, StripeError> {
    let query = [
        ("subscription", subscription),
        ("status", "paid"),
        ("limit", "1"),
        ("expand[]", "data.payments"),
    ];
    let newest = service.client.get("invoices", &query).await?;
    let payments = &newest["data"][0]["payments"]["data"];
    let payments: Vec<&str> = payments
        .as_array()
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .filter(|p| p["status"] == "paid")
        .filter_map(|p| p["payment"]["payment_intent"].as_str())
        .collect();
    for payment in &payments {
        let query = [("payment_intent", *payment), ("limit", "100")];
        let charges = service.client.get("charges", &query).await?;
        let charges = charges["data"].as_array().map_or(&[][..], Vec::as_slice);
        // Stripe says `refunded` only once all of it is. A payment has failed
        // charges too, for each card that was refused.
        if !charges.iter().any(|c| c["refunded"] == true) {
            return Ok(false);
        }
    }
    // With no payment nothing was charged: a trial, or a free account.
    Ok(!payments.is_empty())
}

/// Cancels `account`'s subscription if its last payment was refunded in full:
/// Stripe keeps it running and would charge again. Stripe refunds on its own
/// too, as the seller. Call it holding the account's lock, right after [`ask`].
async fn end_refunded(
    state: &AppState,
    service: &Service,
    account: Account,
) -> Result<Account, Failed> {
    let b = &account.billing;
    let Some(subscription) = &b.subscription else {
        return Ok(account);
    };
    // Also while Stripe still tries to collect the next payment.
    let charges = b
        .status
        .as_deref()
        .is_some_and(|s| is_running(s) && s != "trialing");
    if !charges || b.free {
        return Ok(account);
    }
    if !refunded(service, subscription)
        .await
        .map_err(Failed::Refund)?
    {
        return Ok(account);
    }
    let path = format!("subscriptions/{subscription}");
    let cancelled = service.client.delete(&path).await;
    cancelled.map_err(Failed::Refund)?;
    info!(
        account = account.id,
        "billing: the last payment was refunded; the subscription is cancelled"
    );
    ask(state, service, account).await
}

/// Asks Stripe about `account`'s customer and stores the answer. Call it
/// holding the account's lock.
async fn ask(state: &AppState, service: &Service, account: Account) -> Result<Account, Failed> {
    let Some(customer) = account.billing.customer.clone() else {
        return Ok(account);
    };
    let list = subscriptions(service, &customer).await?;
    let old = &account.billing;
    let mut billing = read(&list, old, service.cfg.free_coupon.as_deref());
    let pays = !matches!(billing.status.as_deref(), None | Some("trialing"));
    if pays && !billing.free && billing.first_paid_ms.is_none() {
        billing.first_paid_ms = first_payment(service, &customer).await?;
    }
    if billing.status != old.status {
        info!(
            account = account.id,
            status = billing.status.as_deref().unwrap_or("none"),
            "billing: subscription changed"
        );
    }
    state.db.set_billing(account.id, billing.clone()).await?;
    Ok(Account { billing, ..account })
}

/// The account's billing lock, and the account as it is under it; `None` if
/// it is gone.
async fn lock(
    state: &AppState,
    service: &Service,
    account: &Account,
) -> Result<Option<(Vec<OwnedRwLockWriteGuard<()>>, Account)>, DbError> {
    let guard = service.locks.exclusive(&[account.uid]).await;
    let account = state.db.account_by_id(account.id).await?;
    Ok(account.map(|a| (guard, a)))
}

/// Asks Stripe what `account` has paid for and stores the answer. A refunded
/// subscription is cancelled.
pub(crate) async fn refresh(
    state: &AppState,
    service: &Service,
    account: &Account,
) -> Result<(), Failed> {
    if let Some((_guard, account)) = lock(state, service, account).await? {
        let account = ask(state, service, account).await?;
        let account = end_refunded(state, service, account).await?;
        // Only now: after a failure it stays due for the next hour's check.
        let billing = Billing {
            checked_ms: Some(state.now_ms()),
            ..account.billing
        };
        state.db.set_billing(account.id, billing).await?;
    }
    Ok(())
}

/// Asks about each account last asked about before `before_ms`. Stops when
/// Stripe can't be reached, leaving the rest for the next time. Returns how
/// many were asked about and how many failed.
pub(crate) async fn refresh_due(
    state: &AppState,
    service: &Service,
    before_ms: i64,
) -> Result<(usize, usize), Failed> {
    let (mut asked, mut failed) = (0, 0);
    for account in state.db.billing_due(before_ms).await? {
        match refresh(state, service, &account).await {
            Ok(()) => asked += 1,
            Err(Failed::Stripe(e)) if !e.is_general() => {
                warn!(account = account.id, error = %e, "billing: asking about an account failed");
                failed += 1;
            }
            // The rest, and the notices after it, don't depend on this.
            Err(Failed::Refund(e)) => {
                warn!(account = account.id, error = %e, "billing: checking for a refund failed");
                failed += 1;
            }
            Err(e) => return Err(e),
        }
    }
    Ok((asked, failed))
}

/// Whether `account` has paid for syncing. Always, with billing off.
pub(crate) fn stage(state: &AppState, account: &Account) -> Stage {
    match &state.billing {
        Some(service) => lapse::stage(&service.cfg, &account.billing, state.now_ms()),
        None => Stage::On,
    }
}

/// The sweeper's part: the free subscriptions that are still to be made, the
/// daily check, then the emails and deletions that are due.
pub(crate) async fn sweep(state: &AppState) {
    let Some(service) = &state.billing else {
        return;
    };
    // An address can be confirmed until then.
    let kept = state.cfg.limits.unconfirmed.as_millis() as i64 + DAY_MS;
    let waiting = state.db.waiting_free_signups(state.now_ms() - kept).await;
    match waiting {
        Ok(waiting) => {
            for account in waiting {
                make_free(state, account).await;
            }
        }
        Err(e) => warn!(error = %e, "billing: listing the free sign-ups failed"),
    }
    if let Err(e) = refresh_due(state, service, state.now_ms() - DAY_MS).await {
        return warn!(error = %e, "billing: the daily check stopped; it goes on next hour");
    }
    if let Err(e) = lapse::sweep(state, service).await {
        warn!(error = %e, "billing: the notices stopped; they go on next hour");
    }
}

/// Closes the customer's open checkout pages, so that none can be paid later.
async fn close_pages(service: &Service, customer: &str) -> Result<(), StripeError> {
    let query = [("customer", customer), ("status", "open"), ("limit", "100")];
    let open = service.client.get("checkout/sessions", &query).await?;
    for page in open["data"].as_array().map_or(&[][..], Vec::as_slice) {
        let id = page["id"].as_str().unwrap_or_default();
        let path = format!("checkout/sessions/{id}/expire");
        match service.client.post(&path, &[]).await {
            // 400: paid or expired since.
            Ok(_)
            | Err(StripeError {
                status: Some(400), ..
            }) => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

/// What [`end_for_deletion`] leaves to do.
#[derive(Default)]
pub(crate) struct Ended {
    /// Subject and body of the email to send once the account is gone.
    pub(crate) mail: Option<(&'static str, String)>,
    _guard: Vec<OwnedRwLockWriteGuard<()>>,
}

/// Ends everything the account pays for, before it is deleted: closes its open
/// checkout pages and cancels its subscriptions at once, free ones too. Without
/// Stripe's word that none is left it fails, and nothing may be deleted. Keep
/// what it returns until the account is gone: no checkout starts meanwhile.
pub(crate) async fn end_for_deletion(
    state: &AppState,
    account: &Account,
) -> Result<Ended, ApiError> {
    let Some(service) = &state.billing else {
        return Ok(Ended::default());
    };
    let Some((guard, account)) = lock(state, service, account).await? else {
        return Ok(Ended::default());
    };
    let Some(customer) = account.billing.customer.clone() else {
        return Ok(Ended {
            mail: None,
            _guard: guard,
        });
    };
    // What the email says is about the subscription as it was.
    let account = ask(state, service, account).await?;
    let mail = text::deletion(&service.cfg, &account.billing, state.now_ms())
        .map(|what| text::deleted_mail(&service.cfg, what));
    cancel_all(service, &customer).await.map_err(Failed::from)?;
    let id = account.id;
    let billing = ask(state, service, account).await?.billing;
    if billing.status.as_deref().is_some_and(is_running) {
        warn!(
            account = id,
            "billing: a subscription is still running after its cancel"
        );
        return Err(ApiError::new(
            StatusCode::BAD_GATEWAY,
            "billing_unavailable",
        ));
    }
    Ok(Ended {
        mail,
        _guard: guard,
    })
}

async fn cancel_all(service: &Service, customer: &str) -> Result<(), StripeError> {
    close_pages(service, customer).await?;
    let list = subscriptions(service, customer).await?;
    for sub in list["data"].as_array().map_or(&[][..], Vec::as_slice) {
        let status = sub["status"].as_str().unwrap_or_default();
        if !is_running(status) && status != "incomplete" {
            continue;
        }
        let id = sub["id"].as_str().unwrap_or_default();
        match service.client.delete(&format!("subscriptions/{id}")).await {
            // 400, 404: it ended since.
            Ok(_)
            | Err(StripeError {
                status: Some(400 | 404),
                ..
            }) => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

/// The monthly and yearly price as Stripe has them: `{month: {amount, currency},
/// year: {…}}`, the amount in the currency's smallest unit. Anyone can ask, so
/// Stripe is asked once an hour, and once a minute while that fails; meanwhile
/// the last answer stays, if there is one.
async fn prices(state: &AppState, service: &Service) -> Option<Value> {
    let now = state.now_ms();
    let mut kept = service.prices.lock().await;
    if now < kept.ask_at && kept.ask_at - now <= HOUR_MS {
        return kept.prices.clone();
    }
    match ask_prices(service).await {
        Ok(prices) => {
            *kept = Prices {
                ask_at: now + HOUR_MS,
                prices: Some(prices),
            }
        }
        Err(e) => {
            warn!(error = %e, "billing: asking for the prices failed");
            kept.ask_at = now + MINUTE.as_millis() as i64;
        }
    }
    kept.prices.clone()
}

async fn ask_prices(service: &Service) -> Result<Value, StripeError> {
    let cfg = &service.cfg;
    let mut prices = json!({});
    for (interval, id) in [("month", &cfg.price_month), ("year", &cfg.price_year)] {
        let price = service.client.get(&format!("prices/{id}"), &[]).await?;
        let (amount, currency) = (&price["unit_amount"], &price["currency"]);
        let every = &price["recurring"];
        if every["interval"] != interval || every["interval_count"] != 1 {
            warn!(
                price = id,
                "billing: this price isn't charged every {interval}"
            );
            return Err(StripeError::unreadable());
        }
        if !amount.is_i64() || !currency.is_string() {
            return Err(StripeError::unreadable());
        }
        prices[interval] = json!({ "amount": amount, "currency": currency });
    }
    Ok(prices)
}

/// `GET billing/plan`, for anyone: what the plan page says.
pub(crate) async fn plan(State(state): State<Arc<AppState>>, req: Request) -> ApiResult {
    let service = service(&state)?;
    let ip = client_ip(state.cfg.trust_forwarded, req.headers(), req.extensions());
    limit(&state, &format!("plan:{ip}"), 60, MINUTE)?;
    let unavailable = || ApiError::new(StatusCode::BAD_GATEWAY, "billing_unavailable");
    let mut plan = prices(&state, service).await.ok_or_else(unavailable)?;
    let cfg = &service.cfg;
    plan["trial_days"] = json!(cfg.trial_days);
    plan["refund_days"] = json!(cfg.refund_days);
    plan["countries"] = json!(cfg.countries);
    plan["terms"] = json!(cfg.terms_url);
    plan["refund_policy"] = json!(cfg.refund_policy_url);
    plan["support"] = json!(cfg.support_email);
    Ok(json_response(StatusCode::OK, plan))
}

/// `billing` in the account API's `me`; `None` with billing off.
pub(crate) async fn shown(state: &AppState, account: &Account) -> Result<Option<Value>, DbError> {
    let Some(service) = &state.billing else {
        return Ok(None);
    };
    let (cfg, b) = (&service.cfg, &account.billing);
    let stage = lapse::stage(cfg, b, state.now_ms());
    let (sync_off, delete) = lapse::days(state, cfg, account).await?.unzip();
    let warning =
        text::deletion(cfg, b, state.now_ms()).map(|what| text::delete_warning(cfg, what));
    Ok(Some(json!({
        "status": b.status.as_deref().unwrap_or("none"),
        "interval": b.interval,
        "free": b.free,
        "ends": b.ends,
        "paid_until": b.paid_until_ms,
        "trial_used": b.trial_used,
        "sync": stage.as_str(),
        "sync_message": text::sync_message(stage),
        "sync_off_on": sync_off,
        "delete_on": delete,
        "delete_warning": warning,
        "refund_policy": cfg.refund_policy_url,
        "page": format!("{}/#/billing", state.cfg.web_url),
    })))
}

/// The longest consent text, in characters: what a metadata value in Stripe
/// holds.
const MAX_CONSENT: usize = 500;

#[derive(Deserialize)]
struct CheckoutBody {
    interval: Interval,
    /// What the person agreed to, as they read it.
    consent: String,
    /// From a free link.
    code: Option<String>,
    /// Where the person says they live. Only compared, never kept.
    country: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Interval {
    Month,
    Year,
}

fn service(state: &AppState) -> Result<&Service, ApiError> {
    let none = || ApiError::new(StatusCode::NOT_FOUND, "not_found");
    state.billing.as_ref().ok_or_else(none)
}

/// The signed-in device's account, at most 10 times a minute.
async fn begin(state: &AppState, headers: &HeaderMap) -> Result<Account, ApiError> {
    let caller = device_caller(state, headers).await?;
    limit(state, &format!("billing:{}", caller.account.id), 10, MINUTE)?;
    Ok(caller.account)
}

/// [`lock`] for a request. Read its body first: the sweep waits for this lock,
/// and a body can take forever to arrive.
async fn lock_or_refuse(
    state: &AppState,
    service: &Service,
    account: &Account,
) -> Result<(Vec<OwnedRwLockWriteGuard<()>>, Account), ApiError> {
    lock(state, service, account)
        .await?
        .ok_or_else(|| ApiError::new(StatusCode::UNAUTHORIZED, "signed_out"))
}

fn page(answer: &Value) -> ApiResult {
    match answer["url"].as_str() {
        Some(url) => Ok(json_response(StatusCode::OK, json!({ "url": url }))),
        None => Err(ApiError::new(
            StatusCode::BAD_GATEWAY,
            "billing_unavailable",
        )),
    }
}

/// `STRIPE_FREE_COUPON`, if it is 100% off, forever. Any other would ask for a
/// card at some point.
async fn free_coupon(service: &Service) -> Result<Option<&str>, StripeError> {
    let Some(coupon) = service.cfg.free_coupon.as_deref() else {
        return Ok(None);
    };
    let path = format!("coupons/{coupon}");
    let found = service.client.get(&path, &[]).await?;
    let fits = found["percent_off"].as_f64() == Some(100.0) && found["duration"] == "forever";
    Ok(fits.then_some(coupon))
}

/// The promotion code `code`, if it can still be used and gives a free account.
async fn free_code(service: &Service, code: &str) -> Result<String, ApiError> {
    let invalid = || ApiError::new(StatusCode::NOT_FOUND, "code_invalid");
    let code = code.trim();
    if code.is_empty() {
        return Err(invalid());
    }
    let query = [("code", code), ("active", "true"), ("limit", "1")];
    let found = service.client.get("promotion_codes", &query).await;
    let found = &found.map_err(Failed::from)?["data"][0];
    let coupon = &found["promotion"]["coupon"];
    let coupon = coupon.as_str().or(coupon["id"].as_str());
    let same = |c: &str| c.eq_ignore_ascii_case(code);
    let id = found["id"].as_str().ok_or_else(invalid)?;
    if !found["code"].as_str().is_some_and(same) || coupon != service.cfg.free_coupon.as_deref() {
        return Err(invalid());
    }
    if free_coupon(service).await.map_err(Failed::from)?.is_none() {
        warn!("billing: STRIPE_FREE_COUPON isn't 100% off forever; its codes are refused");
        return Err(invalid());
    }
    Ok(id.to_string())
}

/// What a sign-up through a free link says.
#[derive(Deserialize)]
pub(crate) struct FreeLink {
    code: String,
    /// As in [`CheckoutBody`].
    consent: String,
    country: Option<String>,
}

/// Refuses what [`checkout`] refuses too: no consent, a country it isn't sold
/// in, a code that can't be used.
pub(crate) async fn check_free_link(
    state: &AppState,
    link: FreeLink,
) -> Result<FreeSignup, ApiError> {
    let service = service(state)?;
    check_terms(service, &link.consent, link.country.as_deref())?;
    Ok(FreeSignup {
        promotion: free_code(service, &link.code).await?,
        consent: link.consent,
        agreed_ms: state.now_ms(),
    })
}

fn check_terms(service: &Service, consent: &str, country: Option<&str>) -> Result<(), ApiError> {
    if consent.trim().is_empty() || consent.chars().count() > MAX_CONSENT {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "bad_request"));
    }
    if let Some(sold_in) = &service.cfg.countries
        && !country.is_some_and(|c| sold_in.iter().any(|s| s == c))
    {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "country_unavailable"));
    }
    Ok(())
}

/// Makes the free subscription `account` signed up for, if it did and doesn't
/// have it yet. Someone is waiting: after 10 seconds it goes on without them.
pub(crate) async fn start_free(state: &Arc<AppState>, account: i64) {
    let state = state.clone();
    let making = tokio::spawn(async move { make_free(&state, account).await });
    let _ = tokio::time::timeout(Duration::from_secs(10), making).await;
}

/// The address must be confirmed. After a failure the sweeper tries again.
async fn make_free(state: &AppState, account: i64) {
    if let Err(e) = try_make_free(state, account).await {
        warn!(account, error = %e, "billing: a free subscription wasn't made; it goes on next hour");
    }
}

async fn try_make_free(state: &AppState, account: i64) -> Result<(), String> {
    let failed = |e: DbError| e.to_string();
    let Some(service) = &state.billing else {
        return Ok(());
    };
    let Some(free) = state.db.free_signup(account).await.map_err(failed)? else {
        return Ok(());
    };
    let Some(account) = state.db.account_by_id(account).await.map_err(failed)? else {
        return Ok(());
    };
    if !account.email_verified {
        return Ok(());
    }
    let agreed_at = text::iso_time(free.agreed_ms);
    let with = [
        ("discounts[0][promotion_code]", free.promotion.as_str()),
        ("metadata[velvet_consent]", &free.consent),
        ("metadata[velvet_consent_at]", &agreed_at),
    ];
    give(state, service, &account, &with).await?;
    let done = state.db.delete_free_signup(account.id).await;
    done.map_err(failed)
}

/// The account's Stripe customer, made if it has none. Under the account's lock.
async fn customer_of(
    state: &AppState,
    service: &Service,
    account: &Account,
) -> Result<String, Failed> {
    if let Some(customer) = &account.billing.customer {
        return Ok(customer.clone());
    }
    let uid = account.uid.to_string();
    let form = [
        ("email", account.email.as_str()),
        ("metadata[velvet_account]", &uid),
    ];
    let made = service.client.post("customers", &form).await?;
    let Some(customer) = made["id"].as_str() else {
        return Err(StripeError::unreadable().into());
    };
    let stored = state
        .db
        .set_stripe_customer(account.id, customer.to_string());
    Ok(stored.await?)
}

/// What [`comp`] did.
pub(crate) enum Comped {
    Now,
    Already,
    /// It pays for a subscription, or has a trial.
    Pays,
}

/// Gives `account` a free subscription, without the person doing anything.
pub(crate) async fn comp(
    state: &AppState,
    service: &Service,
    account: &Account,
) -> Result<Comped, String> {
    let set = "Set STRIPE_FREE_COUPON to a coupon of 100% off, forever.";
    let coupon = free_coupon(service).await.map_err(|e| e.to_string())?;
    let with = [("discounts[0][coupon]", coupon.ok_or(set)?)];
    give(state, service, account, &with).await
}

/// Makes `account` a subscription, `with` a discount that makes it free, unless
/// it has one.
async fn give(
    state: &AppState,
    service: &Service,
    account: &Account,
    with: &[(&str, &str)],
) -> Result<Comped, String> {
    let failed = |e: Failed| e.to_string();
    let locked = lock(state, service, account).await;
    let (_guard, account) = locked
        .map_err(|e| e.to_string())?
        .ok_or("The account is gone.")?;
    let customer = customer_of(state, service, &account)
        .await
        .map_err(failed)?;
    close_pages(service, &customer)
        .await
        .map_err(|e| e.to_string())?;
    let with_customer = |a: Account| Account {
        billing: Billing {
            customer: Some(customer.clone()),
            ..a.billing
        },
        ..a
    };
    let account = ask(state, service, with_customer(account))
        .await
        .map_err(failed)?;
    if account.billing.status.as_deref().is_some_and(is_running) {
        return Ok(match account.billing.free {
            true => Comped::Already,
            false => Comped::Pays,
        });
    }
    let mut form = vec![
        ("customer", customer.as_str()),
        ("items[0][price]", &service.cfg.price_month),
    ];
    form.extend(with);
    let made = service.client.post("subscriptions", &form).await;
    made.map_err(|e| e.to_string())?;
    // The running server may have opened one meanwhile.
    close_pages(service, &customer)
        .await
        .map_err(|e| format!("it has one, but closing its checkout pages failed: {e}"))?;
    let account = ask(state, service, account).await.map_err(failed)?;
    match account.billing.free && account.billing.status.as_deref() == Some("active") {
        true => Ok(Comped::Now),
        false => Err("Stripe doesn't show the free subscription yet. Run billing-refresh.".into()),
    }
}

/// The account a customer made in Stripe's dashboard is for: its metadata
/// `velvet_account` has the account's id (`admin list`). Links the two.
async fn link_customer(
    state: &AppState,
    service: &Service,
    customer: &str,
) -> Result<Option<Account>, Failed> {
    let found = match service
        .client
        .get(&format!("customers/{customer}"), &[])
        .await
    {
        Ok(found) => found,
        Err(e) if !e.is_general() => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let uid = found["metadata"]["velvet_account"].as_str();
    let Some(uid) = uid.and_then(|u| uuid::Uuid::parse_str(u.trim()).ok()) else {
        return Ok(None);
    };
    let Some(account) = state.db.account_by_uid(uid).await? else {
        return Ok(None);
    };
    let Some((_guard, account)) = lock(state, service, &account).await? else {
        return Ok(None);
    };
    match account.billing.customer.as_deref() {
        Some(known) if known == customer => Ok(Some(account)),
        Some(_) => {
            warn!(
                account = account.id,
                "billing: a second Stripe customer names this account; it is ignored"
            );
            Ok(None)
        }
        None => {
            let id = account.id;
            let stored = state.db.set_stripe_customer(id, customer.to_string());
            if stored.await? != customer {
                return Ok(None);
            }
            info!(account = id, "billing: linked to a customer made in Stripe");
            Ok(state.db.account_by_id(id).await?)
        }
    }
}

/// `POST billing/checkout {interval, consent, code?, country?}` -> `{url}`, from a device: Stripe's page
/// for a new subscription, with a free trial if the account never had one.
/// `409 already_subscribed` while one is running. The consent goes into
/// the subscription's metadata in Stripe, as proof that outlives the account;
/// Velvet keeps no copy (but see [`FreeSignup`], until it is there).
/// With `code`, from a free link, it is free for good and asks for no card; `404
/// code_invalid` if the code can't be used. `403 country_unavailable` unless
/// `country` is one of `BILLING_COUNTRIES`, if that is set.
pub(crate) async fn checkout(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    body: Body,
) -> ApiResult {
    let service = service(&state)?;
    let account = begin(&state, &headers).await?;
    let CheckoutBody {
        interval,
        consent,
        code,
        country,
    } = read_json(body).await?;
    check_terms(service, &consent, country.as_deref())?;
    let promotion = match &code {
        Some(code) => Some(free_code(service, code).await?),
        None => None,
    };
    let (_guard, mut account) = lock_or_refuse(&state, service, &account).await?;
    // The body may have taken a while: still signed in?
    device_caller(&state, &headers).await?;
    let known = account.billing.customer.is_some();
    let customer = customer_of(&state, service, &account).await?;
    if known {
        close_pages(service, &customer)
            .await
            .map_err(Failed::from)?;
        account = ask(&state, service, account).await?;
    }
    if account.billing.status.as_deref().is_some_and(is_running) {
        return Err(ApiError::new(StatusCode::CONFLICT, "already_subscribed"));
    }
    let agreed_at = text::iso_time(state.now_ms());
    let web = &state.cfg.web_url;
    let (done, cancelled) = (
        format!("{web}/#/billing/done"),
        format!("{web}/#/billing/cancelled"),
    );
    let price = match interval {
        Interval::Month => &service.cfg.price_month,
        Interval::Year => &service.cfg.price_year,
    };
    let days = service.cfg.trial_days.to_string();
    let mut form = vec![
        ("mode", "subscription"),
        ("customer", &customer),
        ("line_items[0][price]", price),
        ("line_items[0][quantity]", "1"),
        ("success_url", &done),
        ("cancel_url", &cancelled),
        ("subscription_data[metadata][velvet_consent]", &consent),
        ("subscription_data[metadata][velvet_consent_at]", &agreed_at),
    ];
    if let Some(promotion) = &promotion {
        // No money moves, so it needs no card and no Managed Payments.
        form.extend([
            ("managed_payments[enabled]", "false"),
            ("payment_method_collection", "if_required"),
            ("discounts[0][promotion_code]", promotion),
        ]);
    } else {
        form.push(("managed_payments[enabled]", "true"));
    }
    if promotion.is_none() && service.cfg.trial_days > 0 && !account.billing.trial_used {
        // The card is taken at the start. If it is removed, the subscription
        // ends with the trial.
        form.extend([
            ("payment_method_collection", "always"),
            ("subscription_data[trial_period_days]", days.as_str()),
            (
                "subscription_data[trial_settings][end_behavior][missing_payment_method]",
                "cancel",
            ),
        ]);
    }
    let made = service.client.post("checkout/sessions", &form).await;
    let made = made.map_err(Failed::from)?;
    // `admin comp` runs in its own process, without this lock.
    let list = subscriptions(service, &customer)
        .await
        .map_err(Failed::from)?;
    let subs = list["data"].as_array().map_or(&[][..], Vec::as_slice);
    if subs
        .iter()
        .any(|s| s["status"].as_str().is_some_and(is_running))
    {
        close_pages(service, &customer)
            .await
            .map_err(Failed::from)?;
        return Err(ApiError::new(StatusCode::CONFLICT, "already_subscribed"));
    }
    page(&made)
}

#[derive(Default, Deserialize)]
struct PortalBody {
    open: Option<Open>,
}

/// The step the portal opens at.
#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Open {
    Cancel,
    Card,
}

/// `POST billing/portal {open?}` -> `{url}`, from a device: Stripe's page to manage
/// the subscription, or its `cancel` or `card` step. `409 no_subscription`
/// for an account that never had one.
pub(crate) async fn portal(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    body: Body,
) -> ApiResult {
    let service = service(&state)?;
    let account = begin(&state, &headers).await?;
    let PortalBody { open } = read_json_or_default(body).await?;
    let back = format!("{}/#/billing/done", state.cfg.web_url);
    open_portal(&state, service, &account, open, &back).await
}

/// Stripe's portal for `account`, at `open`; it leads to `back` in the end.
async fn open_portal(
    state: &AppState,
    service: &Service,
    account: &Account,
    open: Option<Open>,
    back: &str,
) -> ApiResult {
    let (_guard, account) = lock_or_refuse(state, service, account).await?;
    let Some(customer) = &account.billing.customer else {
        return Err(ApiError::new(StatusCode::CONFLICT, "no_subscription"));
    };
    let plain = vec![("customer", customer.as_str()), ("return_url", back)];
    let mut form = plain.clone();
    let b = &account.billing;
    let running = b.status.as_deref().is_some_and(is_running) && !b.ends;
    match (open, &b.subscription) {
        (Some(Open::Card), _) => form.push(("flow_data[type]", "payment_method_update")),
        (Some(Open::Cancel), Some(sub)) if running => form.extend([
            ("flow_data[type]", "subscription_cancel"),
            ("flow_data[subscription_cancel][subscription]", sub),
        ]),
        _ => {}
    }
    let post = |form| async move { service.client.post("billing_portal/sessions", form).await };
    let made = match post(&form).await {
        // It ended, or is to end, since Stripe was last asked: the plain page
        // shows that.
        Err(e) if e.status == Some(400) && form.len() > plain.len() => {
            warn!(error = %e, "billing: the portal didn't open at its step; opening its first page");
            post(&plain).await
        }
        made => made,
    };
    page(&made.map_err(Failed::from)?)
}

/// The caller's address, at most 10 times an hour for `what`: these answer
/// anyone, and send email.
fn limit_stranger(state: &AppState, req: &Request, what: &str) -> Result<(), ApiError> {
    let ip = client_ip(state.cfg.trust_forwarded, req.headers(), req.extensions());
    limit(state, &format!("{what}:{ip}"), 10, HOUR)
}

#[derive(Deserialize)]
struct CancelRequestBody {
    email: String,
}

/// `POST billing/cancel/request {email}`, for anyone: emails the account's
/// address a link to cancel. `202` whether or not there is such an account.
pub(crate) async fn cancel_request(State(state): State<Arc<AppState>>, req: Request) -> ApiResult {
    service(&state)?;
    limit_stranger(&state, &req, "cancel-ip")?;
    let CancelRequestBody { email } = read_json(req.into_body()).await?;
    let accepted = Ok(StatusCode::ACCEPTED.into_response());
    let Some(account) = state.db.account_by_email(&email).await? else {
        return accepted;
    };
    let key = format!("cancel:{}", account.id);
    let per_hour = state.cfg.limits.rate_reset_per_hour;
    if account.billing.customer.is_none() || !state.limiter.check(&key, per_hour, HOUR) {
        return accepted;
    }
    let now = state.now_ms();
    let expires = now + state.cfg.limits.reset_link.as_millis() as i64;
    let (_, token) = state
        .db
        .create_email_token(account.id, EmailPurpose::Cancel, expires, now)
        .await?;
    let (subject, body) = mail::cancel_mail(&state.cfg.web_url, &token);
    state.send_mail(account.email, subject, body);
    accepted
}

#[derive(Deserialize)]
struct CancelBody {
    token: String,
}

/// `POST billing/cancel {token}` -> `{url}`, with the token of an emailed link:
/// Stripe's page to cancel. The link works until it expires, since the page may
/// have to be opened again.
pub(crate) async fn cancel(State(state): State<Arc<AppState>>, req: Request) -> ApiResult {
    let service = service(&state)?;
    let ip = client_ip(state.cfg.trust_forwarded, req.headers(), req.extensions());
    limit(&state, &format!("cancel-open:{ip}"), 10, MINUTE)?;
    let CancelBody { token } = read_json(req.into_body()).await?;
    let invalid = || ApiError::new(StatusCode::BAD_REQUEST, "token_invalid");
    let id = state
        .db
        .email_token_account(&token, EmailPurpose::Cancel, state.now_ms())
        .await?
        .ok_or_else(invalid)?;
    let account = state.db.account_by_id(id).await?.ok_or_else(invalid)?;
    let back = format!("{}/#/cancel/done", state.cfg.web_url);
    open_portal(&state, service, &account, Some(Open::Cancel), &back).await
}

/// The most withdrawals an hour, from everyone together.
const MAX_WITHDRAWALS: u32 = 60;

#[derive(Deserialize)]
struct WithdrawBody {
    name: String,
    email: String,
}

/// `POST billing/withdraw {name, email}`, for anyone: a withdrawal from the
/// contract, which counts from now. Support gets it, and `email` a receipt.
/// Nothing is cancelled or refunded here, since nobody proved who they are, and
/// the answer never says whether there is such an account.
pub(crate) async fn withdraw(State(state): State<Arc<AppState>>, req: Request) -> ApiResult {
    let service = service(&state)?;
    limit_stranger(&state, &req, "withdraw-ip")?;
    let WithdrawBody { name, email } = read_json(req.into_body()).await?;
    let email =
        normalize_new_email(&email).map_err(|code| ApiError::new(StatusCode::BAD_REQUEST, code))?;
    let name = text::plain_name(&name);
    if !name.chars().any(char::is_alphabetic) {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "bad_request"));
    }
    limit(&state, &format!("withdraw:{email}"), 3, HOUR)?;
    // Support's inbox, and the mail other people wait for.
    limit(&state, "withdraw", MAX_WITHDRAWALS, HOUR)?;
    let withdrawal = text::Withdrawal {
        name: &name,
        email: &email,
        at_ms: state.now_ms(),
    };
    // Only once support has it does the person hear that it arrived.
    let (subject, body) = text::withdrawal_notice(&withdrawal);
    let sent = match &state.mailer {
        Some(mailer) => mailer
            .send(&service.cfg.support_email, subject, &body)
            .await
            .is_ok(),
        None => false,
    };
    if !sent {
        warn!(
            "billing: a withdrawal couldn't be sent to support; the person was told to try again"
        );
        return Err(ApiError::new(StatusCode::BAD_GATEWAY, "mail_failed"));
    }
    let (subject, body) = text::withdrawal_receipt(&service.cfg, &withdrawal);
    state.send_mail(email, subject, body);
    Ok(StatusCode::ACCEPTED.into_response())
}

/// The most emails a day to one address about the waiting list: anyone can type
/// in anyone's.
const MAX_WAITING_MAILS: u32 = 3;

/// The most entries on the waiting list an hour, from everyone together: each
/// sends an email, and other people wait for theirs.
const MAX_WAITING: u32 = 300;

#[derive(Deserialize)]
struct WaitBody {
    email: String,
    country: String,
}

/// `POST billing/waiting {email, country}`, for anyone: emails a link that puts
/// the address on the list of who to tell when it opens in `country`.
pub(crate) async fn wait(State(state): State<Arc<AppState>>, req: Request) -> ApiResult {
    let service = service(&state)?;
    limit_stranger(&state, &req, "waiting-ip")?;
    let WaitBody { email, country } = read_json(req.into_body()).await?;
    let email =
        normalize_new_email(&email).map_err(|code| ApiError::new(StatusCode::BAD_REQUEST, code))?;
    let code = country.len() == 2 && country.bytes().all(|b| b.is_ascii_uppercase());
    if !code || sold_in(service, &country) {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "bad_request"));
    }
    let accepted = Ok(StatusCode::ACCEPTED.into_response());
    let key = format!("waiting:{email}");
    if !state.limiter.check(&key, MAX_WAITING_MAILS, DAY) {
        return accepted;
    }
    limit(&state, "waiting", MAX_WAITING, HOUR)?;
    let token = state
        .db
        .add_waiting(&email, &country, state.now_ms())
        .await?;
    let (subject, body) = mail::waiting_mail(&state.cfg.web_url, &token);
    state.send_mail(email, subject, body);
    accepted
}

fn sold_in(service: &Service, country: &str) -> bool {
    let has = |sold: &Vec<String>| sold.iter().any(|c| c == country);
    service.cfg.countries.as_ref().is_none_or(has)
}

#[derive(Deserialize)]
struct WaitLink {
    token: String,
}

async fn wait_link(state: &AppState, req: Request) -> Result<String, ApiError> {
    service(state)?;
    let ip = client_ip(state.cfg.trust_forwarded, req.headers(), req.extensions());
    limit(state, &format!("waiting-open:{ip}"), 10, MINUTE)?;
    let WaitLink { token } = read_json(req.into_body()).await?;
    Ok(token)
}

/// `POST billing/waiting/confirm {token}` -> `{country}`, with the emailed
/// link's token. It can be opened again. `409 already_open` once it is sold there:
/// the person knows now, so the address goes.
pub(crate) async fn wait_confirm(State(state): State<Arc<AppState>>, req: Request) -> ApiResult {
    let token = wait_link(&state, req).await?;
    let service = service(&state)?;
    if let Some((email, country)) = state.db.waiting(&token).await?
        && sold_in(service, &country)
    {
        state.db.forget_waiting(&email, &country).await?;
        return Err(ApiError::new(StatusCode::CONFLICT, "already_open"));
    }
    let now = state.now_ms();
    let after = now - state.cfg.limits.unconfirmed.as_millis() as i64;
    match state.db.confirm_waiting(&token, after, now).await? {
        Some(country) => Ok(json_response(StatusCode::OK, json!({ "country": country }))),
        None => Err(ApiError::new(StatusCode::BAD_REQUEST, "token_invalid")),
    }
}

/// `POST billing/waiting/remove {token}`: takes the address off the list.
pub(crate) async fn wait_remove(State(state): State<Arc<AppState>>, req: Request) -> ApiResult {
    let token = wait_link(&state, req).await?;
    match state.db.remove_waiting(&token).await? {
        true => Ok(StatusCode::NO_CONTENT.into_response()),
        false => Err(ApiError::new(StatusCode::BAD_REQUEST, "token_invalid")),
    }
}

/// Emails everyone who waits for `country` that it is sold there now, and
/// forgets each address once its email went out: (sent, failed).
pub(crate) async fn tell_waiting(
    state: &AppState,
    country: &str,
    postal: &str,
) -> Result<(u64, u64), String> {
    let service = state.billing.as_ref().ok_or("Billing is off.")?;
    let mailer = state.mailer.as_ref().ok_or("Email is off.")?;
    if !sold_in(service, country) {
        return Err(format!("{country} isn't in BILLING_COUNTRIES."));
    }
    let failed = |e: DbError| format!("using the database failed: {e}");
    let (subject, body) = mail::waiting_over_mail(&state.cfg.web_url, postal);
    let (mut sent, mut kept) = (0, 0);
    for email in state.db.waiting_for(country).await.map_err(failed)? {
        // One at a time, so that a stop tells at most one person twice.
        if let Err(e) = mailer.send(&email, subject, &body).await {
            let error = crate::redact_recipient(&format!("{e:#}"), &email);
            warn!(%error, "an email to the waiting list failed");
            kept += 1;
            continue;
        }
        state
            .db
            .forget_waiting(&email, country)
            .await
            .map_err(failed)?;
        sent += 1;
    }
    Ok((sent, kept))
}

/// The Stripe customer an event is about.
fn customer_in(event: &Value) -> Option<&str> {
    let object = &event["data"]["object"];
    let id = match object["object"] == "customer" {
        true => object["id"].as_str(),
        false => object["customer"].as_str(),
    };
    // It becomes part of an address.
    id.filter(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))
}

/// `POST <prefix>/billing/webhook`: Stripe says something changed. `400`
/// unless Stripe signed it. Asks Stripe about the event's customer; if that
/// fails, `500`, and Stripe sends the event again.
pub(crate) async fn webhook(
    State(state): State<Arc<AppState>>,
    req: Request,
) -> Result<Response, ApiError> {
    let service = service(&state)?;
    let (parts, body) = req.into_parts();
    let ip = client_ip(state.cfg.trust_forwarded, &parts.headers, &parts.extensions);
    limit(&state, &format!("webhook:{ip}"), 600, MINUTE)?;
    let body = axum::body::to_bytes(body, MAX_EVENT)
        .await
        .map_err(|_| ApiError::new(StatusCode::PAYLOAD_TOO_LARGE, "body_too_large"))?;
    let signature = parts
        .headers
        .get("stripe-signature")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    let secret = &service.cfg.webhook_secret;
    if !stripe::signed(signature, &body, secret, state.now_ms()) {
        warn!("billing: a webhook without a valid signature was refused");
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "bad_request"));
    }
    let event: Value = serde_json::from_slice(&body)
        .map_err(|_| ApiError::new(StatusCode::BAD_REQUEST, "bad_request"))?;
    let Some(customer) = customer_in(&event) else {
        return Ok(StatusCode::OK.into_response());
    };
    let account = match state.db.account_by_customer(customer).await? {
        Some(account) => Some(account),
        None => link_customer(&state, service, customer)
            .await
            .map_err(|e| {
                warn!(error = %e, "billing: asking about a customer failed");
                ApiError::internal()
            })?,
    };
    if let Some(account) = account {
        refresh(&state, service, &account).await.map_err(|e| {
            warn!(account = account.id, error = %e, "billing: a webhook's check failed");
            ApiError::internal()
        })?;
    }
    Ok(StatusCode::OK.into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sub(id: &str, status: &str, more: Value) -> Value {
        let mut s = json!({
            "id": id, "status": status, "created": 100,
            "cancel_at": null, "cancel_at_period_end": false, "ended_at": null,
            "trial_start": null, "trial_end": null, "discounts": [],
            "cancellation_details": { "reason": null },
            "items": { "data": [{
                "current_period_start": 1000, "current_period_end": 2000,
                "price": { "recurring": { "interval": "month" } },
            }] },
        });
        for (k, v) in more.as_object().unwrap() {
            s[k] = v.clone();
        }
        s
    }

    fn after(old: &Billing, subs: Vec<Value>) -> Billing {
        read(&json!({ "data": subs }), old, Some("free1"))
    }

    #[test]
    fn the_paid_date_follows_what_was_paid() {
        let none = Billing::default();
        let paid = |status: &str, more: Value| after(&none, vec![sub("s", status, more)]);
        assert_eq!(paid("active", json!({})).paid_until_ms, Some(2_000_000));
        let trial = paid("trialing", json!({ "trial_start": 1, "trial_end": 1500 }));
        assert_eq!(trial.paid_until_ms, Some(1_500_000));
        assert!(trial.trial_used);
        // Stripe has moved on to a period that isn't paid.
        for status in ["past_due", "unpaid", "paused"] {
            assert_eq!(paid(status, json!({})).paid_until_ms, Some(1_000_000));
        }
        let failed =
            json!({ "ended_at": 1700, "cancellation_details": { "reason": "payment_failed" } });
        assert_eq!(paid("canceled", failed).paid_until_ms, Some(1_000_000));
        // Ended early (a refund), or at the end of the period.
        for at in [1300, 2000] {
            let ended = paid("canceled", json!({ "ended_at": at }));
            assert_eq!(ended.paid_until_ms, Some(at * 1000));
        }
        for status in ["incomplete", "incomplete_expired"] {
            assert_eq!(paid(status, json!({})).paid_until_ms, None);
        }
    }

    #[test]
    fn of_two_ended_subscriptions_the_one_paid_longest_counts() {
        let long = sub("long", "canceled", json!({ "ended_at": 1900 }));
        let later = sub(
            "later",
            "canceled",
            json!({ "ended_at": 1200, "created": 900 }),
        );
        for subs in [vec![long.clone(), later.clone()], vec![later, long]] {
            let b = after(&Billing::default(), subs);
            assert_eq!(b.subscription.as_deref(), Some("long"));
            assert_eq!(b.paid_until_ms, Some(1_900_000));
        }
    }

    #[test]
    fn only_a_full_list_with_the_ended_subscription_shows_the_end() {
        let b = Billing {
            subscription: Some("s".into()),
            ..Billing::default()
        };
        let ended = sub("s", "canceled", json!({}));
        assert!(has_ended(&json!({ "data": [ended] }), &b));
        let other = sub("t", "canceled", json!({}));
        let running = sub("t", "past_due", json!({}));
        let starting = sub("t", "incomplete", json!({}));
        for list in [
            json!({}),
            json!({ "data": [] }),
            json!({ "data": [other] }),
            json!({ "data": [ended, running] }),
            json!({ "data": [ended, starting] }),
            json!({ "data": [ended], "has_more": true }),
            json!({ "data": [sub("s", "unpaid", json!({}))] }),
        ] {
            assert!(!has_ended(&list, &b), "{list}");
        }
    }

    #[test]
    fn an_unpaid_subscription_never_moves_the_paid_date_forward() {
        let old = Billing {
            subscription: Some("s".into()),
            paid_until_ms: Some(400_000),
            ..Billing::default()
        };
        // Unpaid for several periods, then ended.
        assert_eq!(
            after(&old, vec![sub("s", "unpaid", json!({}))]).paid_until_ms,
            Some(400_000)
        );
        let ended = sub("s", "canceled", json!({ "ended_at": 1700 }));
        assert_eq!(after(&old, vec![ended]).paid_until_ms, Some(400_000));
        // Last seen active, it may have been paid for many periods since.
        let seen_active = Billing {
            status: Some("active".into()),
            ..old.clone()
        };
        for (status, paid) in [("canceled", 1_700_000), ("past_due", 1_000_000)] {
            let now = sub("s", status, json!({ "ended_at": 1700 }));
            assert_eq!(after(&seen_active, vec![now]).paid_until_ms, Some(paid));
        }
        // Paid again, or another subscription.
        assert_eq!(
            after(&old, vec![sub("s", "active", json!({}))]).paid_until_ms,
            Some(2_000_000)
        );
        assert_eq!(
            after(&old, vec![sub("t", "past_due", json!({}))]).paid_until_ms,
            Some(1_000_000)
        );
    }

    #[test]
    fn a_running_subscription_counts_over_a_newer_ended_one() {
        let b = after(
            &Billing::default(),
            vec![
                sub("new", "incomplete_expired", json!({ "created": 300 })),
                sub(
                    "ended",
                    "canceled",
                    json!({ "created": 200, "ended_at": 1, "trial_start": 1 }),
                ),
                sub("runs", "active", json!({ "created": 100 })),
            ],
        );
        assert_eq!(b.subscription.as_deref(), Some("runs"));
        // The trial was with another one.
        assert!(b.trial_used);
        assert_eq!(b.interval.as_deref(), Some("month"));
    }

    #[test]
    fn free_and_ending_are_read() {
        let discount =
            |c: Value| json!({ "discounts": [{ "source": { "type": "coupon", "coupon": c } }] });
        let read = |more| after(&Billing::default(), vec![sub("s", "active", more)]);
        assert!(read(discount(json!("free1"))).free);
        assert!(read(discount(json!({ "id": "free1" }))).free);
        assert!(!read(discount(json!("half"))).free);
        assert!(!read(json!({})).free);
        assert!(read(json!({ "cancel_at_period_end": true })).ends);
        assert!(read(json!({ "cancel_at": 2000 })).ends);
        assert!(!read(json!({})).ends);
    }

    #[test]
    fn an_empty_list_keeps_the_last_answer() {
        let old = after(&Billing::default(), vec![sub("s", "active", json!({}))]);
        let again = after(&old, vec![]);
        assert_eq!(again, old);
    }
}
