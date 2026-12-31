//! The account API, key forms and linking devices: static functions of
//! [`VelvetWasm`], plus the session config every session binding takes. JSON
//! strings in and out; errors are `{"kind", "message"}`, and no message
//! carries a token, a key, a password or a setup code.

use crate::http::FetchHttp;
use crate::{Res, VelvetWasm, error_body, invalid, js_err, parse, to_json};
use futures::lock::Mutex;
use serde::Deserialize;
use serde_json::json;
use velvet_core::VelvetError;
use velvet_core::account::{AccountApi, FreeLink, Order, SignedIn, TokenExpiry};
use velvet_core::key::{EncryptionKey, KeyFormat, parse_key, parse_raw};
use velvet_core::link_device::{Joiner, Linker};
use velvet_core::linking::{LinkCode, Linked};
use velvet_core::rotation::{self, Committed, PendingKey};
use velvet_core::sync::{KeyCheck, ServerUrl, Session, SyncConfig, session_url};
use wasm_bindgen::prelude::*;

/// A device session and the key it syncs with, as the worker stores them.
pub(crate) struct SessionConfig {
    pub server: ServerUrl,
    pub session: Session,
    pub sync: SyncConfig,
}

#[derive(Deserialize)]
struct SessionConfigJson {
    server: String,
    token: String,
    client_id: uuid::Uuid,
    key: String,
    key_format: u8,
}

/// `{"server", "token", "client_id", "key", "key_format"}`. The error names
/// no value: serde's would quote a bad one.
pub(crate) fn session_config(json: &str) -> Res<SessionConfig> {
    let c: SessionConfigJson = serde_json::from_str(json).map_err(|_| {
        invalid("bad session config: expected server, token, client_id, key and key_format (2)")
    })?;
    let server = ServerUrl::parse(&c.server).map_err(js_err)?;
    let session = Session::new(c.token).map_err(js_err)?;
    let key = parse_raw(&c.key).map_err(js_err)?;
    let format = KeyFormat::from_u8(c.key_format).map_err(js_err)?;
    let sync = SyncConfig::session(&server, &session, c.client_id, &key, format, false);
    Ok(SessionConfig {
        server,
        session,
        sync,
    })
}

pub(crate) fn api(server: &ServerUrl) -> AccountApi<FetchHttp> {
    AccountApi::new(server.clone(), FetchHttp)
}

pub(crate) fn server_api(server: &str) -> Res<AccountApi<FetchHttp>> {
    Ok(api(&ServerUrl::parse(server).map_err(js_err)?))
}

pub(crate) fn session(token: String) -> Res<Session> {
    Session::new(token).map_err(js_err)
}

pub(crate) fn format_number(f: KeyFormat) -> u8 {
    f as u8
}

fn signed_in(s: SignedIn) -> String {
    json!({
        "token": s.session.as_str(),
        "client_id": s.client_id,
        "key_format": format_number(s.key_format),
        "uid": s.uid,
    })
    .to_string()
}

/// `"never"`, `{"days": n}` or `{"at_ms": n}`.
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum ExpiryJson {
    Never,
    #[serde(untagged)]
    Days {
        days: u32,
    },
    #[serde(untagged)]
    At {
        at_ms: i64,
    },
    /// The last day the token works, in `tz` (IANA): `TokenExpiry::through_date`.
    #[serde(untagged)]
    Through {
        date: String,
        tz: String,
    },
}

fn session_id(id: f64) -> Res<i64> {
    if id.is_finite() && id.fract() == 0.0 && id.abs() < 9_007_199_254_740_992.0 {
        Ok(id as i64)
    } else {
        Err(invalid("bad session id"))
    }
}

#[wasm_bindgen]
impl VelvetWasm {
    /// `ServerInfo` of the server at `server`.
    #[wasm_bindgen(js_name = accountInfo)]
    pub async fn account_info(server: String) -> Res<String> {
        to_json(&server_api(&server)?.info().await.map_err(js_err)?)
    }

