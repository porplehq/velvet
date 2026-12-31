//! Billing, against a fake Stripe.

mod common;

use std::collections::HashMap;
use std::path::Path as FsPath;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::body::Bytes;
use axum::extract::{Request, State};
use axum::http::{Method, StatusCode};
use common::{TestServer, WEB_URL, add_version, now_ms, serve, version_id};
use ring::hmac;
use serde_json::{Value, json};
use tempfile::TempDir;
use uuid::Uuid;
use velvet_server::accounts::db::{Account, EmailPurpose, SessionKind};
use velvet_server::accounts::scopes::Scopes;
use velvet_server::mail::{Mail, Mailer, MemoryMailer};
use velvet_server::{Config, ManualClock, SignupMode, StripeConfig, VelvetServer};

const PASSWORD: &str = "correct horse";
const SECRET: &str = "whsec_test";
const DAY_MS: i64 = 86_400_000;
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// What the fake Stripe holds, and the calls it got.
#[derive(Default)]
struct Fake {
    subscriptions: Vec<Value>,
    /// Paid invoices: amount and time in seconds.
    invoices: Vec<(i64, i64)>,
    /// Charges: their payment and whether all of it was refunded. The newest
    /// invoice was paid with those named `pi_new…`.
    charges: Vec<(&'static str, bool)>,
    /// The key may not read charges.
    no_charges: bool,
    open_pages: Vec<String>,
    calls: Vec<(String, HashMap<String, String>)>,
    /// Answer every call with this status.
    down: Option<u16>,
    /// Refuse to cancel subscriptions.
    keeps: bool,
    /// Codes that work, and their coupon.
    codes: HashMap<String, String>,
    /// Answer calls to this path late.
    slow: Option<String>,
    /// Every customer gets an id of its own.
    many: bool,
    /// The free coupon's duration, if not `forever`.
    duration: Option<String>,
    /// Refuse a portal that opens at a step.
    no_steps: bool,
    /// The `velvet_account` metadata of `cus_dash`, made in the dashboard.
    dash: Option<String>,
}

type Stripe = Arc<Mutex<Fake>>;

async fn fake(State(stripe): State<Stripe>, req: Request) -> (StatusCode, String) {
    let (parts, body) = req.into_parts();
    let body: Bytes = axum::body::to_bytes(body, 1 << 20).await.unwrap();
    let slow = stripe.lock().unwrap().slow.clone();
    if slow.is_some_and(|p| parts.uri.path() == p) {
        tokio::time::sleep(Duration::from_millis(1500)).await;
    }
    let mut s = stripe.lock().unwrap();
    let is = |name: &str, value: &str| parts.headers[name] == value;
    assert!(is("authorization", "Bearer rk_test") && parts.headers.contains_key("stripe-version"));
    let form = match parts.method {
        Method::GET => parts.uri.query().unwrap_or("").to_string(),
        _ => String::from_utf8(body.to_vec()).unwrap(),
    };
    let form: HashMap<String, String> = reqwest::Url::parse(&format!("http://x/?{form}"))
        .unwrap()
        .query_pairs()
        .into_owned()
        .collect();
    let path = parts.uri.path().trim_start_matches("/v1/").to_string();
    let call = format!("{} {path}", parts.method);
    s.calls.push((call.clone(), form.clone()));
    if let Some(status) = s.down {
        let status = StatusCode::from_u16(status).unwrap();
        return (
            status,
            json!({ "error": { "type": "api_error" } }).to_string(),
        );
    }
    let answer = match call.as_str() {
        "POST customers" if s.many => json!({ "id": format!("cus_n{}", s.calls.len()) }),
        "POST customers" => json!({ "id": "cus_1" }),
        "GET customers/cus_dash" => {
            json!({ "id": "cus_dash", "metadata": { "velvet_account": s.dash } })
        }
        "GET customers/cus_1" => json!({ "id": "cus_1", "metadata": {} }),
        "GET customers/cus_other" => {
            let error = json!({ "error": { "type": "invalid_request_error" } });
            return (StatusCode::NOT_FOUND, error.to_string());
        }
        "GET promotion_codes" => {
            assert_eq!(form["active"], "true");
            let found = s.codes.get(&form["code"]);
            let promo = |c: &String| json!({ "id": "promo_1", "code": form["code"].to_uppercase(), "promotion": { "type": "coupon", "coupon": c } });
            json!({ "data": found.map(promo).into_iter().collect::<Vec<_>>() })
        }
        "GET coupons/free1" => {
            let duration = s.duration.clone().unwrap_or("forever".into());
            json!({ "id": "free1", "percent_off": 100.0, "duration": duration })
        }
        "POST subscriptions" => {
            assert_eq!(form["items[0][price]"], "price_month");
            let coupon = match form.get("discounts[0][promotion_code]") {
                Some(promo) => {
                    assert_eq!(promo, "promo_1");
                    "free1"
                }
                None => &form["discounts[0][coupon]"],
            };
            let sub = free(now_ms() + 30 * DAY_MS, coupon);
            s.subscriptions.push(sub.clone());
            sub
        }
        "GET subscriptions" => json!({ "data": s.subscriptions }),
        "GET invoices" if form.contains_key("subscription") => {
            assert_eq!(form["subscription"], "sub_1");
            assert_eq!((&*form["status"], &*form["limit"]), ("paid", "1"));
            assert_eq!(form["expand[]"], "data.payments");
            let mut paid: Vec<&str> = s.charges.iter().map(|c| c.0).collect();
            paid.retain(|p| p.starts_with("pi_new"));
            paid.dedup();
            let payment = |p: &&str| json!({ "status": "paid", "payment": { "type": "payment_intent", "payment_intent": p } });
            let payments: Vec<Value> = paid.iter().map(payment).collect();
            json!({ "data": [{ "payments": { "data": payments } }] })
        }
        "GET charges" if s.no_charges => {
            let error = json!({ "error": { "type": "invalid_request_error" } });
            return (StatusCode::FORBIDDEN, error.to_string());
        }
        "GET charges" => {
            let asked = |c: &&(&str, bool)| c.0 == form["payment_intent"];
            let charge = |(payment, refunded): &(&str, bool)| json!({ "payment_intent": payment, "refunded": refunded });
            json!({ "data": s.charges.iter().filter(asked).map(charge).collect::<Vec<_>>() })
        }
        "GET invoices" => {
            let invoice = |(paid, at): &(i64, i64)| json!({ "amount_paid": paid, "status_transitions": { "paid_at": at } });
            json!({ "data": s.invoices.iter().map(invoice).collect::<Vec<_>>() })
        }
        "GET checkout/sessions" => {
            json!({ "data": s.open_pages.iter().map(|id| json!({ "id": id })).collect::<Vec<_>>() })
        }
        "POST checkout/sessions" => {
            let id = format!("cs_{}", s.calls.len());
            s.open_pages.push(id.clone());
            json!({ "id": id, "url": "https://checkout.test/page" })
        }
        "POST billing_portal/sessions" if s.no_steps && form.contains_key("flow_data[type]") => {
            let error = json!({ "error": { "type": "invalid_request_error" } });
            return (StatusCode::BAD_REQUEST, error.to_string());
        }
        "POST billing_portal/sessions" => json!({ "url": "https://portal.test/page" }),
        "GET prices/price_month" => {
            json!({ "unit_amount": 299, "currency": "usd",
                "recurring": { "interval": "month", "interval_count": 1 } })
        }
        "GET prices/price_year" => {
            json!({ "unit_amount": 2999, "currency": "usd",
                "recurring": { "interval": "year", "interval_count": 1 } })
        }
        _ if path.ends_with("/expire") => {
            s.open_pages.clear();
            json!({ "id": "cs" })
        }
        _ if parts.method == Method::DELETE => {
            if s.keeps {
                let error = json!({ "error": { "type": "invalid_request_error" } });
                return (StatusCode::BAD_REQUEST, error.to_string());
            }
            let id = path.trim_start_matches("subscriptions/");
            let sub = s.subscriptions.iter_mut().find(|x| x["id"] == id);
            let sub = sub.expect("a known subscription");
            sub["status"] = json!("canceled");
            sub["ended_at"] = json!(now_ms() / 1000);
            sub.clone()
        }
        other => panic!("unexpected call {other}"),
    };
    (StatusCode::OK, answer.to_string())
}

/// A running subscription with `coupon`.
fn free(until_ms: i64, coupon: &str) -> Value {
    let mut sub = subscription("active", until_ms);
    sub["discounts"] = json!([{ "source": { "type": "coupon", "coupon": coupon } }]);
    sub
}

/// The UTC day, as in `me`.
fn day(ms: i64) -> String {
    let at = chrono::DateTime::from_timestamp_millis(ms).unwrap();
    at.format("%Y-%m-%d").to_string()
}

fn subscription(status: &str, until_ms: i64) -> Value {
    json!({
        "id": "sub_1", "status": status, "created": 1, "discounts": [],
        "cancel_at": null, "cancel_at_period_end": false, "ended_at": null,
        "trial_start": null, "trial_end": null,
        "cancellation_details": { "reason": null },
        "items": { "data": [{
            "current_period_start": until_ms / 1000 - 86_400,
            "current_period_end": until_ms / 1000,
            "price": { "recurring": { "interval": "month" } },
        }] },
    })
}

struct Billed {
    server: TestServer,
    stripe: Stripe,
    clock: Arc<ManualClock>,
    mailer: Arc<MemoryMailer>,
    dir: TempDir,
    api: String,
}

fn settings(api: &str) -> impl FnOnce(&mut Config) + use<> {
    let api = api.to_string();
    move |cfg| {
        cfg.signup = SignupMode::Open;
        cfg.smtp_url = Some("smtp://localhost:2525".into());
        cfg.smtp_from = Some("Velvet <velvet@example.com>".into());
        cfg.stripe = Some(StripeConfig {
            key: "rk_test".into(),
            webhook_secret: SECRET.into(),
            price_month: "price_month".into(),
            price_year: "price_year".into(),
            trial_days: 14,
            free_coupon: Some("free1".into()),
            start_anyway: false,
            refund_days: 14,
            support_email: "help@example.com".into(),
            refund_policy_url: Some("https://example.com/refunds".into()),
            terms_url: Some("https://example.com/terms".into()),
            countries: None,
            grace_hours: 72,
            sync_off_days: 30,
            delete_days: 90,
            warn_days: 7,
            yearly_reminder_days: 40,
            api,
        });
    }
}

async fn billed() -> Billed {
    billed_with(|_| {}).await
}

async fn billed_with(change: impl FnOnce(&mut StripeConfig)) -> Billed {
    billed_as(SignupMode::Open, change).await
}

async fn billed_as(signup: SignupMode, change: impl FnOnce(&mut StripeConfig)) -> Billed {
    let stripe = Stripe::default();
    let addr = serve(Router::new().fallback(fake).with_state(stripe.clone())).await;
    let api = format!("http://{addr}");
    let clock = Arc::new(ManualClock::default());
    let dir = TempDir::new().unwrap();
    let mailer = Arc::new(MemoryMailer::default());
    let (c, m) = (clock.clone(), mailer.clone());
    let build = move |cfg| VelvetServer::with_mailer(cfg, m, c).unwrap();
    let set = |cfg: &mut Config| {
        settings(&api)(cfg);
        cfg.signup = signup;
        change(cfg.stripe.as_mut().unwrap());
    };
    let server = TestServer::start_built(dir.path(), set, build).await;
    Billed {
        server,
        stripe,
        clock,
        mailer,
        dir,
        api,
    }
}

impl Billed {
    /// A signed-up account with a confirmed address, and a device's token.
    async fn account(&self) -> (Account, String) {
        let email = format!("{}@example.com", Uuid::new_v4());
        let body = json!({ "email": email, "password": PASSWORD, "device_name": "phone" });
        let (status, made) = call(&self.server, "POST", "signup", None, body).await;
        assert_eq!(status, 201, "{made}");
        let account = self
            .server
            .db
            .account_by_email(&email)
            .await
            .unwrap()
            .unwrap();
        self.server.db.set_verified(account.id, true).await.unwrap();
        (account, made["token"].as_str().unwrap().to_string())
    }

