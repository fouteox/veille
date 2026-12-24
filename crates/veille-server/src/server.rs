//! Veille itself: receives the events, stores them and serves the dashboard.
use crate::{
    agent_socket::{self, AgentSocket},
    alerts::{self, Channels, Heartbeat},
    certificate,
    cli::Settings,
    credentials,
    http::{self, address},
    ingest::{Counters, Intake, LocalAgents},
    kubernetes,
    network::direct_client,
    secret_file::random_id,
    shutdown::{DRAIN, Requests},
    storage::Applications,
};
use anyhow::{Context, Result, bail};
use std::{pin::pin, sync::Arc, time::Duration};
use tokio::{
    sync::{Notify, watch},
    time::{sleep, timeout},
};
use tracing::{error, warn};

const REFRESH_INTERVAL: Duration = Duration::from_secs(30);
/// How late an issue is on the screen, against one more read and one more write each time.
const TRACK_INTERVAL: Duration = Duration::from_secs(10);

/// Veille runs, and its dashboard answers. Its socket first: it alone can open it, while its port,
/// once free, may have been taken by another program.
pub async fn check(settings: &Settings) -> Result<()> {
    let socket = &settings.socket;
    agent_socket::check(socket).with_context(|| socket.display().to_string())?;
    let address = address::current(settings).context("the address of the dashboard is unknown")?;
    // Without the password, "401" is the expected answer: it proves that the program runs its tasks.
    let request = direct_client()
        .tls_certs_only([])
        .build()?
        .head(format!("http://{address}/"));
    request.send().await?;
    Ok(())
}

pub async fn run(settings: Settings, socket: AgentSocket, mut stop: Requests) -> Result<()> {
    credentials::prepare()?;
    certificate::prepare()?;
    // Even without any relay or assistant, a wrong key is said at the start.
    let access = credentials::relay_access(&settings)?;
    credentials::assistant_key(settings.assistant_key.as_ref())?;
    if let Some(secret) = settings.relay_secret.clone() {
        tokio::spawn(kubernetes::share_access(secret, access));
    }
    let channels = alerts::channels(&settings)?;
    let dashboard = alerts::dashboard(&settings)?;
    let heartbeat = Heartbeat::new(&settings)?;
    let applications = Arc::new(Applications::open(".".into(), settings.retention_days)?);
    tokio::spawn(refresh(applications.clone()));
    let (intake, writer) = Intake::with_writer(applications.clone(), random_id()?);
    let mut writer = tokio::spawn(writer);
    let intake = Arc::new(intake);
    let rounds = watch::Sender::default();
    if let Some(heartbeat) = heartbeat {
        tokio::spawn(heartbeat.follow(rounds.subscribe()));
    }
    tokio::spawn(track(
        applications.clone(),
        channels,
        dashboard,
        intake.counters.subscribe(),
        rounds,
    ));
    let agents = LocalAgents::new(&intake)?;
    let (stopping, stopped) = watch::channel(());
    let mut agents = pin!(socket.read(&agents, stopped));
    tokio::select! {
        result = http::serve(&settings, applications, intake.clone()) => return result,
        result = &mut agents => return Ok(result?),
        // Without it, the server would answer 503 for ever and look healthy. Launched again, it recovers.
        _ = &mut writer => bail!("the writer stopped"),
        () = stop.next() => {}
    }
    drop(stopping);
    finish(&intake, async { Ok(agents.await?) }).await
}

/// Writes what the agents have handed over and what is admitted, without admitting anything else. The relays
/// keep the rest and will send it again.
async fn finish(intake: &Intake, agents: impl Future<Output = Result<()>>) -> Result<()> {
    let written = async {
        agents.await?;
        intake.emptied().await;
        Ok(())
    };
    timeout(DRAIN, written).await.unwrap_or_else(|_| {
        warn!("stopped before writing everything");
        Ok(())
    })
}

async fn refresh(applications: Arc<Applications>) {
    loop {
        for storage in applications.all() {
            if let Err(error) = storage.refresh().await {
                error!("the hours were not computed: {error:#}");
            }
        }
        sleep(REFRESH_INTERVAL).await;
    }
}

