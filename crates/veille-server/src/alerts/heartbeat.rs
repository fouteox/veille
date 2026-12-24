//! The sign of life of Veille, sent to a service outside of its machine. That service tells when it stops.
use super::{TIMEOUT, origin, web_address};
use crate::{cli::Settings, network::public_client};
use anyhow::{Context, Result, anyhow, ensure};
use reqwest::{Client, Url};
use std::time::Duration;
use tokio::{sync::watch, time::sleep};
use tracing::warn;

/// With the wait for the next round of work, about one a minute.
const INTERVAL: Duration = Duration::from_secs(50);

pub struct Heartbeat {
    client: Client,
    address: Url,
}

impl Heartbeat {
    pub fn new(settings: &Settings) -> Result<Option<Self>> {
        let Some(address) = &settings.heartbeat_url else {
            return Ok(None);
        };
        // As good as a password, like that of the webhook: it appears in no error.
        let address = web_address(address).context(
            "VEILLE_HEARTBEAT_URL: expected an https address, given by a monitoring service",
        )?;
        let client = public_client()?;
        Ok(Some(Self { client, address }))
    }

    /// Each signal answers for a round of work done since the previous one. `rounds` changes at the end of each.
    pub async fn follow(self, mut rounds: watch::Receiver<()>) {
        let mut failures = 0_u32;
        while rounds.changed().await.is_ok() {
            match self.beat().await {
                Ok(()) => failures = 0,
                Err(error) => {
                    failures += 1;
                    if failures.is_power_of_two() {
                        warn!(failures, "heartbeat not sent: {error:#}");
                    }
                }
            }
            sleep(INTERVAL).await;
            rounds.mark_unchanged();
        }
    }

    pub(super) async fn beat(&self) -> Result<()> {
        // Every service accepts this method.
        let request = self.client.get(self.address.clone()).timeout(TIMEOUT);
        let response = request.send().await;
        let response = response.map_err(|error| anyhow!(origin(&error.without_url())))?;
        let status = response.status();
        ensure!(status.is_success(), "HTTP {}", status.as_u16());
        Ok(())
    }
}