    /// An account that went through checkout and has `sub`.
    async fn subscribed(&self, sub: Value) -> (Account, String) {
        let (account, token) = self.account().await;
        let (status, _) = self.checkout(&token, "month").await;
        assert_eq!(status, 200);
        self.set(vec![sub]);
        assert_eq!(self.event("invoice", "cus_1").await, 200);
        (account, token)
    }

    async fn checkout(&self, token: &str, interval: &str) -> (u16, Value) {
        let body = json!({ "interval": interval, "consent": "I agree." });
        call(&self.server, "POST", "billing/checkout", Some(token), body).await
    }

    async fn me(&self, token: &str) -> Value {
        call(&self.server, "GET", "me", Some(token), Value::Null)
            .await
            .1["billing"]
            .clone()
    }

    fn set(&self, subscriptions: Vec<Value>) {
        self.stripe.lock().unwrap().subscriptions = subscriptions;
    }

    fn down(&self, status: Option<u16>) {
        self.stripe.lock().unwrap().down = status;
    }

    /// The calls since the last time.
    fn calls(&self) -> Vec<(String, HashMap<String, String>)> {
        std::mem::take(&mut self.stripe.lock().unwrap().calls)
    }

    /// Stripe's webhook about `customer`; its status.
    async fn event(&self, object: &str, customer: &str) -> u16 {
        // The content claims a paid subscription; nothing may believe it.
        let body = json!({ "type": "any", "data": { "object": {
            "object": object, "customer": customer, "status": "active",
        } } })
        .to_string();
        let signature = sign(&body, SECRET);
        self.webhook(body, &signature).await
    }

    async fn webhook(&self, body: String, signature: &str) -> u16 {
        reqwest::Client::new()
            .post(format!("{}/billing/webhook", self.server.base))
            .header("Stripe-Signature", signature)
            .body(body)
            .send()
            .await
            .unwrap()
            .status()
            .as_u16()
    }
}

fn sign(body: &str, secret: &str) -> String {
    let t = now_ms() / 1000;
    let key = hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes());
    let tag = hmac::sign(&key, format!("{t}.{body}").as_bytes());
    let hex: String = tag.as_ref().iter().map(|b| format!("{b:02x}")).collect();
    format!("t={t},v1={hex}")
}

