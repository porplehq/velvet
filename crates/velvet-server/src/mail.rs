//! Email: the [`Mailer`] that sends it ([`SmtpMailer`] over lettre, or
//! [`MemoryMailer`] for tests), the links it carries and its texts.
//!
//! Mail is plain text: one line saying what the link is for, the link, and
//! "If this wasn't you, ignore this email." Links open the web app
//! (`WEB_URL`), which calls the account API.

use std::sync::Mutex;

use async_trait::async_trait;
use lettre::message::Mailbox;
use lettre::message::header::ContentType;
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};

/// Sends one plain-text email.
#[async_trait]
pub trait Mailer: Send + Sync {
    async fn send(&self, to: &str, subject: &str, body: &str) -> anyhow::Result<()>;
}

/// Sends through `SMTP_URL` as `SMTP_FROM`. Replies go to `SUPPORT_EMAIL`,
/// when it is set.
pub struct SmtpMailer {
    transport: AsyncSmtpTransport<Tokio1Executor>,
    from: Mailbox,
    reply_to: Option<Mailbox>,
}

impl SmtpMailer {
    /// Parses the settings; connects only when sending. Errors name the
    /// variable (and never repeat the URL, which may hold a password).
    pub fn new(url: &str, from: &str, reply_to: Option<&str>) -> Result<SmtpMailer, String> {
        let transport = AsyncSmtpTransport::<Tokio1Executor>::from_url(url)
            .map_err(
                |_| "SMTP_URL isn't an SMTP URL such as smtps://user:pass@mail.example.com:465",
            )?
            .build();
        let from = from
            .parse::<Mailbox>()
            .map_err(|_| "SMTP_FROM isn't an address such as Velvet <velvet@example.com>")?;
        let reply_to = reply_to
            .map(str::parse::<Mailbox>)
            .transpose()
            .map_err(|_| "SUPPORT_EMAIL isn't an address such as help@example.com")?;
        Ok(SmtpMailer {
            transport,
            from,
            reply_to,
        })
    }

    fn message(&self, to: &str, subject: &str, body: &str) -> anyhow::Result<Message> {
        let mut message = Message::builder().from(self.from.clone());
        if let Some(reply_to) = &self.reply_to {
            message = message.reply_to(reply_to.clone());
        }
        Ok(message
            .to(to.parse::<Mailbox>()?)
            .subject(subject)
            .header(ContentType::TEXT_PLAIN)
            .body(body.to_string())?)
    }
}

#[async_trait]
impl Mailer for SmtpMailer {
    async fn send(&self, to: &str, subject: &str, body: &str) -> anyhow::Result<()> {
        self.transport
            .send(self.message(to, subject, body)?)
            .await?;
        Ok(())
    }
}

/// One mail a [`MemoryMailer`] kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mail {
    pub to: String,
    pub subject: String,
    pub body: String,
}

/// Keeps every mail instead of sending it (tests).
#[derive(Default)]
pub struct MemoryMailer {
    sent: Mutex<Vec<Mail>>,
}

impl MemoryMailer {
    /// The mails so far, oldest first.
    pub fn sent(&self) -> Vec<Mail> {
        self.sent.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }
}

#[async_trait]
impl Mailer for MemoryMailer {
    async fn send(&self, to: &str, subject: &str, body: &str) -> anyhow::Result<()> {
        self.sent
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push(Mail {
                to: to.to_string(),
                subject: subject.to_string(),
                body: body.to_string(),
            });
        Ok(())
    }
}

/// `{web_url}/#/verify?token=<token>`.
pub fn verify_link(web_url: &str, token: &str) -> String {
    format!("{web_url}/#/verify?token={token}")
}

/// `{web_url}/#/reset?token=<token>`.
pub fn reset_link(web_url: &str, token: &str) -> String {
    format!("{web_url}/#/reset?token={token}")
}

