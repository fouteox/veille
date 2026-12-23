//! A webhook in the format of Slack, that Mattermost and Rocket.Chat read too, and Discord when its address
//! ends with `/slack`.
use super::{Channel, Message, origin};
use crate::network;
use anyhow::{Context, Result, anyhow, ensure};
use futures_util::{FutureExt, future::BoxFuture};
use reqwest::{Client, Url, redirect::Policy};
use rustls::{ClientConfig, RootCertStore};
use secrecy::{ExposeSecret, SecretString};
use serde_json::json;

pub struct Webhook {
    client: Client,
    address: Url,
}

impl Webhook {
    pub fn new(address: &SecretString) -> Result<Self> {
        // The address is as good as a password: it appears in no error.
        let address = Url::parse(address.expose_secret())
            .ok()
            .filter(|url| matches!(url.scheme(), "https" | "http") && url.has_host())
            .context("VEILLE_ALERT_WEBHOOK: expected an https address")?;
        // The public authorities, in the program: the container image holds none.
        let public = webpki_roots::TLS_SERVER_ROOTS.iter().cloned();
        let tls = ClientConfig::builder_with_provider(network::tls_provider())
            .with_safe_default_protocol_versions()?
            .with_root_certificates(RootCertStore::from_iter(public))
            .with_no_client_auth();
        let client = Client::builder()
            .no_proxy()
            .redirect(Policy::none())
            .tls_backend_preconfigured(tls);
        Ok(Self {
            client: client.build()?,
            address,
        })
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