async fn call(
    server: &TestServer,
    method: &str,
    path: &str,
    token: Option<&str>,
    body: Value,
) -> (u16, Value) {
    let url = format!("{}/account/api/{path}", server.base);
    let mut req = reqwest::Client::new().request(method.parse().unwrap(), url);
    if let Some(token) = token {
        req = req.bearer_auth(token);
    }
    let resp = req.body(body.to_string()).send().await.unwrap();
    let status = resp.status().as_u16();
    let bytes = resp.bytes().await.unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn admin(dir: &FsPath, api: &str, args: &[&str]) -> Result<String, String> {
    let mut cfg = Config::new(dir.to_path_buf());
    cfg.web_url = WEB_URL.to_string();
    settings(api)(&mut cfg);
    let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
    tokio::task::spawn_blocking(move || {
        let mut out = Vec::new();
        velvet_server::admin::run(&args, &cfg, &mut out).map(|()| String::from_utf8(out).unwrap())
    })
    .await
    .unwrap()
}

#[tokio::test]
async fn checkout_makes_one_customer_and_one_open_page() {
    let b = billed().await;
    let (account, token) = b.account().await;
    let (status, body) = b.checkout(&token, "month").await;
    assert_eq!(
        (status, &body["url"]),
        (200, &json!("https://checkout.test/page"))
    );
    let calls = b.calls();
    assert_eq!(calls[0].0, "POST customers");
    assert_eq!(calls[0].1["email"], account.email);
    assert_eq!(
        calls[0].1["metadata[velvet_account]"],
        account.uid.to_string()
    );
    let page = &calls[1].1;
    for (k, v) in [
        ("mode", "subscription"),
        ("managed_payments[enabled]", "true"),
        ("customer", "cus_1"),
        ("line_items[0][price]", "price_month"),
        ("success_url", "http://web.test/#/billing/done"),
        ("cancel_url", "http://web.test/#/billing/cancelled"),
        ("payment_method_collection", "always"),
        ("subscription_data[trial_period_days]", "14"),
        ("subscription_data[metadata][velvet_consent]", "I agree."),
        (
            "subscription_data[trial_settings][end_behavior][missing_payment_method]",
            "cancel",
        ),
    ] {
        assert_eq!(page[k], v, "{k}");
    }

    // Again, for a year: the same customer, and the first page is closed.
    assert_eq!(b.checkout(&token, "year").await.0, 200);
    let calls = b.calls();
    let names: Vec<&str> = calls.iter().map(|c| c.0.as_str()).collect();
    assert_eq!(names[0], "GET checkout/sessions");
    assert!(names[1].ends_with("/expire"), "{names:?}");
    let rest = [
        "GET subscriptions",
        "POST checkout/sessions",
        "GET subscriptions",
    ];
    assert_eq!(names[2..], rest);
    assert_eq!(calls[3].1["line_items[0][price]"], "price_year");
}

#[tokio::test]
async fn a_second_subscription_is_refused_and_a_trial_is_given_once() {
    let b = billed().await;
    let (_, token) = b.account().await;
    b.checkout(&token, "month").await;
    // Paid a moment ago; no webhook has come yet.
    for status in ["trialing", "active", "past_due", "unpaid", "paused"] {
        let mut sub = subscription(status, now_ms());
        sub["trial_start"] = json!(1);
        b.set(vec![sub]);
        let (code, body) = b.checkout(&token, "month").await;
        assert_eq!(
            (code, &body["error"]),
            (409, &json!("already_subscribed")),
            "{status}"
        );
    }
    let mut ended = subscription("canceled", now_ms());
    ended["ended_at"] = json!(now_ms() / 1000);
    b.set(vec![ended]);
    b.calls();
    assert_eq!(b.checkout(&token, "month").await.0, 200);
    let page = b.calls().pop().unwrap().1;
    assert!(!page.contains_key("subscription_data[trial_period_days]"));
}

#[tokio::test]
async fn two_checkouts_at_once_leave_one_page_open() {
    let b = billed().await;
    let (_, token) = b.account().await;
    let (one, two) = tokio::join!(b.checkout(&token, "month"), b.checkout(&token, "year"));
    assert_eq!((one.0, two.0), (200, 200));
    assert_eq!(b.stripe.lock().unwrap().open_pages.len(), 1);
    let made = b.calls().iter().filter(|c| c.0 == "POST customers").count();
    assert_eq!(made, 1);
}

#[tokio::test]
async fn who_may_open_the_pages() {
    let b = billed().await;
    let (account, token) = b.account().await;
    let (status, body) = call(&b.server, "POST", "billing/portal", Some(&token), json!({})).await;
    assert_eq!((status, &body["error"]), (409, &json!("no_subscription")));
    let (_, agent) = b
        .server
        .db
        .create_session(
            account.id,
            SessionKind::Token,
            "agent",
            Scopes::ALL,
            None,
            now_ms(),
        )
        .await
        .unwrap();
    for (token, wanted) in [(None, 401), (Some(agent.as_str()), 403)] {
        for path in ["billing/checkout", "billing/portal"] {
            let body = json!({ "interval": "month", "consent": "I agree." });
            assert_eq!(call(&b.server, "POST", path, token, body).await.0, wanted);
        }
    }
    b.server.db.set_verified(account.id, false).await.unwrap();
    assert_eq!(
        b.checkout(&token, "month").await.1["error"],
        "email_unconfirmed"
    );
    b.server.db.set_verified(account.id, true).await.unwrap();
    assert_eq!(b.checkout(&token, "week").await.0, 400);
    for body in [
        json!({ "interval": "month" }),
        json!({ "interval": "month", "consent": " " }),
        json!({ "interval": "month", "consent": "é".repeat(501) }),
    ] {
        assert_eq!(
            call(&b.server, "POST", "billing/checkout", Some(&token), body)
                .await
                .0,
            400
        );
    }
    assert!(b.calls().is_empty());

    b.checkout(&token, "month").await;
    let (status, body) = call(&b.server, "POST", "billing/portal", Some(&token), json!({})).await;
    assert_eq!(
        (status, &body["url"]),
        (200, &json!("https://portal.test/page"))
    );
}

#[tokio::test]
async fn the_plan_has_stripes_prices() {
    let b = billed().await;
    let plan = || call(&b.server, "GET", "billing/plan", None, Value::Null);
    b.down(Some(500));
    b.calls();
    for _ in 0..3 {
        let (status, body) = plan().await;
        assert_eq!(
            (status, &body["error"]),
            (502, &json!("billing_unavailable"))
        );
    }
    // Strangers can't make it ask Stripe over and over.
    assert_eq!(b.calls().len(), 1);
    b.down(None);
    b.clock.advance(Duration::from_secs(61));
    let wanted = json!({
        "month": { "amount": 299, "currency": "usd" },
        "year": { "amount": 2999, "currency": "usd" },
        "trial_days": 14,
        "refund_days": 14,
        "countries": null,
        "terms": "https://example.com/terms",
        "refund_policy": "https://example.com/refunds",
        "support": "help@example.com",
    });
    b.calls();
    for _ in 0..2 {
        assert_eq!(plan().await, (200, wanted.clone()));
    }
    // Asked for once.
    assert_eq!(b.calls().len(), 2);
    // And again an hour later; without an answer the last one stays.
    b.clock.advance(DAY / 24);
    b.down(Some(500));
    assert_eq!(plan().await, (200, wanted.clone()));
    assert_eq!(b.calls().len(), 1);
    // Not on every request then.
    assert_eq!(plan().await, (200, wanted));
    assert!(b.calls().is_empty());
}

#[tokio::test]
async fn a_price_for_the_wrong_interval_is_never_shown() {
    let b = billed_with(|cfg| cfg.price_year = "price_month".into()).await;
    let plan = call(&b.server, "GET", "billing/plan", None, Value::Null).await;
    assert_eq!(plan.0, 502);
}

#[tokio::test]
async fn it_is_sold_only_in_the_countries_set() {
    let b = billed_with(|cfg| cfg.countries = Some(vec!["US".into()])).await;
    b.stripe
        .lock()
        .unwrap()
        .codes
        .insert("friends".into(), "free1".into());
    let (_, token) = b.account().await;
    let plan = call(&b.server, "GET", "billing/plan", None, Value::Null).await;
    assert_eq!(plan.1["countries"], json!(["US"]));
    b.calls();
    for country in [json!(null), json!("DE"), json!("us")] {
        for code in [json!(null), json!("friends")] {
            let body = json!({ "interval": "month", "consent": "I agree.", "code": code, "country": country });
            let (status, body) =
                call(&b.server, "POST", "billing/checkout", Some(&token), body).await;
            assert_eq!(
                (status, &body["error"]),
                (403, &json!("country_unavailable"))
            );
        }
    }
    assert!(b.calls().is_empty());
    let body = json!({ "interval": "month", "consent": "I agree.", "country": "US" });
    let (status, _) = call(&b.server, "POST", "billing/checkout", Some(&token), body).await;
    assert_eq!(status, 200);
    // Where they live goes nowhere.
    let sent = format!("{:?}", b.calls());
    assert!(!sent.contains("country"), "{sent}");
}

#[tokio::test]
async fn the_portal_opens_at_the_step_asked_for() {
    let b = billed().await;
    let until = now_ms() + 30 * DAY_MS;
    let (_, token) = b.subscribed(subscription("active", until)).await;
    let open = async |step: Value| {
        b.calls();
        let body = json!({ "open": step });
        let (status, _) = call(&b.server, "POST", "billing/portal", Some(&token), body).await;
        let forms: Vec<_> = b.calls().into_iter().map(|(_, form)| form).collect();
        (status, forms)
    };
    let step = |form: &HashMap<String, String>| form.get("flow_data[type]").cloned();
    let (status, forms) = open(json!("cancel")).await;
    assert_eq!((status, forms.len()), (200, 1));
    assert_eq!(step(&forms[0]).as_deref(), Some("subscription_cancel"));
    assert_eq!(
        forms[0]["flow_data[subscription_cancel][subscription]"],
        "sub_1"
    );
    let (_, forms) = open(json!("card")).await;
    assert_eq!(step(&forms[0]).as_deref(), Some("payment_method_update"));
    let (_, forms) = open(Value::Null).await;
    assert_eq!(step(&forms[0]), None);
    let bare = reqwest::Client::new()
        .post(format!("{}/account/api/billing/portal", b.server.base))
        .bearer_auth(&token);
    assert_eq!(bare.send().await.unwrap().status(), 200);
    assert_eq!(open(json!("other")).await.0, 400);

    // Cancelled in another tab a moment ago: the plain page, not an error.
    b.stripe.lock().unwrap().no_steps = true;
    let (status, forms) = open(json!("cancel")).await;
    assert_eq!((status, forms.len()), (200, 2));
    assert_eq!(step(&forms[1]), None);
    // Known to end: there is nothing left to cancel.
    let mut ending = subscription("active", until);
    ending["cancel_at_period_end"] = json!(true);
    b.set(vec![ending]);
    assert_eq!(b.event("subscription", "cus_1").await, 200);
    let (status, forms) = open(json!("cancel")).await;
    assert_eq!((status, forms.len()), (200, 1));
    assert_eq!(step(&forms[0]), None);
}

/// The mails, once there are `n` of them.
async fn mails(mailer: &MemoryMailer, n: usize) -> Vec<Mail> {
    for _ in 0..100 {
        if mailer.sent().len() >= n {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    // One too many would come right after.
    tokio::time::sleep(Duration::from_millis(100)).await;
    let sent = mailer.sent();
    assert_eq!(sent.len(), n, "{sent:?}");
    sent
}

#[tokio::test]
async fn an_emailed_link_opens_the_cancel_step_without_signing_in() {
    let b = billed().await;
    let until = now_ms() + 30 * DAY_MS;
    let (account, _) = b.subscribed(subscription("active", until)).await;
    let (other, _) = b.account().await;
    let before = b.mailer.sent().len();
    let ask = async |email: &str| {
        let body = json!({ "email": email });
        call(&b.server, "POST", "billing/cancel/request", None, body).await
    };
    // The answer is the same with a subscription, without one, and without an account.
    let same = (202, Value::Null);
    assert_eq!(ask(&other.email).await, same);
    assert_eq!(ask("nobody@example.com").await, same);
    assert_eq!(ask(&account.email.to_uppercase()).await, same);
    let mail = mails(&b.mailer, before + 1).await.pop().unwrap();
    assert_eq!(mail.to, account.email);
    let link = format!("{WEB_URL}/#/cancel?token=");
    let token = mail.body.split_once(&link).expect("a link").1;
    let token = token.split_whitespace().next().unwrap().to_string();

    let open = async |path: &str, body: Value| call(&b.server, "POST", path, None, body).await;
    // Twice: the page may have to be opened again.
    for _ in 0..2 {
        b.calls();
        let (status, page) = open("billing/cancel", json!({ "token": token })).await;
        assert_eq!(status, 200, "{page}");
        let form = &b.calls()[0].1;
        assert_eq!(form["customer"], "cus_1");
        assert_eq!(form["flow_data[type]"], "subscription_cancel");
        assert_eq!(form["return_url"], format!("{WEB_URL}/#/cancel/done"));
    }
    // It is good for nothing else, and no other link is good for this.
    let (status, _) = open(
        "reset/confirm",
        json!({ "token": token, "new_password": PASSWORD }),
    )
    .await;
    assert_eq!(status, 400);
    assert_eq!(open("verify", json!({ "token": token })).await.0, 400);
    let hour = now_ms() + 3_600_000;
    let reset = b
        .server
        .db
        .create_email_token(account.id, EmailPurpose::Reset, hour, now_ms())
        .await
        .unwrap();
    for bad in [reset.1.as_str(), "x"] {
        let (status, e) = open("billing/cancel", json!({ "token": bad })).await;
        assert_eq!((status, &e["error"]), (400, &json!("token_invalid")));
    }
    b.clock.advance(Duration::from_secs(2 * 3600));
    let late = open("billing/cancel", json!({ "token": token })).await;
    assert_eq!(late.0, 400);

    // One address gets a few an hour, whoever asks.
    for _ in 0..4 {
        assert_eq!(ask(&account.email).await, same);
    }
    mails(&b.mailer, before + 3).await;
}

/// The token in the newest mail, once there are `n`.
async fn waiting_token(mailer: &MemoryMailer, n: usize) -> String {
    let mail = mails(mailer, n).await.pop().unwrap();
    let link = format!("{WEB_URL}/#/waiting?token=");
    let token = mail.body.split_once(&link).expect("a link").1;
    token.split_whitespace().next().unwrap().to_string()
}

#[tokio::test]
async fn the_waiting_list_counts_confirmed_addresses_and_forgets_them() {
    let b = billed_with(|s| s.countries = Some(vec!["US".into()])).await;
    let post = async |path: &str, body: Value| {
        call(&b.server, "POST", &format!("billing/{path}"), None, body).await
    };
    let ask = async |email: &str, country: &str| {
        post("waiting", json!({ "email": email, "country": country })).await
    };
    let confirm = async |token: &str| post("waiting/confirm", json!({ "token": token })).await;
    let counts = async || b.server.db.waiting_counts().await.unwrap();
    let invalid = |(status, e): (u16, Value)| {
        assert_eq!((status, &e["error"]), (400, &json!("token_invalid")));
    };

    // Where it is sold already, and what is no country or address.
    for (email, country) in [
        ("ann@example.com", "US"),
        ("ann@example.com", "de"),
        ("ann@example.com", "DEU"),
        ("ann", "DE"),
    ] {
        assert_eq!(ask(email, country).await.0, 400, "{email} {country}");
    }
    let accepted = (202, Value::Null);
    assert_eq!(ask(" Ann@Example.com ", "DE").await, accepted);
    let ann = waiting_token(&b.mailer, 1).await;
    assert_eq!(b.mailer.sent()[0].to, "ann@example.com");
    assert_eq!(counts().await, []);
    // Opened twice.
    for _ in 0..2 {
        assert_eq!(confirm(&ann).await, (200, json!({ "country": "DE" })));
        assert_eq!(counts().await, [("DE".to_string(), 1)]);
    }
    invalid(confirm("x").await);

    // Someone else types her address: nothing changes until the link is opened.
    assert_eq!(ask("ann@example.com", "FR").await, accepted);
    let moved = waiting_token(&b.mailer, 2).await;
    assert_eq!(counts().await, [("DE".to_string(), 1)]);
    assert_eq!(confirm(&moved).await.0, 200);
    assert_eq!(counts().await, [("FR".to_string(), 1)]);
    invalid(confirm(&ann).await);

    // Removed by the same link.
    let gone = json!({ "token": moved });
    assert_eq!(post("waiting/remove", gone.clone()).await.0, 204);
    assert_eq!(counts().await, []);
    invalid(post("waiting/remove", gone).await);
    invalid(confirm(&moved).await);

    // One address gets a few a day, whoever asks.
    for _ in 0..3 {
        assert_eq!(ask("ann@example.com", "DE").await, accepted);
    }
    mails(&b.mailer, 3).await;
}

#[tokio::test]
async fn an_unconfirmed_waiting_list_entry_expires_and_a_confirmed_one_stays() {
    let b = billed_with(|s| s.countries = Some(vec!["US".into()])).await;
    let db = &b.server.db;
    let start = now_ms();
    let late = db.add_waiting("late@example.com", "DE", start).await;
    let kept = db.add_waiting("kept@example.com", "DE", start).await;
    let (late, kept) = (late.unwrap(), kept.unwrap());
    let confirm = async |token: &str| {
        let body = json!({ "token": token });
        call(&b.server, "POST", "billing/waiting/confirm", None, body).await
    };
    assert_eq!(confirm(&kept).await.0, 200);
    b.clock.advance(Duration::from_secs(8 * 24 * 3600));
    // Also before the sweep.
    assert_eq!(confirm(&late).await.0, 400);
    b.server.service.sweep().await;
    assert!(!db.remove_waiting(&late).await.unwrap());
    assert_eq!(confirm(&kept).await.0, 200);
}

#[tokio::test]
async fn when_it_opens_each_waiting_address_gets_one_email_and_is_deleted() {
    let b = billed_with(|s| s.countries = Some(vec!["US".into(), "DE".into()])).await;
    let db = &b.server.db;
    for (email, country) in [("a@example.com", "DE"), ("b@example.com", "FR")] {
        let now = now_ms();
        let token = db.add_waiting(email, country, now).await.unwrap();
        db.confirm_waiting(&token, 0, now).await.unwrap().unwrap();
    }
    // Not confirmed yet, so not told.
    // (They wait for another country too, which stays.)
    let unproven = db.add_waiting("b@example.com", "DE", now_ms()).await;
    let unproven = unproven.unwrap();

    let run = async |args: &[&str]| admin(b.dir.path(), &b.api, args).await;
    assert_eq!(run(&["waiting"]).await.unwrap(), "DE  1\nFR  1\n");
    let err = run(&["tell-waiting", "DE"]).await.unwrap_err();
    assert!(err.contains("postal address"), "{err}");

    let server = &b.server.service;
    let err = server.tell_waiting("FR", "1 Main St").await.unwrap_err();
    assert_eq!(err, "FR isn't in BILLING_COUNTRIES.");
    assert_eq!(server.tell_waiting("DE", "1 Main St").await, Ok((1, 0)));
    let mail = mails(&b.mailer, 1).await.pop().unwrap();
    assert_eq!(mail.to, "a@example.com");
    assert!(mail.body.contains("1 Main St") && mail.body.contains("/#/billing"));
    assert_eq!(db.waiting_counts().await.unwrap(), [("FR".to_string(), 1)]);
    assert_eq!(server.tell_waiting("DE", "1 Main St").await, Ok((0, 0)));
    // The link opened only now says so, and the address goes.
    let body = json!({ "token": unproven });
    for (status, code) in [(409, "already_open"), (400, "token_invalid")] {
        let path = "billing/waiting/confirm";
        let got = call(&b.server, "POST", path, None, body.clone()).await;
        assert_eq!((got.0, &got.1["error"]), (status, &json!(code)));
    }
    assert_eq!(db.waiting_counts().await.unwrap(), [("FR".to_string(), 1)]);
}

#[tokio::test]
async fn a_withdrawal_goes_to_support_and_gets_a_receipt() {
    let b = billed().await;
    let (account, _) = b
        .subscribed(subscription("active", now_ms() + 30 * DAY_MS))
        .await;
    let before = b.mailer.sent().len();
    b.calls();
    let send = async |name: &str, email: &str| {
        let body = json!({ "name": name, "email": email });
        call(&b.server, "POST", "billing/withdraw", None, body).await
    };
    let same = (202, Value::Null);
    assert_eq!(send("Ana https://evil.com", &account.email).await, same);
    let sent = mails(&b.mailer, before + 2).await;
    let [notice, receipt] = &sent[before..] else {
        unreachable!()
    };
    assert_eq!(notice.to, "help@example.com");
    assert_eq!(receipt.to, account.email);
    for mail in [notice, receipt] {
        assert!(
            mail.body.contains("Name: Ana https evil. com\n"),
            "{mail:?}"
        );
        assert!(mail.body.contains(" UTC\n"));
    }
    // Only support is told the address: it was typed in, and can look like a link.
    assert!(
        notice
            .body
            .contains(&format!("Account: {}\n", account.email))
    );
    assert!(!receipt.body.contains(&account.email));
    // Without an account: the same, so that nobody learns who has one.
    assert_eq!(send("Bo", "nobody@example.com").await, same);
    mails(&b.mailer, before + 4).await;
    // Nobody proved who they are, so nothing changes at Stripe.
    assert_eq!(b.calls().len(), 0);

    for (name, email) in [
        ("Ana", "x"),
        ("", "a@example.com"),
        ("123", "a@example.com"),
    ] {
        assert_eq!(send(name, email).await.0, 400);
    }
    for _ in 0..2 {
        assert_eq!(send("Bo", "nobody@example.com").await, same);
    }
    assert_eq!(send("Bo", "nobody@example.com").await.0, 429);
}

#[tokio::test]
async fn a_withdrawal_that_doesnt_reach_support_is_refused() {
    let dir = TempDir::new().unwrap();
    let mailer = Arc::new(Flaky::default());
    let m = mailer.clone();
    let clock = Arc::new(ManualClock::default());
    let build = move |cfg| VelvetServer::with_mailer(cfg, m, clock).unwrap();
    let s = TestServer::start_built(dir.path(), settings("http://127.0.0.1:9"), build).await;
    let body = json!({ "name": "Ana", "email": "ana@example.com" });
    let broken = |on| mailer.broken.store(on, std::sync::atomic::Ordering::SeqCst);
    broken(true);
    let (status, e) = call(&s, "POST", "billing/withdraw", None, body.clone()).await;
    assert_eq!((status, &e["error"]), (502, &json!("mail_failed")));
    broken(false);
    assert_eq!(
        call(&s, "POST", "billing/withdraw", None, body).await.0,
        202
    );
    mails(&mailer.inner, 2).await;
}

#[tokio::test]
async fn a_webhook_only_makes_the_server_ask() {
    let b = billed().await;
    let (_, token) = b.account().await;
    b.checkout(&token, "month").await;
    assert_eq!(b.me(&token).await["status"], "none");
    b.calls();

    // The event says active; Stripe itself has no subscription.
    assert_eq!(b.event("customer.subscription", "cus_1").await, 200);
    assert_eq!(b.me(&token).await["status"], "none");
    let asked = b.calls();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].1["customer"], "cus_1");
    assert_eq!(asked[0].1["status"], "all");

    let until = now_ms() / 1000 * 1000 + 5_000;
    b.set(vec![subscription("active", until)]);
    assert_eq!(b.event("invoice", "cus_1").await, 200);
    let me = b.me(&token).await;
    assert_eq!(
        me,
        json!({ "status": "active", "interval": "month", "free": false, "ends": false,
                "paid_until": until, "trial_used": false,
                "sync": "on", "sync_message": null,
                "sync_off_on": day(until + 33 * DAY_MS), "delete_on": day(until + 93 * DAY_MS),
                "delete_warning": "This also cancels your subscription now.",
                "refund_policy": "https://example.com/refunds",
                "page": format!("{WEB_URL}/#/billing") })
    );
    // Someone else's customer, or no customer at all.
    b.calls();
    assert_eq!(b.event("invoice", "cus_other").await, 200);
    let asked: Vec<String> = b.calls().into_iter().map(|(call, _)| call).collect();
    assert_eq!(asked, ["GET customers/cus_other"]);
    for id in ["", "../events", "a?b"] {
        assert_eq!(b.event("invoice", id).await, 200);
    }
    assert!(b.calls().is_empty());
}

#[tokio::test]
async fn a_full_refund_of_the_last_payment_cancels() {
    let until = now_ms() + 20 * DAY_MS;
    let cancelled = |b: &Billed| b.calls().iter().any(|(c, _)| c.starts_with("DELETE"));
    // Not refunded, in part, or an earlier payment; the newest with a card
    // that was refused first.
    for charges in [
        vec![],
        vec![("pi_new", false)],
        vec![("pi_new", false), ("pi_old", true)],
        vec![("pi_old", true)],
        vec![("pi_new", true), ("pi_new2", false)],
    ] {
        let b = billed().await;
        let (_, token) = b.subscribed(subscription("active", until)).await;
        b.stripe.lock().unwrap().charges = charges;
        assert_eq!(b.event("charge", "cus_1").await, 200);
        assert!(!cancelled(&b));
        assert_eq!(b.me(&token).await["status"], "active");
    }
    // By webhook, and without one within a day.
    for webhook in [true, false] {
        let b = billed().await;
        let (_, token) = b.subscribed(subscription("active", until)).await;
        b.stripe.lock().unwrap().charges = vec![("pi_new", false), ("pi_new", true)];
        if webhook {
            assert_eq!(b.event("charge", "cus_1").await, 200);
        } else {
            b.clock.advance(DAY + Duration::from_secs(1));
            b.server.service.sweep().await;
        }
        assert!(cancelled(&b));
        let me = b.me(&token).await;
        assert_eq!(me["status"], "canceled");
        assert!(me["paid_until"].as_i64().unwrap() <= now_ms());
        // Once.
        if webhook {
            assert_eq!(b.event("charge", "cus_1").await, 200);
            assert!(!cancelled(&b));
        }
    }
    // While Stripe tries to collect the next payment.
    let b = billed().await;
    let (_, token) = b.subscribed(subscription("past_due", until)).await;
    b.stripe.lock().unwrap().charges = vec![("pi_new", true), ("pi_new2", true)];
    assert_eq!(b.event("charge", "cus_1").await, 200);
    assert!(cancelled(&b));
    assert_eq!(b.me(&token).await["status"], "canceled");
    // A free account and a trial are left alone.
    for sub in [free(until, "free1"), subscription("trialing", until)] {
        let b = billed().await;
        b.subscribed(sub).await;
        b.stripe.lock().unwrap().charges = vec![("pi_new", true)];
        assert_eq!(b.event("charge", "cus_1").await, 200);
        assert!(!cancelled(&b));
    }
}

#[tokio::test]
async fn a_refund_that_couldnt_cancel_is_tried_again() {
    let b = billed().await;
    let sub = subscription("active", now_ms() + 20 * DAY_MS);
    let (_, token) = b.subscribed(sub).await;
    b.stripe.lock().unwrap().charges = vec![("pi_new", true)];
    b.stripe.lock().unwrap().keeps = true;
    assert_eq!(b.event("charge", "cus_1").await, 500);
    assert_eq!(b.me(&token).await["status"], "active");
    b.stripe.lock().unwrap().keeps = false;
    assert_eq!(b.event("charge", "cus_1").await, 200);
    assert_eq!(b.me(&token).await["status"], "canceled");
}

#[tokio::test]
async fn a_refund_check_that_fails_is_tried_again_and_holds_up_nothing() {
    // Sync goes read-only three days after `until`, with an email.
    let b = billed().await;
    let until = now_ms();
    let (_, token) = b.subscribed(subscription("past_due", until)).await;
    b.stripe.lock().unwrap().charges = vec![("pi_new", true)];
    b.stripe.lock().unwrap().no_charges = true;
    b.clock.advance(4 * DAY);
    b.server.service.sweep().await;
    assert_eq!(b.me(&token).await["status"], "past_due");
    // The first is from signing up.
    let sent = mails(&b.mailer, 2).await;
    assert_eq!(sent[1].subject, "Velvet sync is paused");
    // An hour later.
    b.stripe.lock().unwrap().no_charges = false;
    b.clock.advance(Duration::from_secs(3600));
    b.server.service.sweep().await;
    assert_eq!(b.me(&token).await["status"], "canceled");
}

#[tokio::test]
async fn an_unsigned_webhook_is_refused() {
    let b = billed().await;
    let (_, token) = b.account().await;
    b.checkout(&token, "month").await;
    b.calls();
    let body = json!({ "data": { "object": { "customer": "cus_1" } } }).to_string();
    for signature in [
        String::new(),
        sign(&body, "whsec_other"),
        sign("{}", SECRET),
    ] {
        assert_eq!(b.webhook(body.clone(), &signature).await, 400);
    }
    // One that was sent ten minutes ago.
    let old = sign(&body, SECRET);
    b.clock.advance(Duration::from_secs(600));
    assert_eq!(b.webhook(body, &old).await, 400);
    assert!(b.calls().is_empty());
}

#[tokio::test]
async fn without_an_answer_the_last_one_stays() {
    let b = billed().await;
    let until = now_ms() / 1000 * 1000;
    let (_, token) = b.subscribed(subscription("active", until)).await;
    b.set(vec![subscription("canceled", until)]);
    for down in [401, 429, 500] {
        b.down(Some(down));
        // Stripe sends it again after a 500.
        assert_eq!(b.event("invoice", "cus_1").await, 500);
        assert_eq!(b.me(&token).await["status"], "active");
        let (status, body) = b.checkout(&token, "month").await;
        assert_eq!(
            (status, &body["error"]),
            (502, &json!("billing_unavailable"))
        );
    }
    b.down(None);
    assert_eq!(b.event("invoice", "cus_1").await, 200);
    assert_eq!(b.me(&token).await["status"], "canceled");
}

#[tokio::test]
async fn a_lost_webhook_is_made_up_for_within_a_day() {
    let b = billed().await;
    let (_, token) = b.subscribed(subscription("active", now_ms())).await;
    b.set(vec![subscription("past_due", now_ms())]);
    b.calls();
    b.server.service.sweep().await;
    assert!(b.calls().is_empty(), "asked about it just now");
    b.clock.advance(DAY + Duration::from_secs(1));
    b.down(Some(500));
    b.server.service.sweep().await;
    assert_eq!(b.me(&token).await["status"], "active");
    // The next hour's sweep tries again.
    b.down(None);
    b.server.service.sweep().await;
    assert_eq!(b.me(&token).await["status"], "past_due");
}

#[tokio::test]
async fn deleting_an_account_ends_its_subscriptions_first() {
    let b = billed().await;
    // Another account's delete changes nothing at Stripe.
    let (_, other) = b.account().await;
    let body = json!({ "password": PASSWORD });
    let deleted = call(&b.server, "POST", "delete", Some(&other), body.clone()).await;
    assert_eq!(deleted.0, 204);
    assert!(b.calls().is_empty());

    let (account, token) = b.subscribed(subscription("active", now_ms())).await;
    let mut second = subscription("incomplete", now_ms());
    second["id"] = json!("sub_2");
    let mut ended = subscription("canceled", now_ms());
    ended["id"] = json!("sub_3");
    b.set(vec![subscription("active", now_ms()), second, ended]);
    b.stripe.lock().unwrap().open_pages.push("cs_left".into());
    b.calls();
    let wrong = json!({ "password": "wrong password" });
    assert_eq!(
        call(&b.server, "POST", "delete", Some(&token), wrong)
            .await
            .0,
        401
    );
    assert!(b.calls().is_empty());

    assert_eq!(
        call(&b.server, "POST", "delete", Some(&token), body)
            .await
            .0,
        204
    );
    assert!(
        b.server
            .db
            .account_by_id(account.id)
            .await
            .unwrap()
            .is_none()
    );
    assert!(b.stripe.lock().unwrap().open_pages.is_empty());
    let calls = b.calls();
    let cancelled: Vec<&str> = calls
        .iter()
        .filter_map(|c| c.0.strip_prefix("DELETE "))
        .collect();
    assert_eq!(cancelled, ["subscriptions/sub_1", "subscriptions/sub_2"]);
    // Stripe's news of it, for an account that is gone.
    assert_eq!(b.event("subscription", "cus_1").await, 200);
}

#[tokio::test]
async fn nothing_is_deleted_until_stripe_has_cancelled() {
    let b = billed().await;
    let (account, token) = b.subscribed(subscription("active", now_ms())).await;
    let delete = || async {
        let body = json!({ "password": PASSWORD });
        call(&b.server, "POST", "delete", Some(&token), body).await
    };
    b.down(Some(500));
    let (status, body) = delete().await;
    assert_eq!(
        (status, &body["error"]),
        (502, &json!("billing_unavailable"))
    );
    b.down(None);
    // Stripe refuses the cancel and the subscription goes on.
    b.stripe.lock().unwrap().keeps = true;
    assert_eq!(delete().await.0, 502);
    let yes = ["delete", account.email.as_str(), "--yes"];
    assert!(admin(b.dir.path(), &b.api, &yes).await.is_err());
    assert!(
        b.server
            .db
            .account_by_id(account.id)
            .await
            .unwrap()
            .is_some()
    );
    assert_eq!(b.me(&token).await["status"], "active");
    b.stripe.lock().unwrap().keeps = false;

    let asked = admin(b.dir.path(), &b.api, &yes[..2]).await.unwrap_err();
    assert!(asked.contains("and cancels its subscription"), "{asked}");
    admin(b.dir.path(), &b.api, &yes).await.unwrap();
    assert!(
        b.server
            .db
            .account_by_id(account.id)
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(
        b.stripe.lock().unwrap().subscriptions[0]["status"],
        "canceled"
    );
}

#[tokio::test]
async fn the_warning_and_the_email_say_the_same_about_refunds() {
    // Days since the first payment; the warning; the email.
    for (days, warning, mail) in [
        (
            None,
            "ends your free trial. You won't be charged.",
            "Your free trial has ended",
        ),
        (
            Some(3),
            "To get your first payment back, email help@example.com by",
            "You can still get your first payment back",
        ),
        (
            Some(20),
            "The time left isn't refunded.",
            "The 14 day refund window ended on",
        ),
    ] {
        let b = billed().await;
        let now = now_ms() / 1000;
        // The trial's own invoice is of nothing.
        let mut invoices = vec![(0, now - 40 * 86_400)];
        invoices.extend(days.map(|d| (299, now - d * 86_400)));
        b.stripe.lock().unwrap().invoices = invoices;
        let status = if days.is_some() { "active" } else { "trialing" };
        let (account, token) = b.subscribed(subscription(status, now_ms())).await;
        let shown = b.me(&token).await["delete_warning"]
            .as_str()
            .unwrap()
            .to_string();
        assert!(shown.contains(warning), "{shown}");

        let body = json!({ "password": PASSWORD });
        assert_eq!(
            call(&b.server, "POST", "delete", Some(&token), body)
                .await
                .0,
            204
        );
        tokio::time::sleep(Duration::from_millis(200)).await;
        let sent = b.mailer.sent();
        let sent: Vec<_> = sent
            .iter()
            .filter(|m| m.subject.ends_with("is deleted"))
            .collect();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].to, account.email);
        assert!(sent[0].body.contains(mail), "{}", sent[0].body);
        assert!(sent[0].body.contains("https://example.com/refunds"));
    }
}