/// `{web_url}/#/cancel?token=<token>`.
pub fn cancel_link(web_url: &str, token: &str) -> String {
    format!("{web_url}/#/cancel?token={token}")
}

/// `{web_url}/#/waiting?token=<token>`.
pub fn waiting_link(web_url: &str, token: &str) -> String {
    format!("{web_url}/#/waiting?token={token}")
}

/// `{web_url}/#/signup?invite=<code>`.
pub fn invite_link(web_url: &str, code: &str) -> String {
    format!("{web_url}/#/signup?invite={code}")
}

const IGNORE: &str = "If this wasn't you, ignore this email.";

/// Subject and body of a verification mail.
pub fn verify_mail(web_url: &str, token: &str) -> (&'static str, String) {
    let link = verify_link(web_url, token);
    (
        "Confirm your Velvet email address",
        format!("Open this link to confirm your email address for Velvet:\n\n{link}\n\n{IGNORE}\n"),
    )
}

const NOT_YOU: &str = "If this wasn't you, change your password.";

/// `name`: the new device's own words, kept to one quoted line.
pub fn device_linked(name: &str) -> (&'static str, String) {
    let name = name.replace(
        |c: char| c.is_control() || c == '\u{2028}' || c == '\u{2029}',
        " ",
    );
    (
        "New device linked to Velvet",
        format!(
            "A device was linked to your Velvet account. It calls itself \"{name}\".\n\nIf this wasn't you, sign it out in Settings, then change your password and replace your encryption key.\n"
        ),
    )
}

/// What changed about two-step sign-in.
pub enum SecondStep {
    On,
    AppAdded,
    AppReplaced,
    PasskeyAdded,
    PasskeyRemoved,
}

pub fn second_step_changed(change: SecondStep) -> (&'static str, String) {
    let done = match change {
        SecondStep::AppAdded => "You can now sign in to Velvet with an authenticator app too.",
        SecondStep::AppReplaced => {
            "Two-step sign-in for Velvet now uses another authenticator app."
        }
        SecondStep::PasskeyAdded => "A passkey was added to your Velvet account.",
        SecondStep::PasskeyRemoved => "A passkey was removed from your Velvet account.",
        SecondStep::On => {
            "Two-step sign-in is on for your Velvet account. Keep your recovery codes somewhere safe. Devices that are already signed in stay signed in: if you don't know one, sign it out in Settings."
        }
    };
    (
        "Two-step sign-in changed for Velvet",
        format!("{done}\n\n{NOT_YOU}\n"),
    )
}

/// Two-step sign-in was turned off.
pub fn second_step_off() -> (&'static str, String) {
    (
        "Two-step sign-in is off for Velvet",
        format!("Your Velvet account now needs only your password to sign in.\n\n{NOT_YOU}\n"),
    )
}

/// The recovery codes were replaced.
pub fn new_recovery_codes() -> (&'static str, String) {
    (
        "New recovery codes for Velvet",
        format!("You made new recovery codes. The old ones no longer work.\n\n{NOT_YOU}\n"),
    )
}

/// Someone signed in with a recovery code; `left` are unused.
pub fn recovery_code_used(left: u32) -> (&'static str, String) {
    (
        "A Velvet recovery code was used",
        format!(
            "Someone signed in to your Velvet account with a recovery code. You have {left} left.\n\n{NOT_YOU}\n"
        ),
    )
}

/// Wrong codes kept coming after the right password.
pub fn wrong_codes() -> (&'static str, String) {
    (
        "Someone may have your Velvet password",
        format!(
            "Someone entered your Velvet password, then several wrong sign-in codes. They didn't get in.\n\n{NOT_YOU}\n"
        ),
    )
}

/// Subject and body of a password reset mail.
pub fn reset_mail(web_url: &str, token: &str) -> (&'static str, String) {
    let link = reset_link(web_url, token);
    (
        "Reset your Velvet password",
        format!("Open this link to set a new Velvet password:\n\n{link}\n\n{IGNORE}\n"),
    )
}