    /// Whether the server dropped this version: an `AppCheck`. `known_json`:
    /// the `MinApp` of the last answer.
    #[wasm_bindgen(js_name = appCheck)]
    pub async fn app_check(
        server: String,
        known_json: Option<String>,
        now_ms: f64,
        again: bool,
    ) -> Res<String> {
        let known = match known_json {
            Some(json) => Some(parse("minimum version", &json)?),
            None => None,
        };
        let api = server_api(&server)?;
        let out = velvet_core::min_app::check(&api, known, now_ms as i64, again).await;
        to_json(&out.map_err(js_err)?)
    }

    /// Fails with `update_required` when the server dropped this version.
    #[wasm_bindgen(js_name = appSupported)]
    pub async fn app_supported(server: String) -> Res<()> {
        velvet_core::min_app::supported(&server_api(&server)?)
            .await
            .map_err(js_err)
    }

    /// `{token, client_id, key_format}` of a new account's device session.
    /// `free_json`: a `FreeLink`.
    pub async fn signup(
        server: String,
        email: String,
        password: String,
        device_name: String,
        invite: Option<String>,
        free_json: Option<String>,
    ) -> Res<String> {
        let api = server_api(&server)?;
        let free: Option<FreeLink> = match free_json {
            Some(json) => Some(parse("free link", &json)?),
            None => None,
        };
        let s = api
            .signup(
                &email,
                &password,
                &device_name,
                invite.as_deref(),
                free.as_ref(),
            )
            .await
            .map_err(js_err)?;
        Ok(signed_in(s))
    }

    /// `{token, client_id, key_format}`. `code` or `passkey` (a
    /// `PasskeyAnswer`): the second step's.
    pub async fn login(
        server: String,
        email: String,
        password: String,
        device_name: String,
        code: Option<String>,
        passkey: Option<String>,
    ) -> Res<String> {
        let api = server_api(&server)?;
        let s = match passkey {
            Some(p) => {
                api.login_with_passkey(&email, &password, &device_name, &parse("passkey", &p)?)
                    .await
            }
            None => {
                api.login(&email, &password, &device_name, code.as_deref())
                    .await
            }
        };
        Ok(signed_in(s.map_err(js_err)?))
    }

    /// `SecondStepOptions`.
    #[wasm_bindgen(js_name = secondStepOptions)]
    pub async fn second_step_options(
        server: String,
        email: String,
        password: String,
    ) -> Res<String> {
        let api = server_api(&server)?;
        to_json(
            &api.second_step_options(&email, &password)
                .await
                .map_err(js_err)?,
        )
    }

    /// `PasskeySetup`.
    #[wasm_bindgen(js_name = secondStepPasskey)]
    pub async fn second_step_passkey(
        server: String,
        token: String,
        password: String,
    ) -> Res<String> {
        let (api, s) = (server_api(&server)?, session(token)?);
        to_json(
            &api.second_step_passkey(&s, &password)
                .await
                .map_err(js_err)?,
        )
    }

    /// `made`: a `NewPasskey`. As `secondStepConfirm`.
    #[wasm_bindgen(js_name = secondStepPasskeyConfirm)]
    pub async fn second_step_passkey_confirm(
        server: String,
        token: String,
        made: String,
    ) -> Res<String> {
        let (api, s) = (server_api(&server)?, session(token)?);
        let codes = api
            .second_step_passkey_confirm(&s, &parse("passkey", &made)?)
            .await;
        to_json(&codes.map_err(js_err)?)
    }

    #[wasm_bindgen(js_name = secondStepPasskeyRemove)]
    pub async fn second_step_passkey_remove(
        server: String,
        token: String,
        password: String,
        id: String,
    ) -> Res<()> {
        let (api, s) = (server_api(&server)?, session(token)?);
        api.second_step_passkey_remove(&s, &password, &id)
            .await
            .map_err(js_err)
    }

