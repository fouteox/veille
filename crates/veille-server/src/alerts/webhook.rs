//! A webhook in the format of Slack, that Mattermost and Rocket.Chat read too, and Discord when its address
//! ends with `/slack`.
use super::{Channel, Message, origin, web_address};
use crate::network::public_client;
use anyhow::{Context, Result, anyhow, ensure};
use futures_util::{FutureExt, future::BoxFuture};
use reqwest::{Client, Url};
use secrecy::SecretString;
use serde_json::json;

pub struct Webhook {
    client: Client,
    address: Url,
}

impl Webhook {
    pub fn new(address: &SecretString) -> Result<Self> {
        // The address is as good as a password: it appears in no error.
        let address =
            web_address(address).context("VEILLE_ALERT_WEBHOOK: expected an https address")?;
        let client = public_client()?;
        Ok(Self { client, address })
    }

    async fn deliver(&self, message: &Message) -> Result<()> {
        let text = plain(&format!("Veille: {}\n{}", message.subject, message.body));
        let request = self.client.post(self.address.clone());
        let response = request.json(&json!({ "text": text })).send().await;
        let response = response.map_err(|error| anyhow!(origin(&error.without_url())))?;
        let status = response.status();
        ensure!(status.is_success(), "HTTP {}", status.as_u16());
        Ok(())
    }
}

/// The message of an exception must neither ping a whole room, nor slip a misleading link into it.
/// One character for another: the length of the message is already counted.
fn plain(text: &str) -> String {
    let text = text.replace('<', "‹").replace('>', "›").replace('@', "＠");
    // A link in Markdown, that Discord and Mattermost read.
    text.replace("](", "]（")
}

impl Channel for Webhook {
    fn name(&self) -> &'static str {
        "webhook"
    }

    fn send<'a>(&'a self, message: &'a Message) -> BoxFuture<'a, Result<()>> {
        self.deliver(message).boxed()
    }
}