/// Subject and body of a mail with the link to cancel the subscription.
pub fn cancel_mail(web_url: &str, token: &str) -> (&'static str, String) {
    let link = cancel_link(web_url, token);
    (
        "Cancel your Velvet subscription",
        format!("Open this link to cancel your Velvet subscription:\n\n{link}\n\n{IGNORE}\n"),
    )
}

/// Subject and body of the mail that confirms an entry on the waiting list.
pub fn waiting_mail(web_url: &str, token: &str) -> (&'static str, String) {
    let link = waiting_link(web_url, token);
    (
        "Confirm your email for Velvet Tasks Sync",
        format!(
            "Open this link and we'll email you when Velvet Tasks Sync opens in your country:\n\n{link}\n\nThe same link removes your email again.\n\n{IGNORE}\n"
        ),
    )
}

/// Subject and body of the mail once it opened. `postal`: the sender's postal
/// address, which such a mail has to name.
pub fn waiting_over_mail(web_url: &str, postal: &str) -> (&'static str, String) {
    (
        "Velvet Tasks Sync is now in your country",
        format!(
            "You asked us to tell you. You can start here:\n\n{web_url}/#/billing\n\nWe've deleted your email from the list, so this is the only email about it.\n\n{postal}\n"
        ),
    )
}

/// Subject and body of the notice to an address someone tried to sign up
/// with again.
pub fn signup_notice() -> (&'static str, &'static str) {
    (
        "Someone tried to sign up for Velvet with your address",
        "If it was you, sign in instead. If it wasn't, ignore this email.\n",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_point_at_the_web_app() {
        let web = "https://velvet.example.com";
        assert_eq!(
            verify_link(web, "t"),
            "https://velvet.example.com/#/verify?token=t"
        );
        assert_eq!(
            reset_link(web, "t"),
            "https://velvet.example.com/#/reset?token=t"
        );
        assert_eq!(
            invite_link(web, "c"),
            "https://velvet.example.com/#/signup?invite=c"
        );
        let (subject, body) = reset_mail(web, "t");
        assert_eq!(subject, "Reset your Velvet password");
        assert!(body.contains("https://velvet.example.com/#/reset?token=t\n"));
        assert!(body.trim_end().ends_with(IGNORE));
    }

    #[test]
    fn smtp_settings_are_checked() {
        assert!(
            SmtpMailer::new(
                "smtps://u:p@mail.example.com:465",
                "Velvet <p@example.com>",
                None
            )
            .is_ok()
        );
        assert!(SmtpMailer::new("smtp://localhost:2525", "p@example.com", None).is_ok());
        let err = SmtpMailer::new("http://secret@mail.example.com", "p@example.com", None)
            .err()
            .unwrap();
        assert!(err.contains("SMTP_URL") && !err.contains("secret"), "{err}");
        let err = SmtpMailer::new("smtp://localhost", "not an address", None)
            .err()
            .unwrap();
        assert!(err.contains("SMTP_FROM"), "{err}");
        let err = SmtpMailer::new("smtp://localhost", "p@example.com", Some("not an address"))
            .err()
            .unwrap();
        assert!(err.contains("SUPPORT_EMAIL"), "{err}");
    }

    #[test]
    fn replies_go_to_support() {
        let sent = |reply_to| {
            let m = SmtpMailer::new("smtp://localhost", "Velvet <noreply@example.com>", reply_to);
            let m = m
                .unwrap()
                .message("ann@example.com", "Hi", "Body\n")
                .unwrap();
            String::from_utf8(m.formatted()).unwrap()
        };
        let mail = sent(Some("help@example.org"));
        assert!(mail.contains("Reply-To: help@example.org\r\n"), "{mail}");
        assert!(!sent(None).contains("Reply-To"));
    }
}