    /// `SecondStep`.
    #[wasm_bindgen(js_name = secondStep)]
    pub async fn second_step(server: String, token: String) -> Res<String> {
        let api = server_api(&server)?;
        to_json(&api.second_step(&session(token)?).await.map_err(js_err)?)
    }

    /// `AppSetup`.
    #[wasm_bindgen(js_name = secondStepApp)]
    pub async fn second_step_app(server: String, token: String, password: String) -> Res<String> {
        let (api, s) = (server_api(&server)?, session(token)?);
        to_json(&api.second_step_app(&s, &password).await.map_err(js_err)?)
    }

    /// The recovery codes (`string[]`), or `null` when the ones there are stay.
    #[wasm_bindgen(js_name = secondStepConfirm)]
    pub async fn second_step_confirm(server: String, token: String, code: String) -> Res<String> {
        let (api, s) = (server_api(&server)?, session(token)?);
        to_json(&api.second_step_confirm(&s, &code).await.map_err(js_err)?)
    }

    /// New recovery codes (`string[]`).
    #[wasm_bindgen(js_name = secondStepRecoveryCodes)]
    pub async fn second_step_recovery_codes(
        server: String,
        token: String,
        password: String,
    ) -> Res<String> {
        let (api, s) = (server_api(&server)?, session(token)?);
        let codes = api.second_step_recovery_codes(&s, &password).await;
        to_json(&codes.map_err(js_err)?)
    }

    #[wasm_bindgen(js_name = secondStepOff)]
    pub async fn second_step_off(server: String, token: String, password: String) -> Res<()> {
        let (api, s) = (server_api(&server)?, session(token)?);
        api.second_step_off(&s, &password).await.map_err(js_err)
    }

    /// Revokes the session `token`.
    pub async fn logout(server: String, token: String) -> Res<()> {
        server_api(&server)?
            .logout(&session(token)?)
            .await
            .map_err(js_err)
    }

    /// `Me`.
    pub async fn me(server: String, token: String) -> Res<String> {
        to_json(
            &server_api(&server)?
                .me(&session(token)?)
                .await
                .map_err(js_err)?,
        )
    }

    /// `Plan` of the server at `server`.
    #[wasm_bindgen(js_name = billingPlan)]
    pub async fn billing_plan(server: String) -> Res<String> {
        to_json(&server_api(&server)?.plan().await.map_err(js_err)?)
    }

    /// The payment page's address, for an `Order`.
    #[wasm_bindgen(js_name = billingCheckout)]
    pub async fn billing_checkout(
        server: String,
        token: String,
        order_json: String,
    ) -> Res<String> {
        let order: Order = parse("order", &order_json)?;
        server_api(&server)?
            .checkout(&session(token)?, &order)
            .await
            .map_err(js_err)
    }

    /// The address of the page to manage the subscription (`open`: `cancel` or `card`).
    #[wasm_bindgen(js_name = billingPortal)]
    pub async fn billing_portal(
        server: String,
        token: String,
        open: Option<String>,
    ) -> Res<String> {
        server_api(&server)?
            .portal(&session(token)?, open.as_deref())
            .await
            .map_err(js_err)
    }

    /// `SessionInfo[]`.
    pub async fn sessions(server: String, token: String) -> Res<String> {
        to_json(
            &server_api(&server)?
                .sessions(&session(token)?)
                .await
                .map_err(js_err)?,
        )
    }

    #[wasm_bindgen(js_name = revokeSession)]
    pub async fn revoke_session(server: String, token: String, id: f64) -> Res<()> {
        let id = session_id(id)?;
        server_api(&server)?
            .revoke(&session(token)?, id)
            .await
            .map_err(js_err)
    }

