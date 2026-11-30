//! Outgoing email: review links for reviewers, and news of comments for the
//! people building a course.
//!
//! With an SMTP server configured (`SCORMCRAFT_SMTP_URL`) mail is sent in the
//! background, so a slow mail server never holds up a request; a failure is
//! logged. Without one nothing is sent: each email is logged by recipient
//! and subject only, since bodies carry review links, and the studio shows
//! the link to pass on by hand.

use std::sync::{Arc, Mutex};

use lettre::message::Mailbox;
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};

/// One plain-text email.
#[derive(Debug, Clone, PartialEq)]
pub struct Email {
    pub to: String,
    pub subject: String,
    pub text: String,
}

/// How the server sends email.
#[derive(Clone, Default)]
pub enum MailConfig {
    /// Log instead of sending.
    #[default]
    Off,
    /// An SMTP URL as lettre reads it (`smtps://user:pass@host:465`,
    /// `smtp://host:587?tls=required`), and the `From` address.
    Smtp { url: String, from: Mailbox },
}

// The URL usually holds a password.
impl std::fmt::Debug for MailConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MailConfig::Off => f.write_str("Off"),
            MailConfig::Smtp { from, .. } => write!(f, "Smtp {{ from: {from} }}"),
        }
    }
}

impl MailConfig {
    /// Check an SMTP URL and `From` address before the server starts.
    pub fn smtp(url: &str, from: &str) -> Result<Self, String> {
        AsyncSmtpTransport::<Tokio1Executor>::from_url(url).map_err(|e| format!("SCORMCRAFT_SMTP_URL: {e}"))?;
        let from = from.parse::<Mailbox>().map_err(|e| format!("SCORMCRAFT_MAIL_FROM: {e}"))?;
        Ok(MailConfig::Smtp { url: url.to_owned(), from })
    }
}

enum Kind {
    Log,
    Smtp { transport: AsyncSmtpTransport<Tokio1Executor>, from: Mailbox },
    /// Kept for a test to read.
    Memory(Arc<Mutex<Vec<Email>>>),
}

pub struct Mailer(Kind);

impl Mailer {
    pub fn new(config: &MailConfig) -> Self {
        match config {
            MailConfig::Off => Mailer(Kind::Log),
            MailConfig::Smtp { url, from } => match AsyncSmtpTransport::<Tokio1Executor>::from_url(url) {
                Ok(t) => Mailer(Kind::Smtp { transport: t.build(), from: from.clone() }),
                // `MailConfig::smtp` checked it, so only a hand-built config gets here.
                Err(e) => {
                    tracing::error!(error = %e, "bad SMTP URL; email will only be logged");
                    Mailer(Kind::Log)
                }
            },
        }
    }

    pub fn memory() -> (Self, Outbox) {
        let sent = Arc::new(Mutex::new(Vec::new()));
        (Mailer(Kind::Memory(sent.clone())), Outbox(sent))
    }

    /// Whether email reaches anyone.
    pub fn sends(&self) -> bool {
        !matches!(self.0, Kind::Log)
    }

    pub fn send(&self, email: Email) {
        match &self.0 {
            Kind::Log => tracing::info!(to = %email.to, subject = %email.subject, "email not sent: no SMTP server is set up"),
            Kind::Memory(sent) => sent.lock().expect("outbox lock").push(email),
            Kind::Smtp { transport, from } => {
                let message = email.to.parse::<Mailbox>().map_err(|e| e.to_string()).and_then(|to| {
                    Message::builder()
                        .from(from.clone())
                        .to(to)
                        .subject(email.subject.clone())
                        .header(lettre::message::header::ContentType::TEXT_PLAIN)
                        .body(email.text)
                        .map_err(|e| e.to_string())
                });
                let message = match message {
                    Ok(m) => m,
                    Err(e) => return tracing::warn!(to = %email.to, error = %e, "email not sent"),
                };
                let transport = transport.clone();
                tokio::spawn(async move {
                    if let Err(e) = transport.send(message).await {
                        tracing::warn!(to = %email.to, error = %e, "email not sent");
                    }
                });
            }
        }
    }
}

/// The emails a test server would have sent.
#[derive(Clone)]
pub struct Outbox(Arc<Mutex<Vec<Email>>>);

impl Outbox {
    /// Everything sent since the last call.
    pub fn take(&self) -> Vec<Email> {
        std::mem::take(&mut *self.0.lock().expect("outbox lock"))
    }
}