#[tokio::test]
async fn a_free_account_shows_as_free() {
    let b = billed().await;
    let mut free = subscription("active", now_ms());
    free["discounts"] = json!([{ "source": { "type": "coupon", "coupon": "free1" } }]);
    let (_, token) = b.subscribed(free).await;
    let me = b.me(&token).await;
    assert_eq!(
        (&me["free"], &me["delete_warning"]),
        (&json!(true), &Value::Null)
    );
    // Nothing to say about money, so no email.
    let body = json!({ "password": PASSWORD });
    assert_eq!(
        call(&b.server, "POST", "delete", Some(&token), body)
            .await
            .0,
        204
    );
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(
        !b.mailer
            .sent()
            .iter()
            .any(|m| m.subject.ends_with("is deleted"))
    );
}

#[tokio::test]
async fn the_operator_can_ask_again() {
    let b = billed().await;
    let (_, token) = b.subscribed(subscription("active", now_ms())).await;
    b.set(vec![subscription("canceled", now_ms())]);
    let out = admin(b.dir.path(), &b.api, &["billing-refresh"])
        .await
        .unwrap();
    assert_eq!(out, "Asked about 1 account; 0 failed.\n");
    assert_eq!(b.me(&token).await["status"], "canceled");
}

#[tokio::test]
async fn without_billing_nothing_shows() {
    let s = TestServer::start(|cfg| cfg.signup = SignupMode::Open).await;
    let body = json!({ "email": "ana@example.com", "password": PASSWORD, "device_name": "phone" });
    let (_, made) = call(&s, "POST", "signup", None, body).await;
    let token = made["token"].as_str();
    let keys = |v: Value| v.as_object().unwrap().keys().cloned().collect::<Vec<_>>();
    let (_, info) = call(&s, "GET", "info", None, Value::Null).await;
    assert_eq!(
        keys(info),
        [
            "email_confirmation",
            "min_app",
            "push",
            "signup",
            "smtp",
            "vapid_public_key",
            "version"
        ]
    );
    let (_, me) = call(&s, "GET", "me", token, Value::Null).await;
    assert_eq!(
        keys(me),
        [
            "client_id",
            "email",
            "email_verified",
            "key_format",
            "second_step",
            "uid"
        ]
    );
    // As any unknown path.
    let unknown = call(&s, "POST", "nothing", token, json!({})).await;
    for path in [
        "billing/checkout",
        "billing/portal",
        "billing/cancel",
        "billing/cancel/request",
        "billing/withdraw",
        "billing/waiting",
        "billing/waiting/confirm",
        "billing/waiting/remove",
    ] {
        assert_eq!(call(&s, "POST", path, token, json!({})).await, unknown);
    }
    let plan = call(&s, "GET", "billing/plan", None, Value::Null).await;
    assert_eq!(plan, unknown);
    let hook = reqwest::Client::new().post(format!("{}/billing/webhook", s.base));
    assert_eq!(hook.send().await.unwrap().status(), 404);
    let body = json!({ "password": PASSWORD });
    assert_eq!(call(&s, "POST", "delete", token, body).await.0, 204);
}