/// Keeps the list of issues up to date, and prepares the alerts when a channel is given. `rounds` only hears of those
/// where Veille reads and writes all that it should.
async fn track(
    applications: Arc<Applications>,
    channels: Channels,
    dashboard: Option<String>,
    counters: watch::Receiver<Counters>,
    rounds: watch::Sender<()>,
) {
    let names = channels.iter().map(|channel| channel.name());
    let names = names.collect::<Vec<_>>();
    let mut news = Vec::new();
    for channel in channels {
        let waiting = Arc::new(Notify::new());
        tokio::spawn(alerts::drain(
            channel,
            applications.clone(),
            waiting.clone(),
        ));
        news.push(waiting);
    }
    loop {
        let followed = applications.all();
        let mut works = !counters.borrow().is_failing;
        for storage in &followed {
            if let Err(error) = storage.track_issues().await {
                works = false;
                error!("the issues were not updated: {error:#}");
            }
            if names.is_empty() {
                continue;
            }
            match storage
                .write_alerts(names.clone(), followed.len() > 1, dashboard.clone())
                .await
            {
                Ok(true) => news.iter().for_each(|news| news.notify_one()),
                Ok(false) => {}
                Err(error) => {
                    works = false;
                    error!("the alerts were not written: {error:#}");
                }
            }
        }
        if works {
            rounds.send_replace(());
        }
        sleep(TRACK_INTERVAL).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        ingest::{
            Unavailable,
            testing::{FragileStore, numbered, start},
        },
        protocol::{Envelope, Loss},
    };
    use std::fs;
    use tokio::time::Instant;

    #[tokio::test]
    async fn an_expired_day_leaves_while_veille_runs() {
        let folder = tempfile::tempdir().unwrap();
        let applications = Applications::open(folder.path().into(), 1).unwrap();
        let expired = folder.path().join("days/1.db");
        fs::write(&expired, "").unwrap();
        let removed = async {
            while expired.exists() {
                sleep(Duration::from_millis(10)).await;
            }
        };
        tokio::select! {
            () = refresh(Arc::new(applications)) => panic!("the refresh stopped"),
            () = removed => {}
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_round_only_counts_when_veille_reads_and_writes() {
        let folder = tempfile::tempdir().unwrap();
        let applications = Applications::open(folder.path().into(), 1).unwrap();
        let (counters, writes) = watch::channel(Counters::default());
        let (rounds, mut done) = watch::channel(());
        tokio::spawn(track(
            Arc::new(applications),
            Channels::new(),
            None,
            writes,
            rounds,
        ));
        let mut works = async || {
            // The round under way may have begun before the change.
            sleep(TRACK_INTERVAL * 2).await;
            done.mark_unchanged();
            timeout(TRACK_INTERVAL * 2, done.changed()).await.is_ok()
        };
        assert!(works().await);
        counters.send_modify(|totals| totals.is_failing = true);
        assert!(!works().await);
        counters.send_modify(|totals| totals.is_failing = false);
        assert!(works().await);
        fs::write(folder.path().join("veille.db"), "damaged").unwrap();
        assert!(!works().await);
    }

    #[tokio::test(start_paused = true)]
    async fn stopping_writes_what_is_admitted_within_a_limit() {
        let batch = || numbered(41, vec![(Loss::Agent, 7)]);
        let only_losses = || Envelope {
            shares: vec![],
            ..batch()
        };
        for (outage, batch, written) in [(0, batch(), 1), (0, only_losses(), 1), (60, batch(), 0)] {
            let store = FragileStore::frozen(Duration::from_secs(outage));
            let intake = start(&store);
            intake.recognize(3).await.unwrap();
            intake.admit(batch).unwrap();
            let start = Instant::now();
            finish(&intake, async { Ok(()) }).await.unwrap();
            assert!(start.elapsed() <= DRAIN + Duration::from_millis(1));
            assert_eq!(store.written.lock().unwrap().len(), written);
            if written > 0 {
                assert_eq!(intake.admit(numbered(42, vec![])), Err(Unavailable));
            }
        }
    }
}