    /// `{token, id}` of a new agent token. `scopes_json` is a string array;
    /// `expiry_json` is `"never"`, `{"days": 30|90}`, `{"at_ms": n}` or
    /// `{"date": "YYYY-MM-DD", "tz": "<IANA zone>"}` (the last day it works).
    #[wasm_bindgen(js_name = createToken)]
    pub async fn create_token(
        server: String,
        token: String,
        name: String,
        scopes_json: String,
        expiry_json: String,
    ) -> Res<String> {
        let scopes: Vec<String> = parse("scopes", &scopes_json)?;
        let expiry = match parse::<ExpiryJson>("expiry", &expiry_json)? {
            ExpiryJson::Never => TokenExpiry::Never,
            ExpiryJson::Days { days } => TokenExpiry::Days(days),
            ExpiryJson::At { at_ms } => TokenExpiry::At(at_ms),
            ExpiryJson::Through { date, tz } => {
                let tz = tz
                    .parse::<chrono_tz::Tz>()
                    .map_err(|_| invalid(format!("unknown time zone {tz:?}")))?;
                // The page's clock (chrono's needs a feature this crate doesn't turn on).
                let now = chrono::DateTime::from_timestamp_millis(js_sys::Date::now() as i64)
                    .ok_or_else(|| invalid("the clock is out of range"))?;
                TokenExpiry::through_date(&date, &tz, now).map_err(js_err)?
            }
        };
        let t = server_api(&server)?
            .create_token(&session(token)?, &name, &scopes, expiry)
            .await
            .map_err(js_err)?;
        Ok(json!({"token": t.token.as_str(), "id": t.id}).to_string())
    }

    /// `revoke_json` is an array of session ids to sign out.
    #[wasm_bindgen(js_name = changePassword)]
    pub async fn change_password(
        server: String,
        token: String,
        current: String,
        next: String,
        revoke_json: String,
    ) -> Res<()> {
        let revoke: Vec<i64> = parse("session ids", &revoke_json)?;
        server_api(&server)?
            .change_password(&session(token)?, &current, &next, &revoke)
            .await
            .map_err(js_err)
    }

    /// Throws `account` with the code `wrong_password` for a wrong password.
    #[wasm_bindgen(js_name = checkPassword)]
    pub async fn check_password(server: String, token: String, password: String) -> Res<()> {
        server_api(&server)?
            .check_password(&session(token)?, &password)
            .await
            .map_err(js_err)
    }

    /// Taskwarrior's settings for the agent token `token`:
    /// `{server_url, client_id, encryption_secret}`.
    #[wasm_bindgen(js_name = taskwarriorSettings)]
    pub fn taskwarrior_settings(
        server: String,
        token: String,
        client_id: String,
        key: String,
    ) -> Res<String> {
        let server = ServerUrl::parse(&server).map_err(js_err)?;
        let key = parse_raw(&key).map_err(js_err)?;
        to_json(&velvet_core::taskwarrior::settings(
            &server,
            &session(token)?,
            &client_id,
            &key,
        ))
    }

    #[wasm_bindgen(js_name = verifyEmail)]
    pub async fn verify_email(server: String, link_token: String) -> Res<()> {
        server_api(&server)?
            .verify(&link_token)
            .await
            .map_err(js_err)
    }

    #[wasm_bindgen(js_name = verifyResend)]
    pub async fn verify_resend(server: String, token: String) -> Res<()> {
        server_api(&server)?
            .verify_resend(&session(token)?)
            .await
            .map_err(js_err)
    }

    #[wasm_bindgen(js_name = billingCancelRequest)]
    pub async fn billing_cancel_request(server: String, email: String) -> Res<()> {
        server_api(&server)?
            .cancel_request(&email)
            .await
            .map_err(js_err)
    }

    /// The address of the page to cancel, with the token from the emailed link.
    #[wasm_bindgen(js_name = billingCancel)]
    pub async fn billing_cancel(server: String, link_token: String) -> Res<String> {
        server_api(&server)?
            .cancel(&link_token)
            .await
            .map_err(js_err)
    }

    #[wasm_bindgen(js_name = billingWithdraw)]
    pub async fn billing_withdraw(server: String, name: String, email: String) -> Res<()> {
        server_api(&server)?
            .withdraw(&name, &email)
            .await
            .map_err(js_err)
    }