/// A mailer that can be out of order.
#[derive(Default)]
struct Flaky {
    inner: MemoryMailer,
    broken: std::sync::atomic::AtomicBool,
}

#[async_trait::async_trait]
impl Mailer for Flaky {
    async fn send(&self, to: &str, subject: &str, body: &str) -> anyhow::Result<()> {
        if self.broken.load(std::sync::atomic::Ordering::SeqCst) {
            anyhow::bail!("no mail server");
        }
        self.inner.send(to, subject, body).await
    }
}

/// An account that synced, whose subscription ended now.
struct Lapsed {
    b: Billed,
    account: Account,
    token: String,
    last: Uuid,
}

const PAUSED: &str = "Velvet sync is paused";
const STOPS_SOON: &str = "Velvet sync stops soon";
const STOPPED: &str = "Velvet sync has stopped";
const DELETED_SOON: &str = "Your synced tasks will be deleted soon";
const DELETED: &str = "Your synced tasks are deleted";

async fn lapsed() -> Lapsed {
    lapsed_at(now_ms()).await
}

async fn lapsed_at(until: i64) -> Lapsed {
    let b = billed().await;
    let (account, token) = b.subscribed(subscription("active", until)).await;
    let up = add_version(&b.server.s(&token), account.client_id, Uuid::nil()).await;
    assert_eq!(up.status(), 200);
    let last = version_id(&up);
    let mut ended = subscription("canceled", until);
    ended["ended_at"] = json!(until / 1000);
    b.set(vec![ended]);
    assert_eq!(b.event("subscription", "cus_1").await, 200);
    Lapsed {
        b,
        account,
        token,
        last,
    }
}

