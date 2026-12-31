//! An email in plain text, through the SMTP server of the user.
use super::{Channel, Message, Refused, origin};
use anyhow::{Context, Result, anyhow, ensure};
use futures_util::{FutureExt, future::BoxFuture};
use lettre::{
    AsyncSmtpTransport, AsyncTransport, Tokio1Executor,
    message::{Mailbox, header::ContentType},
    transport::smtp::response::Code,
};
use percent_encoding::percent_decode_str;
use reqwest::Url;
use secrecy::{ExposeSecret, SecretString};

type Server = AsyncSmtpTransport<Tokio1Executor>;

pub struct Mail {
    server: Server,
    from: Mailbox,
    to: Mailbox,
}

const EXPECTED: &str = "VEILLE_ALERT_SMTP: expected smtps://user:password@host:465 or \
    smtp://user:password@host:587, special characters encoded as %40";

/// The password is in the address, which appears in no error.
fn server(address: &SecretString) -> Result<(Server, Url)> {
    let mut url = Url::parse(address.expose_secret()).ok().context(EXPECTED)?;
    ensure!(
        url.has_host() && matches!(url.scheme(), "smtp" | "smtps"),
        EXPECTED
    );
    // A password never leaves in clear. Without one, a local relay can do without TLS.
    let tls = match (url.scheme(), url.password()) {
        ("smtps", _) => None,
        (_, Some(_)) => Some("tls=required"),
        (_, None) => Some("tls=opportunistic"),
    };
    url.set_query(tls);
    let server = Server::from_url(url.as_str()).ok().context(EXPECTED)?;
    Ok((server.build(), url))
}

fn mailbox(setting: &str, address: &str) -> Result<Mailbox> {
    let mailbox = address.parse().ok();
    mailbox.with_context(|| format!("{setting}: expected one address"))
}

impl Mail {
    pub fn new(address: &SecretString, to: &str, from: Option<&str>) -> Result<Self> {
        let (server, url) = server(address)?;
        let to = mailbox("VEILLE_ALERT_EMAIL", to)?;
        let from = match from {
            Some(from) => mailbox("VEILLE_ALERT_FROM", from)?,
            // The user is often the address that this server accepts to send.
            None => percent_decode_str(url.username())
                .decode_utf8_lossy()
                .parse()
                .unwrap_or_else(|_| to.clone()),
        };
        Ok(Self { server, from, to })
    }

    fn compose(&self, message: &Message) -> Result<lettre::Message> {
        // The same message sent again keeps its identity: the mailbox can drop the copy.
        let Message {
            application,
            id,
            created_at,
            ..
        } = message;
        let id = format!("<{created_at}.{application}.{id}@veille>");
        Ok(lettre::Message::builder()
            .from(self.from.clone())
            .to(self.to.clone())
            .message_id((message.created_at != 0).then_some(id))
            .subject(format!("Veille: {}", message.subject))
            .header(ContentType::TEXT_PLAIN)
            .body(message.body.clone())?)
    }

    async fn deliver(&self, message: &Message) -> Result<()> {
        let sent = self.server.send(self.compose(message)?).await;
        sent.map(drop).map_err(|error| match error.status() {
            // The answer of the server can mention the user: only its code is kept.
            Some(code) if error.is_permanent() && !is_about_access(code) => {
                Refused(format!("SMTP {code}")).into()
            }
            Some(code) => anyhow!("SMTP {code}"),
            None if error.is_response() => anyhow!("unreadable answer"),
            None => anyhow!(origin(&error)),
        })
    }
}

/// The account, its password or the encryption. Too many attempts would lock the account.
fn is_about_access(code: Code) -> bool {
    matches!(code.into(), 525_u16 | 530 | 534 | 535 | 538)
}

impl Channel for Mail {
    fn name(&self) -> &'static str {
        "email"
    }

    fn send<'a>(&'a self, message: &'a Message) -> BoxFuture<'a, Result<()>> {
        self.deliver(message).boxed()
    }
}