    #[wasm_bindgen(js_name = billingWait)]
    pub async fn billing_wait(server: String, email: String, country: String) -> Res<()> {
        server_api(&server)?
            .wait(&email, &country)
            .await
            .map_err(js_err)
    }

    /// The country, with the token from the emailed link.
    #[wasm_bindgen(js_name = billingWaitConfirm)]
    pub async fn billing_wait_confirm(server: String, link_token: String) -> Res<String> {
        server_api(&server)?
            .wait_confirm(&link_token)
            .await
            .map_err(js_err)
    }

    #[wasm_bindgen(js_name = billingWaitRemove)]
    pub async fn billing_wait_remove(server: String, link_token: String) -> Res<()> {
        server_api(&server)?
            .wait_remove(&link_token)
            .await
            .map_err(js_err)
    }

    #[wasm_bindgen(js_name = resetRequest)]
    pub async fn reset_request(server: String, email: String) -> Res<()> {
        server_api(&server)?
            .reset_request(&email)
            .await
            .map_err(js_err)
    }

    #[wasm_bindgen(js_name = resetConfirm)]
    pub async fn reset_confirm(server: String, link_token: String, password: String) -> Res<()> {
        server_api(&server)?
            .reset_confirm(&link_token, &password)
            .await
            .map_err(js_err)
    }

    /// Commits the rotation `pending_json` (from `rotatePrepare`):
    /// `{"outcome": "done", "key_format": n}`, or `"dropped"` (the old key
    /// stays) or `"unknown"` (keep the pending key) with `"error"`.
    #[wasm_bindgen(js_name = rotateCommit)]
    pub async fn rotate_commit(
        server: String,
        token: String,
        password: String,
        pending_json: String,
    ) -> Res<String> {
        let pending: PendingKey = serde_json::from_str(&pending_json)
            .map_err(|_| invalid("bad pending key: expected client_id, old_client_id and key"))?;
        let api = server_api(&server)?;
        let out = match rotation::commit(&api, &session(token)?, &password, &pending).await {
            Committed::Done(f) => json!({"outcome": "done", "key_format": format_number(f)}),
            Committed::Dropped(e) => json!({"outcome": "dropped", "error": error_body(&e)}),
            Committed::Unknown(e) => json!({"outcome": "unknown", "error": error_body(&e)}),
        };
        Ok(out.to_string())
    }

    /// Drops a pending rotation.
    #[wasm_bindgen(js_name = rotateAbort)]
    pub async fn rotate_abort(server: String, token: String, password: String) -> Res<()> {
        server_api(&server)?
            .rotate_abort(&session(token)?, &password)
            .await
            .map_err(js_err)
    }

    #[wasm_bindgen(js_name = deleteAccount)]
    pub async fn delete_account(server: String, token: String, password: String) -> Res<()> {
        server_api(&server)?
            .delete_account(&session(token)?, &password)
            .await
            .map_err(js_err)
    }

    /// A new encryption key: the 43-character raw form.
    #[wasm_bindgen(js_name = newKey)]
    pub fn new_key() -> String {
        EncryptionKey::generate().to_raw()
    }

    /// The 24 words of the raw key `raw`.
    #[wasm_bindgen(js_name = keyWords)]
    pub fn key_words(raw: String) -> Res<String> {
        Ok(parse_raw(&raw).map_err(js_err)?.to_words())
    }

    /// `{key: raw}` from 24 words or the raw key.
    #[wasm_bindgen(js_name = parseKey)]
    pub fn parse_key(text: String) -> Res<String> {
        let p = parse_key(&text).map_err(js_err)?;
        Ok(json!({"key": p.key.to_raw()}).to_string())
    }

    /// What the server holds for the session's account, through the session:
    /// a `ServerProbe` string; throws `not_subscribed`.
    #[wasm_bindgen(js_name = probeSession)]
    pub async fn probe_session(cfg_json: String) -> Res<String> {
        let c = session_config(&cfg_json)?;
        let url = session_url(&c.server, &c.session);
        let p = velvet_core::sync::probe(&url, c.sync.client_id)
            .await
            .map_err(js_err)?;
        match serde_json::to_value(p) {
            Ok(serde_json::Value::String(s)) => Ok(s),
            _ => Err(js_err(VelvetError::Corrupt("bad probe".into()))),
        }
    }

