//! The alerts. Each channel empties its own queue, kept on the disk. A slow or broken channel delays neither the
//! other one, nor the reception, which does not know this part of Veille.
mod heartbeat;
mod mail;
#[cfg(test)]
mod tests;
mod webhook;

use crate::{
    cli::Settings,
    clock::{DAY, now},
};
use anyhow::{Chain, Context, Result, anyhow, bail, ensure};
use futures_util::future::BoxFuture;
pub use heartbeat::Heartbeat;
use mail::Mail;
use reqwest::{RequestBuilder, Url};
use secrecy::{ExposeSecret, SecretString};
use std::{
    error::Error,
    fmt::{self, Display, Formatter},
    sync::Arc,
    time::Duration,
};
use tokio::{
    sync::Notify,
    time::{Instant, sleep, timeout, timeout_at},
};
use tracing::warn;
use webhook::Webhook;

/// A message that waits for its delivery.
#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    pub application: u32,
    /// Its number for this application.
    pub id: i64,
    /// Unix seconds.
    pub created_at: u64,
    pub subject: String,
    pub body: String,
}

/// Where a message stands among those that wait: its date, its application, its number.
pub type Place = (u64, u32, i64);

impl Message {
    pub fn place(&self) -> Place {
        (self.created_at, self.application, self.id)
    }
}

/// The service does not take this message, but may take the others.
#[derive(Debug)]
struct Refused(String);

