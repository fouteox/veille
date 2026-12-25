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
use std::{error::Error, sync::Arc, time::Duration};
use tokio::{
    sync::Notify,
    time::{sleep, timeout},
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

/// Its error ends in the log: no address, no password, no answer of the server.
pub trait Channel: Send + Sync {
    fn name(&self) -> &'static str;
    fn send<'a>(&'a self, message: &'a Message) -> BoxFuture<'a, Result<()>>;
}

pub type Channels = Vec<Arc<dyn Channel>>;

/// The waiting messages, kept until their delivery.
pub trait Outbox: Send + Sync {
    /// The oldest one for this channel.
    fn next_alert(&self, channel: &'static str) -> BoxFuture<'_, Result<Option<Message>>>;
    fn alert_sent<'a>(&'a self, message: &'a Message) -> BoxFuture<'a, Result<()>>;
}

const TIMEOUT: Duration = Duration::from_secs(20);
const FIRST_WAIT: Duration = Duration::from_secs(10);
const LONGEST_WAIT: Duration = Duration::from_secs(600);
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
    ensure!(status.is_success(), "HTTP {}", status.as_u16());
    Ok(())
}

async fn deliver(channel: &dyn Channel, message: &Message) -> Result<()> {
    match timeout(TIMEOUT, channel.send(message)).await {
        Ok(sent) => sent,
        Err(_) => bail!("timeout"),
    }
}

/// Sends the messages of a channel, oldest first. Never ends.
pub async fn drain(channel: Arc<dyn Channel>, outbox: Arc<dyn Outbox>, news: Arc<Notify>) {
    let mut failures = 0_u32;
    let mut wait = FIRST_WAIT;
    loop {
        match send_next(&*channel, &*outbox).await {
            // A service that limits the rate of the messages still takes some of them.
            Ok(true) => (failures, wait) = (0, FIRST_WAIT),
            Ok(false) => news.notified().await,
            Err(error) => {
                failures += 1;
                if failures.is_power_of_two() {
                    warn!(
                        failures,
                        channel = channel.name(),
                        "alert not sent: {error:#}"
                    );
                }
                sleep(wait).await;
                wait = (wait * 2).min(LONGEST_WAIT);
            }
        }
    }
}

/// False when no message waits.
async fn send_next(channel: &dyn Channel, outbox: &dyn Outbox) -> Result<bool> {
    let Some(message) = outbox.next_alert(channel.name()).await? else {
        return Ok(false);
    };
    if message.created_at + TOO_OLD < now() {
        warn!(channel = channel.name(), "alert too old to be sent");
    } else {
        deliver(channel, &message).await?;
    }
    outbox.alert_sent(&message).await?;
    Ok(true)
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