impl Lapsed {
    /// Lets `days` pass with the sweeper running, twice a day.
    async fn pass(&self, days: u32) {
        for _ in 0..days * 2 {
            self.b.clock.advance(DAY / 2);
            self.b.server.service.sweep().await;
        }
    }

    /// The status and error of a read and of a write.
    async fn sync(&self) -> [(u16, String); 2] {
        let url = self.b.server.s(&self.token);
        let read = reqwest::Client::new()
            .get(format!("{url}/v1/client/latest-version-id"))
            .header("X-Client-Id", self.account.client_id.to_string())
            .send();
        let write = add_version(&url, self.account.client_id, self.last).await;
        let mut out = Vec::new();
        for resp in [read.await.unwrap(), write] {
            let status = resp.status().as_u16();
            let body: Value =
                serde_json::from_slice(&resp.bytes().await.unwrap()).unwrap_or(Value::Null);
            out.push((status, body["error"].as_str().unwrap_or("").to_string()));
        }
        out.try_into().unwrap()
    }

    /// Whether the server still has the uploaded copy.
    fn kept(&self) -> bool {
        let db = self.b.dir.path().join("taskchampion-sync-server.sqlite3");
        let conn = rusqlite::Connection::open(db).unwrap();
        let sql = "SELECT COUNT(*) FROM versions";
        conn.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap() > 0
    }

    fn subjects(&self) -> Vec<String> {
        subjects(&self.b.mailer.sent())
    }

    fn renew(&self) {
        // Stripe has it; no webhook has come.
        let mut sub = subscription("active", now_ms() + 400 * DAY_MS);
        sub["id"] = json!("sub_2");
        self.b.set(vec![sub]);
    }
}

/// The billing emails' subjects.
fn subjects(sent: &[Mail]) -> Vec<String> {
    let billing = sent.iter().filter(|m| !m.subject.starts_with("Confirm"));
    billing.map(|m| m.subject.clone()).collect()
}

fn ok() -> (u16, String) {
    (200, String::new())
}

fn no(code: &str) -> (u16, String) {
    (402, code.into())
}

#[tokio::test]
async fn sync_needs_a_subscription() {
    let b = billed().await;
    let (account, token) = b.account().await;
    let up = add_version(&b.server.s(&token), account.client_id, Uuid::nil()).await;
    assert_eq!(up.status(), 402);
    let me = b.me(&token).await;
    assert_eq!(
        (&me["sync"], &me["sync_off_on"]),
        (&json!("never"), &Value::Null)
    );
    // Without a subscription there is never anything to send or to delete.
    b.clock.advance(DAY * 200);
    b.server.service.sweep().await;
    assert!(subjects(&b.mailer.sent()).is_empty());
}

#[tokio::test]
async fn after_the_end_come_the_stages_and_their_emails() {
    let l = lapsed().await;
    let stage = async || l.b.me(&l.token).await["sync"].as_str().unwrap().to_string();
    assert_eq!(l.sync().await[0], ok());
    l.pass(2).await;
    assert_eq!(stage().await, "on");
    assert!(l.subjects().is_empty());
    l.pass(2).await;
    assert_eq!(stage().await, "read_only");
    assert_eq!(l.sync().await, [ok(), no("subscription_lapsed")]);
    assert_eq!(l.subjects(), [PAUSED]);
    l.pass(21).await;
    assert_eq!(l.subjects(), [PAUSED]);
    l.pass(2).await;
    assert_eq!(l.subjects(), [PAUSED, STOPS_SOON]);
    assert_eq!(l.sync().await[0], ok());
    l.pass(8).await;
    assert_eq!(stage().await, "off");
    let off = no("subscription_lapsed");
    assert_eq!(l.sync().await, [off.clone(), off]);
    l.pass(50).await;
    assert_eq!(l.subjects(), [PAUSED, STOPS_SOON, STOPPED]);
    l.pass(2).await;
    assert_eq!(l.subjects().last().unwrap(), DELETED_SOON);
    l.pass(5).await;
    assert!(l.kept());
    l.pass(4).await;
    assert!(!l.kept());
    l.pass(30).await;
    let all = [PAUSED, STOPS_SOON, STOPPED, DELETED_SOON, DELETED];
    assert_eq!(l.subjects(), all);

    // Each is on record as it was sent.
    let kept = l.b.server.db.billing_notices(l.account.id).await.unwrap();
    assert_eq!(kept.len(), 5);
    for ((_, text), mail) in kept
        .iter()
        .zip(l.b.mailer.sent().iter().rev().take(5).rev())
    {
        assert_eq!(*text, format!("{}\n\n{}", mail.subject, mail.body));
        assert!(mail.body.contains("http://web.test/#/billing"));
    }

    // Coming back: same account, same client id, from an empty history.
    l.renew();
    l.b.clock.advance(DAY);
    l.b.server.service.sweep().await;
    assert_eq!(stage().await, "on");
    let up = add_version(&l.b.server.s(&l.token), l.account.client_id, Uuid::nil()).await;
    assert_eq!(up.status(), 200);
    l.pass(5).await;
    assert!(l.kept());
}

#[tokio::test]
async fn a_renewal_in_the_last_moment_keeps_the_copy() {
    let l = lapsed().await;
    l.pass(92).await;
    assert_eq!(l.subjects().last().unwrap(), DELETED_SOON);
    // Paid, but the webhook was lost and the daily check was an hour ago.
    let mut asked =
        l.b.server
            .db
            .account_by_id(l.account.id)
            .await
            .unwrap()
            .unwrap();
    l.b.clock.advance(DAY * 4);
    asked.billing.checked_ms = Some(now_ms() + 96 * DAY_MS);
    l.b.server
        .db
        .set_billing(asked.id, asked.billing)
        .await
        .unwrap();
    l.renew();
    l.b.server.service.sweep().await;
    assert!(l.kept());
    assert_eq!(l.sync().await, [ok(), ok()]);
    assert_eq!(l.subjects().last().unwrap(), DELETED_SOON);
}

#[tokio::test]
async fn a_failed_deletion_never_hits_a_returned_account() {
    let l = lapsed().await;
    l.pass(92).await;
    l.b.server.service.fail_next_purges(1);
    l.b.clock.advance(DAY * 4);
    l.b.server.service.sweep().await;
    assert!(l.kept());
    assert_ne!(l.subjects().last().unwrap(), DELETED);
    // They renew before the next try.
    l.renew();
    assert!(l.b.server.db.pending_purges().await.unwrap().is_empty());
    l.pass(10).await;
    assert!(l.kept());
    assert_eq!(l.sync().await, [ok(), ok()]);

    // Without a renewal, the next try does it.
    let l = lapsed().await;
    l.pass(92).await;
    l.b.server.service.fail_next_purges(1);
    l.pass(5).await;
    assert!(!l.kept());
    assert_eq!(l.subjects().last().unwrap(), DELETED);
}

#[tokio::test]
async fn nothing_is_sent_or_deleted_without_stripes_answer() {
    let l = lapsed().await;
    l.pass(92).await;
    let before = l.subjects();
    for down in [401, 404, 500] {
        l.b.down(Some(down));
        l.pass(5).await;
        assert!(l.kept(), "{down}");
        assert_eq!(l.subjects(), before);
    }
    // It answers, but doesn't show the subscription.
    l.b.down(None);
    l.b.set(vec![]);
    l.pass(5).await;
    assert!(l.kept());
    assert_eq!(l.subjects(), before);
    // Stripe still tries to collect.
    l.b.set(vec![subscription("past_due", now_ms() + DAY_MS)]);
    l.pass(5).await;
    assert!(l.kept());
}

#[tokio::test]
async fn after_a_long_outage_the_email_still_comes_a_week_before() {
    let l = lapsed().await;
    l.b.clock.advance(DAY * 200);
    l.b.server.service.sweep().await;
    // One email, not all that were missed.
    assert_eq!(l.subjects(), [DELETED_SOON]);
    l.pass(6).await;
    assert!(l.kept());
    l.pass(4).await;
    assert!(!l.kept());
}

#[tokio::test]
async fn an_email_that_cant_be_sent_holds_the_deletion() {
    use std::sync::atomic::Ordering::SeqCst;
    let stripe = Stripe::default();
    let addr = serve(Router::new().fallback(fake).with_state(stripe.clone())).await;
    let clock = Arc::new(ManualClock::default());
    let mailer = Arc::new(Flaky::default());
    let dir = TempDir::new().unwrap();
    let (c, m) = (clock.clone(), mailer.clone());
    let build = move |cfg| VelvetServer::with_mailer(cfg, m, c).unwrap();
    let api = format!("http://{addr}");
    let server = TestServer::start_built(dir.path(), settings(&api), build).await;
    let l = {
        let b = Billed {
            server,
            stripe,
            clock,
            mailer: Arc::default(),
            dir,
            api,
        };
        let (account, token) = b.subscribed(subscription("active", now_ms())).await;
        let up = add_version(&b.server.s(&token), account.client_id, Uuid::nil()).await;
        let last = version_id(&up);
        let mut ended = subscription("canceled", now_ms());
        ended["ended_at"] = json!(now_ms() / 1000);
        b.set(vec![ended]);
        Lapsed {
            b,
            account,
            token,
            last,
        }
    };
    mailer.broken.store(true, SeqCst);
    l.pass(120).await;
    assert!(l.kept());
    mailer.broken.store(false, SeqCst);
    l.pass(6).await;
    assert!(l.kept());
    assert_eq!(subjects(&mailer.inner.sent()), [DELETED_SOON]);
    l.pass(4).await;
    assert!(!l.kept());
}