    /// Whether the session config's key opens the account's data:
    /// `"unlocks"` or `"no_data"`; throws `wrong_key`.
    #[wasm_bindgen(js_name = checkSessionKey)]
    pub async fn check_session_key(cfg_json: String) -> Res<String> {
        let c = session_config(&cfg_json)?;
        let out = match velvet_core::sync::check_key(&c.sync)
            .await
            .map_err(js_err)?
        {
            KeyCheck::Unlocks => "unlocks",
            KeyCheck::NoData => "no_data",
        };
        Ok(out.to_string())
    }
}

/// A signed-in device linking a new one (`velvet_core::link_device`). Calls
/// that overlap wait for each other.
#[wasm_bindgen]
pub struct DeviceLinker {
    code: String,
    linker: Mutex<Linker<FetchHttp>>,
}

#[wasm_bindgen]
impl DeviceLinker {
    pub async fn start(server: String, token: String) -> Res<DeviceLinker> {
        let linker = Linker::start(server_api(&server)?, session(token)?)
            .await
            .map_err(js_err)?;
        Ok(DeviceLinker {
            code: linker.code(),
            linker: Mutex::new(linker),
        })
    }

    #[wasm_bindgen(getter)]
    pub fn code(&self) -> String {
        self.code.clone()
    }

    /// A `LinkState`.
    pub async fn poll(&self) -> Res<String> {
        to_json(&self.linker.lock().await.poll().await.map_err(js_err)?)
    }

    /// `config_json`: the session config whose key the new device gets.
    pub async fn choose(&self, number: u8, config_json: String, email: String) -> Res<()> {
        let c: SessionConfigJson =
            serde_json::from_str(&config_json).map_err(|_| invalid("bad session config"))?;
        let linked = Linked {
            key: parse_raw(&c.key).map_err(js_err)?,
            key_format: KeyFormat::from_u8(c.key_format).map_err(js_err)?,
            client_id: c.client_id,
            email,
        };
        let mut linker = self.linker.lock().await;
        linker.choose(number, &linked).await.map_err(js_err)
    }

    pub async fn deny(&self) -> Res<()> {
        self.linker.lock().await.deny().await.map_err(js_err)
    }
}

/// A new device being linked.
#[wasm_bindgen]
pub struct DeviceJoiner {
    server: String,
    number: u8,
    joiner: Mutex<Joiner<FetchHttp>>,
}

#[wasm_bindgen]
impl DeviceJoiner {
    pub async fn start(code: String, device_name: String) -> Res<DeviceJoiner> {
        let code = LinkCode::parse(&code).map_err(js_err)?;
        velvet_core::min_app::supported(&api(&code.server()))
            .await
            .map_err(js_err)?;
        let joiner = Joiner::start(api(&code.server()), &code, &device_name)
            .await
            .map_err(js_err)?;
        Ok(DeviceJoiner {
            server: joiner.server().as_str().to_string(),
            number: joiner.number(),
            joiner: Mutex::new(joiner),
        })
    }

    #[wasm_bindgen(getter)]
    pub fn server(&self) -> String {
        self.server.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn number(&self) -> u8 {
        self.number
    }

    /// `null` until the other device agreed; then, once, `{token, uid,
    /// client_id, key_format, key, email}`.
    pub async fn poll(&self) -> Res<String> {
        let got = self.joiner.lock().await.poll().await.map_err(js_err)?;
        Ok(match got {
            None => "null".into(),
            Some((s, l)) => json!({
                "token": s.session.as_str(),
                "uid": s.uid,
                "client_id": s.client_id,
                "key_format": s.key_format as u8,
                "key": l.key.to_raw(),
                "email": l.email,
            })
            .to_string(),
        })
    }
}