impl Display for Refused {
    fn fmt(&self, f: &mut Formatter) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl Error for Refused {}

/// Its error ends in the log: no address, no password, no answer of the server.
pub trait Channel: Send + Sync {
    fn name(&self) -> &'static str;
    fn send<'a>(&'a self, message: &'a Message) -> BoxFuture<'a, Result<()>>;
}

pub type Channels = Vec<Arc<dyn Channel>>;

/// The waiting messages, kept until their delivery.
pub trait Outbox: Send + Sync {
    /// The oldest one for this channel, beyond this place.
    fn next_alert(
        &self,
        channel: &'static str,
        after: Place,
    ) -> BoxFuture<'_, Result<Option<Message>>>;
    fn alert_sent<'a>(&'a self, message: &'a Message) -> BoxFuture<'a, Result<()>>;
}

const TIMEOUT: Duration = Duration::from_secs(20);
const FIRST_WAIT: Duration = Duration::from_secs(10);
const LONGEST_WAIT: Duration = Duration::from_secs(600);
/// Messages refused in a row without a wait. Beyond, the settings are probably wrong.
const MAX_REFUSED: u32 = 10;
/// Beyond, an alert no longer tells anything.
const TOO_OLD: u64 = DAY;

/// The channels of the settings. Without any, Veille sends no alert.
pub fn channels(settings: &Settings) -> Result<Channels> {
    let mut channels = Channels::new();
    match (&settings.alert_email, &settings.alert_smtp) {
        (Some(to), Some(server)) => {
            let from = settings.alert_from.as_deref();
            channels.push(Arc::new(Mail::new(server, to, from)?));
        }
        (None, None) => {}
        _ => bail!("VEILLE_ALERT_EMAIL and VEILLE_ALERT_SMTP: expected both or none"),
    }
    if let Some(address) = &settings.alert_webhook {
        channels.push(Arc::new(Webhook::new(address)?));
    }
    Ok(channels)
}

/// A message with several links must stay short enough for Discord.
pub const LONGEST_ADDRESS: usize = 150;

/// Where the readers of the alerts open the dashboard, without the password that this address may hold.
pub fn dashboard(settings: &Settings) -> Result<Option<String>> {
    let Some(address) = &settings.public_url else {
        return Ok(None);
    };
    let origin = web_address(address).map(|address| address.origin().ascii_serialization());
    let origin = origin.filter(|origin| origin.len() <= LONGEST_ADDRESS);
    Ok(Some(origin.context(
        "VEILLE_PUBLIC_URL: expected an address such as https://veille.example.com, of 150 characters at most",
    )?))
}

fn web_address(address: &SecretString) -> Option<Url> {
    let address = Url::parse(address.expose_secret()).ok()?;
    let is_web = matches!(address.scheme(), "https" | "http");
    is_web.then_some(address)
}

/// The words of rustls, before the expected names and those of the certificate.
const WRONG_NAME: &str = "certificate not valid for name";

/// The origin of a network failure, without the address that the errors around it mention, nor those that a
/// certificate with a wrong name lists.
fn origin(error: &(dyn Error + 'static)) -> String {
    let origin = Chain::new(error).last();
    let text = origin.map_or_else(String::new, ToString::to_string);
    if text.contains(WRONG_NAME) {
        return format!("{WRONG_NAME} of this server");
    }
    text
}

/// Sends a request. A service that does not answer with a success has not taken it.
async fn call(request: RequestBuilder) -> Result<()> {
    let response = request.send().await;
    let response = response.map_err(|error| anyhow!(origin(&error.without_url())))?;
    let status = response.status();
    let code = status.as_u16();
    // These ones are not about the message.
    if status.is_client_error() && !matches!(code, 401 | 408 | 429) {
        bail!(Refused(format!("HTTP {code}")));
    }
    ensure!(status.is_success(), "HTTP {code}");
    Ok(())
}

async fn deliver(channel: &dyn Channel, message: &Message) -> Result<()> {
    match timeout(TIMEOUT, channel.send(message)).await {
        Ok(sent) => sent,
        Err(_) => bail!("timeout"),
    }
}

/// Sends the messages of a channel, oldest first. A refused one lets the others pass, then has its turn again. Never
/// ends.
pub async fn drain(channel: Arc<dyn Channel>, outbox: Arc<dyn Outbox>, news: Arc<Notify>) {
    let (mut failures, mut refused) = (0_u32, 0_u32);
    let mut wait = FIRST_WAIT;
    // The refused messages are up to this place. Their next turn has a date from the first of them: the new ones
    // would put it off for ever.
    let mut after = Place::default();
    let mut next_turn = None;
    let mut delivered = None;
    loop {
        match send_next(&*channel, &*outbox, &mut after, &mut delivered).await {
            // A service that limits the rate of the messages still takes some of them.
            Ok(true) => (failures, refused, wait) = (0, 0, FIRST_WAIT),
            Ok(false) => match next_turn {
                None => news.notified().await,
                Some(at) => {
                    if at > Instant::now() {
                        refused = 0;
                    }
                    if timeout_at(at, news.notified()).await.is_err() {
                        (after, next_turn) = (Place::default(), None);
                        wait = longer(wait);
                    }
                }
            },
            Err(error) => {
                failures += 1;
                if failures.is_power_of_two() {
                    warn!(
                        failures,
                        channel = channel.name(),
                        "alert not sent: {error:#}"
                    );
                }
                if error.is::<Refused>() {
                    refused += 1;
                    next_turn.get_or_insert_with(|| Instant::now() + wait);
                    if refused < MAX_REFUSED {
                        continue;
                    }
                }
                sleep(wait).await;
                refused = 0;
                wait = longer(wait);
            }
        }
    }
}

fn longer(wait: Duration) -> Duration {
    (wait * 2).min(LONGEST_WAIT)
}

/// Sends the first message beyond this place, which moves to a refused one. False when none waits. `delivered`: the last
/// one that left. A full disk keeps it in the queue, and it must not leave again.
async fn send_next(
    channel: &dyn Channel,
    outbox: &dyn Outbox,
    after: &mut Place,
    delivered: &mut Option<Place>,
) -> Result<bool> {
    loop {
        let next = outbox.next_alert(channel.name(), *after).await;
        // An unreadable application must not keep the refused messages of the others from their turn.
        let Some(message) = next.inspect_err(|_| *after = Place::default())? else {
            return Ok(false);
        };
        let is_too_old = message.created_at + TOO_OLD < now();
        if is_too_old {
            warn!(channel = channel.name(), "alert too old to be sent");
        } else if *delivered != Some(message.place()) {
            deliver(channel, &message).await.inspect_err(|error| {
                if error.is::<Refused>() {
                    *after = message.place();
                }
            })?;
            *delivered = Some(message.place());
        }
        outbox.alert_sent(&message).await?;
        if !is_too_old {
            return Ok(true);
        }
    }
}

/// Sends a test message to each channel, and tells how it went. Fails when one of them does not work.
pub async fn test(channels: &[Arc<dyn Channel>], dashboard: Option<String>) -> Result<String> {
    if channels.is_empty() {
        bail!("no channel: set VEILLE_ALERT_WEBHOOK, or VEILLE_ALERT_EMAIL and VEILLE_ALERT_SMTP");
    }
    let mut body = "This channel works. Veille will send its alerts here.".to_owned();
    if let Some(dashboard) = dashboard {
        body = format!("{body}\n{dashboard}");
    }
    let message = Message {
        application: 0,
        id: 0,
        created_at: 0,
        subject: "test message".into(),
        body,
    };
    let mut failed = false;
    let mut lines = Vec::new();
    for channel in channels {
        let result = deliver(&**channel, &message).await;
        failed |= result.is_err();
        let result = result.map_or_else(|error| format!("failed, {error:#}"), |()| "sent".into());
        lines.push(format!("{}: {result}", channel.name()));
    }
    let lines = lines.join("\n");
    if failed {
        bail!("{lines}");
    }
    Ok(lines)
}