#[tokio::test]
async fn a_yearly_renewal_is_announced_once() {
    let b = billed().await;
    let mut yearly = subscription("active", now_ms() + 60 * DAY_MS);
    yearly["items"]["data"][0]["price"]["recurring"]["interval"] = json!("year");
    b.subscribed(yearly.clone()).await;
    let sweep_after = async |days: u32| {
        b.clock.advance(DAY * days);
        b.server.service.sweep().await;
        subjects(&b.mailer.sent()).len()
    };
    assert_eq!(sweep_after(19).await, 0);
    assert_eq!(sweep_after(2).await, 1);
    assert_eq!(sweep_after(20).await, 1);
    // Cancelled, free and monthly ones aren't announced.
    let mut ends = yearly.clone();
    ends["cancel_at_period_end"] = json!(true);
    let mut free = yearly;
    free["discounts"] = json!([{ "source": { "type": "coupon", "coupon": "free1" } }]);
    for sub in [ends, free, subscription("active", now_ms() + 60 * DAY_MS)] {
        let b = billed().await;
        b.subscribed(sub).await;
        b.clock.advance(DAY * 30);
        b.server.service.sweep().await;
        assert!(subjects(&b.mailer.sent()).is_empty());
    }
}

#[tokio::test]
async fn nothing_is_deleted_before_the_named_day_is_over_everywhere() {
    // The paid time ended half an hour into a day in UTC.
    let l = lapsed_at(now_ms().div_euclid(DAY_MS) * DAY_MS - DAY_MS + DAY_MS / 48).await;
    l.pass(90).await;
    let sent = l.b.mailer.sent();
    let mail = sent.last().unwrap();
    assert_eq!(mail.subject, DELETED_SOON);
    let named = mail.body.split(" on ").nth(1).unwrap();
    let named = named.split('.').next().unwrap();
    let named = chrono::NaiveDate::parse_from_str(named, "%B %d, %Y").unwrap();
    let midnight = named.and_time(chrono::NaiveTime::MIN).and_utc();
    // The last place where that day ends is 12 hours behind UTC.
    let over = midnight.timestamp_millis() + DAY_MS * 3 / 2;
    let mut passed = 90 * DAY_MS;
    while l.kept() {
        assert!(passed < 100 * DAY_MS);
        l.b.clock.advance(DAY / 24);
        passed += DAY_MS / 24;
        l.b.server.service.sweep().await;
    }
    assert!(now_ms() + passed >= over);
}

#[tokio::test]
async fn while_stripe_collects_no_deletion_is_announced() {
    let l = lapsed().await;
    l.b.set(vec![subscription("past_due", now_ms() + DAY_MS)]);
    l.pass(150).await;
    assert_eq!(l.subjects(), [PAUSED, STOPS_SOON, STOPPED]);
    // It gives up: the email comes now, and the week starts.
    let mut ended = subscription("canceled", now_ms());
    ended["ended_at"] = json!(now_ms() / 1000 + 150 * 86_400);
    l.b.set(vec![ended]);
    l.pass(6).await;
    assert_eq!(l.subjects().last().unwrap(), DELETED_SOON);
    assert!(l.kept());
    l.pass(5).await;
    assert!(!l.kept());
}

#[tokio::test]
async fn an_unfinished_checkout_request_holds_nobody_up() {
    use tokio::io::AsyncWriteExt;
    let l = lapsed().await;
    let base = reqwest::Url::parse(&l.b.server.base).unwrap();
    let addr = (base.host_str().unwrap(), base.port().unwrap());
    let mut conn = tokio::net::TcpStream::connect(addr).await.unwrap();
    let head = format!(
        "POST {}/account/api/billing/checkout HTTP/1.1\r\nHost: x\r\n\
         Authorization: Bearer {}\r\nContent-Length: 100\r\n\r\n{{",
        base.path().trim_end_matches('/'),
        l.token
    );
    conn.write_all(head.as_bytes()).await.unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    l.b.clock.advance(DAY * 2);
    let sweep = l.b.server.service.sweep();
    let done = tokio::time::timeout(Duration::from_secs(10), sweep).await;
    assert!(done.is_ok());
}

#[tokio::test]
async fn a_free_link_needs_no_card() {
    let b = billed().await;
    {
        let mut s = b.stripe.lock().unwrap();
        s.codes.insert("FRIENDS".into(), "free1".into());
        s.codes.insert("HALF".into(), "half_off".into());
    }
    let (_, token) = b.account().await;
    let checkout = async |code: &str| {
        let body = json!({ "interval": "month", "consent": "I agree.", "code": code });
        call(&b.server, "POST", "billing/checkout", Some(&token), body).await
    };
    // Unknown or switched off, and one that isn't for free accounts.
    for code in ["NOPE", "HALF", "", " "] {
        let (status, body) = checkout(code).await;
        assert_eq!((status, &body["error"]), (404, &json!("code_invalid")));
    }
    // Nor one whose coupon runs out.
    b.stripe.lock().unwrap().duration = Some("once".into());
    assert_eq!(checkout("FRIENDS").await.0, 404);
    b.stripe.lock().unwrap().duration = None;
    b.calls();
    assert_eq!(checkout("FRIENDS").await.0, 200);
    let calls = b.calls();
    let (_, form) = calls
        .iter()
        .find(|(c, _)| c == "POST checkout/sessions")
        .unwrap();
    assert_eq!(form["discounts[0][promotion_code]"], "promo_1");
    assert_eq!(form["payment_method_collection"], "if_required");
    assert_eq!(form["managed_payments[enabled]"], "false");
    assert!(!form.contains_key("subscription_data[trial_period_days]"));
    // Done there: free, and nothing to warn of.
    b.set(vec![free(now_ms() + 30 * DAY_MS, "free1")]);
    assert_eq!(b.event("subscription", "cus_1").await, 200);
    let me = b.me(&token).await;
    assert_eq!((&me["free"], &me["sync"]), (&json!(true), &json!("on")));
    assert_eq!(me["delete_warning"], Value::Null);
    assert_eq!(checkout("FRIENDS").await.0, 409);
}

#[tokio::test]
async fn with_signup_closed_only_a_free_link_lets_people_in() {
    let b = billed_as(SignupMode::Closed, |_| {}).await;
    {
        let mut s = b.stripe.lock().unwrap();
        s.codes.insert("FRIENDS".into(), "free1".into());
        s.codes.insert("HALF".into(), "half_off".into());
    }
    let email = "friend@example.com";
    let signup = async |code: Value| {
        let body =
            json!({ "email": email, "password": PASSWORD, "device_name": "phone", "free": code });
        let (status, body) = call(&b.server, "POST", "signup", None, body).await;
        (status, body["error"].clone())
    };
    let made = async || b.server.db.account_by_email(email).await.unwrap().is_some();
    assert_eq!(signup(Value::Null).await, (403, json!("signup_closed")));
    assert!(b.calls().is_empty());
    let link = |code: &str| json!({ "code": code, "consent": "I agree." });
    for code in ["NOPE", "HALF"] {
        assert_eq!(signup(link(code)).await, (404, json!("code_invalid")));
    }
    // Without Stripe's answer nobody gets in.
    b.down(Some(500));
    assert_eq!(
        signup(link("FRIENDS")).await,
        (502, json!("billing_unavailable"))
    );
    b.down(None);
    assert!(!made().await);
    assert_eq!(signup(link("FRIENDS")).await.0, 201);
    assert!(made().await);
}

impl Billed {
    /// Signs up through the free link; the account and its token.
    async fn free_signup(&self) -> (Account, String) {
        let code = ("FRIENDS".into(), "free1".into());
        self.stripe.lock().unwrap().codes.extend([code]);
        let email = format!("{}@example.com", Uuid::new_v4());
        let free = json!({ "code": "FRIENDS", "consent": "I agree.", "country": "US" });
        let body =
            json!({ "email": email, "password": PASSWORD, "device_name": "phone", "free": free });
        let (status, made) = call(&self.server, "POST", "signup", None, body).await;
        assert_eq!(status, 201, "{made}");
        let account = self.server.db.account_by_email(&email).await.unwrap();
        (
            account.unwrap(),
            made["token"].as_str().unwrap().to_string(),
        )
    }

    /// Opens the emailed link.
    async fn confirm(&self, account: &Account) {
        let expires = now_ms() + DAY_MS;
        let token = self
            .server
            .db
            .create_email_token(account.id, EmailPurpose::Verify, expires, now_ms())
            .await
            .unwrap();
        let (status, _) = call(
            &self.server,
            "POST",
            "verify",
            None,
            json!({ "token": token.1 }),
        )
        .await;
        assert_eq!(status, 204);
    }

    /// The forms of the subscriptions made since the last time.
    fn made(&self) -> Vec<HashMap<String, String>> {
        let made = |(call, form)| (call == "POST subscriptions").then_some(form);
        self.calls().into_iter().filter_map(made).collect()
    }
}

#[tokio::test]
async fn a_sign_up_through_a_free_link_syncs_once_the_address_is_confirmed() {
    let b = billed_as(SignupMode::Closed, |c| {
        c.countries = Some(vec!["US".into()])
    })
    .await;
    let (account, token) = b.free_signup().await;
    // Someone else's address gets nothing.
    b.server.service.sweep().await;
    assert!(b.made().is_empty());
    b.confirm(&account).await;
    let made = b.made();
    assert_eq!(made.len(), 1);
    assert_eq!(made[0]["discounts[0][promotion_code]"], "promo_1");
    assert_eq!(made[0]["metadata[velvet_consent]"], "I agree.");
    assert!(made[0].contains_key("metadata[velvet_consent_at]"));
    let me = b.me(&token).await;
    assert_eq!((&me["sync"], &me["free"]), (&json!("on"), &json!(true)));
    // Made once.
    b.server.service.sweep().await;
    assert!(b.made().is_empty());
}

#[tokio::test]
async fn a_free_sign_up_stripe_missed_is_made_up_for() {
    let b = billed_as(SignupMode::Closed, |_| {}).await;
    let (account, token) = b.free_signup().await;
    b.down(Some(500));
    b.confirm(&account).await;
    b.server.service.sweep().await;
    assert_eq!(b.me(&token).await["sync"], "never");
    b.down(None);
    b.made();
    b.server.service.sweep().await;
    assert_eq!(b.made().len(), 1);
    assert_eq!(b.me(&token).await["sync"], "on");
}

#[tokio::test]
async fn a_free_sign_up_with_a_taken_address_gives_nothing() {
    let b = billed_as(SignupMode::Closed, |_| {}).await;
    let (account, token) = b.free_signup().await;
    b.confirm(&account).await;
    b.set(vec![]);
    b.made();
    let free = json!({ "code": "FRIENDS", "consent": "I agree." });
    let body = json!({ "email": account.email, "password": PASSWORD, "device_name": "phone", "free": free });
    let (status, _) = call(&b.server, "POST", "signup", None, body).await;
    assert_eq!(status, 201);
    b.server.service.sweep().await;
    assert!(b.made().is_empty());
    assert_eq!(b.me(&token).await["free"], true);
}

