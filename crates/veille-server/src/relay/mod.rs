//! Next to an application on another machine: keeps its events until the server has stored them.
mod delivery;
mod outbox;
mod requests;
mod target;

use crate::{
    agent_socket::{AgentSocket, Gather},
    cli::Settings,
    protocol::{Batch, CLIENT_TIMEOUT, INGEST_HEADER_TIMEOUT, Push},
    secret_file::random_id,
    shutdown::{self, DRAIN},
};
use anyhow::Result;
use delivery::deliver;
use outbox::Outbox;
use requests::Requests;
use std::{pin::pin, sync::Arc, time::Duration};
use target::Target;
use tokio::{sync::watch, time::timeout};
use tracing::{info, warn};

impl Gather for Batch {
    fn push(&mut self, application: &Arc<str>, frame: &[u8]) -> Push {
        self.push(application, frame)
    }
    fn is_empty(&self) -> bool {
        self.is_empty()
    }
}

pub async fn run(
    settings: Settings,
    socket: AgentSocket,
    mut stop: shutdown::Requests,
) -> Result<()> {
    let target = Target::from_settings(&settings)?;
    // The server may already wait for the next headers while its answer travels: one more second of margin.
    let reuse = INGEST_HEADER_TIMEOUT.saturating_sub(CLIENT_TIMEOUT + Duration::from_secs(1));
    let client = target.client().pool_idle_timeout(reuse).build()?;
    // A new identity at each start, then growing sequence numbers.
    let sender = random_id()?;
    let requests = Requests::new(&client, &target.endpoint, &target.key, sender)?;
    let server = target.address.clone();
    drop((target, settings));
    let outbox = Outbox::new(sender);
    let leftovers = socket.leftovers()?;
    let (stopping, stopped) = watch::channel(());
    let mut agents = pin!(socket.read(&outbox, stopped));
    let mut delivery = pin!(deliver(&client, &requests, &outbox, &server));
    info!("the relay is ready");
    tokio::select! {
        result = &mut agents => return Ok(result?),
        result = &mut delivery => return result,
        () = stop.next() => {}
    }
    drop(stopping);
    let last = async {
        tokio::select! {
            result = delivery => result,
            result = async { agents.await?; outbox.emptied().await; Ok(()) } => result,
        }
    };
    let Ok(sent) = timeout(DRAIN, last).await else {
        let events = outbox.unsent();
        warn!(events, "stopped before sending everything");
        return Ok(leftovers.leave(events)?);
    };
    sent
}
