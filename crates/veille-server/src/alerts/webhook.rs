//! A webhook in the format of Slack, that Mattermost and Rocket.Chat read too, and Discord when its address
//! ends with `/slack`.
use super::{Channel, Message, call, web_address};
use crate::network::public_client;
use anyhow::{Context, Result};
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
        let address = web_address(address).context(
            "VEILLE_ALERT_WEBHOOK: expected an address that starts with https:// or http://",
        )?;
        let client = public_client()?;
        Ok(Self { client, address })
    }

    async fn deliver(&self, message: &Message) -> Result<()> {
        let text = plain(&format!("Veille: {}\n{}", message.subject, message.body));
        let request = self.client.post(self.address.clone());
        call(request.json(&json!({ "text": text }))).await
    }
}

/// The message of an exception must neither ping a whole room, nor slip a misleading link into it.
/// One character for another: the length of the message is already counted.
fn plain(text: &str) -> String {
    let text = text.replace('<', "‹").replace('>', "›").replace('@', "＠");
    // The links of Markdown, that Discord and Mattermost read: with their address, or with its definition elsewhere.
    let text = text.replace("](", "]（");
    let parts = text.split_inclusive("]:");
    let parts = parts.map(|part| match part.strip_suffix("]:") {
        Some(before) if ends_with_label(before) => format!("{before}]："),
        _ => part.to_owned(),
    });
    parts.collect()
}

/// The label of a definition follows no word, unlike the code of "SQLSTATE[42S02]:". Mattermost may accept another
/// bracket inside, even without its backslash.
fn ends_with_label(text: &str) -> bool {
    let mut is_open = false;
    let mut previous = '\n';
    for character in text.chars() {
        match character {
            '[' if !previous.is_alphanumeric() => is_open = true,
            ']' if previous != '\\' => is_open = false,
            _ => {}
        }
        previous = character;
    }
    is_open
}

impl Channel for Webhook {
    fn name(&self) -> &'static str {
        "webhook"
    }

    fn send<'a>(&'a self, message: &'a Message) -> BoxFuture<'a, Result<()>> {
        self.deliver(message).boxed()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_is_never_defined_and_an_error_stays_as_it_is() {
        let error = "[Shop] SQLSTATE[42S02]: Base table: items[0]: [a] b";
        assert_eq!(plain(error), error);
        for definition in [
            "[a]: https://a.test",
            "x\n [a]: https://a.test",
            "- [a]: https://a.test",
            "[SQL\\[1\\]]: https://a.test",
            "[b a[1]: https://a.test",
            "SQLSTATE[1]:\n[a\\[b]: https://a.test",
        ] {
            assert!(!plain(definition).contains("]: "), "{definition}");
        }
    }
}