#[tokio::test]
async fn a_free_sign_up_says_what_checkout_asks() {
    let b = billed_as(SignupMode::Closed, |c| {
        c.countries = Some(vec!["US".into()])
    })
    .await;
    let codes = |b: &Billed| {
        b.stripe
            .lock()
            .unwrap()
            .codes
            .insert("FRIENDS".into(), "free1".into())
    };
    codes(&b);
    for (consent, country, want) in [
        ("", json!("US"), (400, "bad_request")),
        ("I agree.", Value::Null, (403, "country_unavailable")),
        ("I agree.", json!("DE"), (403, "country_unavailable")),
    ] {
        let free = json!({ "code": "FRIENDS", "consent": consent, "country": country });
        let body = json!({ "email": "a@example.com", "password": PASSWORD, "device_name": "phone", "free": free });
        let (status, body) = call(&b.server, "POST", "signup", None, body).await;
        assert_eq!((status, body["error"].as_str().unwrap()), want);
    }
    assert!(b.calls().is_empty());
}

#[tokio::test]
async fn comp_gives_a_free_subscription() {
    let b = billed().await;
    let (account, token) = b.account().await;
    let comp = async || admin(b.dir.path(), &b.api, &["comp", &account.email]).await;
    // A coupon that runs out would ask for a card later.
    b.stripe.lock().unwrap().duration = Some("once".into());
    assert!(comp().await.unwrap_err().contains("100% off, forever"));
    b.stripe.lock().unwrap().duration = None;
    let out = comp().await.unwrap();
    assert_eq!(out, format!("{} now syncs for free.\n", account.email));
    let up = add_version(&b.server.s(&token), account.client_id, Uuid::nil()).await;
    assert_eq!(up.status(), 200);
    assert!(b.me(&token).await["free"].as_bool().unwrap());
    // Again: nothing new is made.
    b.calls();
    assert!(comp().await.unwrap().contains("already syncs for free"));
    let made = b.calls().iter().any(|(c, _)| c == "POST subscriptions");
    assert!(!made);

    // Never beside a subscription that is paid for.
    b.set(vec![subscription("trialing", now_ms() + DAY_MS)]);
    assert!(
        comp()
            .await
            .unwrap_err()
            .contains("Cancel it in Stripe first")
    );
    assert!(!b.calls().iter().any(|(c, _)| c == "POST subscriptions"));
}

#[tokio::test]
async fn a_customer_made_in_the_dashboard_is_linked_once() {
    let b = billed().await;
    let (account, token) = b.account().await;
    b.set(vec![free(now_ms() + 30 * DAY_MS, "free1")]);
    for wrong in [
        None,
        Some("nonsense".to_string()),
        Some(Uuid::new_v4().to_string()),
    ] {
        b.stripe.lock().unwrap().dash = wrong;
        assert_eq!(b.event("subscription", "cus_dash").await, 200);
        assert_eq!(b.me(&token).await["sync"], "never");
    }
    b.stripe.lock().unwrap().dash = Some(account.uid.to_string());
    // Unreachable: Stripe sends it again.
    b.down(Some(500));
    assert_eq!(b.event("subscription", "cus_dash").await, 500);
    b.down(None);
    assert_eq!(b.event("subscription", "cus_dash").await, 200);
    assert_eq!(b.me(&token).await["sync"], "on");

    // An account that has a customer keeps it.
    let b = billed().await;
    let (account, token) = b
        .subscribed(subscription("active", now_ms() + DAY_MS))
        .await;
    b.stripe.lock().unwrap().dash = Some(account.uid.to_string());
    let before = b.me(&token).await;
    b.set(vec![]);
    assert_eq!(b.event("subscription", "cus_dash").await, 200);
    assert_eq!(b.me(&token).await, before);
    let now = b
        .server
        .db
        .account_by_id(account.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(now.billing.customer.as_deref(), Some("cus_1"));
}

#[tokio::test]
async fn billing_starts_only_when_nobody_would_stop_syncing() {
    let dir = TempDir::new().unwrap();
    let server = |on: bool, anyway: bool| {
        let mut cfg = Config::new(dir.path().to_path_buf());
        cfg.web_url = WEB_URL.to_string();
        if on {
            settings("http://127.0.0.1:9")(&mut cfg);
            cfg.stripe.as_mut().unwrap().start_anyway = anyway;
        }
        VelvetServer::new(cfg).unwrap()
    };
    let refused = |on, anyway| server(on, anyway).check_billing_start().unwrap();
    assert_eq!(refused(false, false), None);
    let db =
        velvet_server::accounts::db::Db::open(&dir.path().join("velvet-server.sqlite3")).unwrap();
    db.create_account("ana@example.com", "x", Uuid::new_v4(), now_ms())
        .await
        .unwrap();
    for _ in 0..2 {
        let why = refused(true, false).unwrap();
        assert!(
            why.contains("stop syncing: 1.") && why.contains("admin comp"),
            "{why}"
        );
    }
    assert_eq!(refused(true, true), None);
    // On from here: new accounts without a subscription are normal.
    assert_eq!(refused(true, false), None);
    // Off and on again asks again.
    assert_eq!(refused(false, false), None);
    assert!(refused(true, false).is_some());
}

#[tokio::test]
async fn the_days_shown_are_the_emails_days() {
    let l = lapsed().await;
    // The server was off, so the email names a later day.
    l.b.clock.advance(DAY * 200);
    l.b.server.service.sweep().await;
    let shown = l.b.me(&l.token).await["delete_on"]
        .as_str()
        .unwrap()
        .to_string();
    let shown = chrono::NaiveDate::parse_from_str(&shown, "%Y-%m-%d").unwrap();
    let mail = l.b.mailer.sent().last().unwrap().body.clone();
    assert!(
        mail.contains(&shown.format("%B %-d, %Y").to_string()),
        "{mail}"
    );
}

#[tokio::test]
async fn stops_soon_never_names_a_day_that_has_passed() {
    // Paid until noon: the 33rd day after it is over 12 hours before sync stops.
    let noon = now_ms().div_euclid(DAY_MS) * DAY_MS - DAY_MS / 2;
    let l = lapsed_at(noon).await;
    let named_over = noon + 33 * DAY_MS + DAY_MS / 2;
    let wait = (named_over + DAY_MS / 24 - now_ms()) as u64;
    l.b.clock.advance(Duration::from_millis(wait));
    l.b.server.service.sweep().await;
    assert_eq!(l.b.me(&l.token).await["sync"], "read_only");
    assert!(l.subjects().is_empty());
}

#[tokio::test]
async fn comp_and_a_checkout_at_once_leave_one_customer_and_no_page() {
    for slow in ["/v1/customers", "/v1/subscriptions"] {
        let b = billed().await;
        let (account, token) = b.account().await;
        {
            let mut s = b.stripe.lock().unwrap();
            s.many = true;
            s.slow = Some(slow.into());
        }
        let args = ["comp", account.email.as_str()];
        let (out, page) = tokio::join!(admin(b.dir.path(), &b.api, &args), async {
            tokio::time::sleep(Duration::from_millis(700)).await;
            b.checkout(&token, "month").await
        });
        assert!(out.unwrap().contains("now syncs for free"));
        assert!([200, 409].contains(&page.0), "{page:?}");
        let calls = b.calls();
        let made = calls
            .iter()
            .find(|(c, _)| c == "POST subscriptions")
            .unwrap();
        let now = b
            .server
            .db
            .account_by_id(account.id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(now.billing.customer.as_ref(), Some(&made.1["customer"]));
        assert!(b.stripe.lock().unwrap().open_pages.is_empty(), "{slow}");
    }
}

#[tokio::test]
async fn after_billing_was_off_a_deletion_needs_a_new_email() {
    let l = lapsed().await;
    l.pass(88).await;
    assert_eq!(l.subjects().last().unwrap(), DELETED_SOON);
    let start = async |on: bool, anyway: bool| {
        let (clock, mailer, api) = (l.b.clock.clone(), l.b.mailer.clone(), l.b.api.clone());
        let build = move |cfg| VelvetServer::with_mailer(cfg, mailer, clock).unwrap();
        let tweak = move |cfg: &mut Config| {
            settings(&api)(cfg);
            match on {
                true => cfg.stripe.as_mut().unwrap().start_anyway = anyway,
                false => cfg.stripe = None,
            }
        };
        TestServer::start_built(l.b.dir.path(), tweak, build).await
    };
    let off = start(false, false).await;
    assert_eq!(off.service.check_billing_start().unwrap(), None);
    l.b.clock.advance(DAY * 100);
    let up = add_version(&off.s(&l.token), l.account.client_id, l.last).await;
    assert_eq!(up.status(), 200);

    // It would stop syncing, so the switch is refused.
    let refused = start(true, false).await.service.check_billing_start();
    assert!(refused.unwrap().unwrap().contains("stop syncing: 1."));
    let on = start(true, true).await;
    assert_eq!(on.service.check_billing_start().unwrap(), None);
    let before = l.subjects().len();
    on.service.sweep().await;
    assert!(l.kept());
    assert_eq!(l.subjects()[before..], [DELETED_SOON]);
    for _ in 0..6 {
        l.b.clock.advance(DAY);
        on.service.sweep().await;
    }
    assert!(l.kept());
    for _ in 0..4 {
        l.b.clock.advance(DAY);
        on.service.sweep().await;
    }
    assert!(!l.kept());
    // The record of the first email stays.
    let kinds = l.b.server.db.billing_notices(l.account.id).await.unwrap();
    let of = |k: &str| kinds.iter().filter(|(kind, _)| kind.starts_with(k)).count();
    assert_eq!(of("delete_soon"), 2);
}

#[tokio::test]
async fn signing_out_while_the_checkout_request_arrives_refuses_it() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let b = billed().await;
    let (_, token) = b.account().await;
    let body = json!({ "interval": "month", "consent": "I agree." }).to_string();
    let base = reqwest::Url::parse(&b.server.base).unwrap();
    let addr = (base.host_str().unwrap(), base.port().unwrap());
    let mut conn = tokio::net::TcpStream::connect(addr).await.unwrap();
    let head = format!(
        "POST {}/account/api/billing/checkout HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\
         Authorization: Bearer {token}\r\nContent-Length: {}\r\n\r\n",
        base.path().trim_end_matches('/'),
        body.len()
    );
    conn.write_all(head.as_bytes()).await.unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    let out = call(&b.server, "POST", "logout", Some(&token), Value::Null).await;
    assert_eq!(out.0, 204);
    conn.write_all(body.as_bytes()).await.unwrap();
    let mut answer = String::new();
    conn.read_to_string(&mut answer).await.unwrap();
    assert!(answer.starts_with("HTTP/1.1 401"), "{answer}");
    assert!(b.calls().is_empty());
}
