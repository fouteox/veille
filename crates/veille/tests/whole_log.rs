//! An application that sends every line of its log.
#![cfg(test)]
#![expect(
    clippy::unused_async,
    clippy::unused_async_trait_impl,
    reason = "Laravel awaits what an application gives it"
)]

mod support;

use laravel::{
    Application,
    config::{Config, Env, database::ConnectionConfig, queue::FailedJobs},
    db,
    queue::{Queueable, job},
    testing::{MakesConsoleRequests, MakesHttpRequests},
};
use std::{os::unix::net::UnixListener, path::Path, time::Duration};
use support::Received;
use veille::laravel::VeilleServiceProvider;
use veille_protocol::{Event, Frame, Kind, flag, level};

mod tables {
    laravel::queue::tables!();
}

/// Runs in the background, after the request that dispatches it.
#[derive(Queueable)]
struct SendInvoice;

#[job]
impl SendInvoice {
    async fn handle(self) -> laravel::Result<()> {
        tracing::info!(order = 7, "Invoice sent");
        Ok(())
    }
}

/// Fails the first time.
#[derive(Queueable)]
struct ChargeCard;

#[job(tries = 2)]
impl ChargeCard {
    async fn handle(self) -> laravel::Result<()> {
        Err(std::io::Error::other("no answer").into())
    }
}

struct Customer;

/// Expects that it can always write, as some code does.
struct Basket;

impl std::fmt::Debug for Basket {
    fn fmt(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
        for _ in 0..100 {
            formatter.write_str("article").unwrap();
        }
        Ok(())
    }
}

impl std::fmt::Debug for Customer {
    fn fmt(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
        formatter.write_str("Smith")
    }
}

fn routes(route: &mut laravel::routing::Router) {
    route.get("/orders", async || {
        tracing::debug!("Not written to the log");
        tracing::info!(id = 7, total = 40.040_04, paid = true, customer = "Smith", reference = "ORD-290255", "Order {} paid by {}", 290_255, "ada@example.test");
        let refused = std::io::Error::other("refused for 'Smith'");
        tracing::warn!(error = %refused, user.id = 5, user.password = 1234, by = ?Customer, note = "Smith ".repeat(1000), basket = ?Basket, log.lines = 3, "Late");
        tracing::info!(target: "laravel::request", "/api/orders HTTP");
        tracing::info!(" ");
        "shown"
    });
    route.get("/refused", async || {
        tracing::info!("First");
        tracing::info!(order = 7);
        tracing::error!(id = 7, "Order lost");
        tracing::error!(error = "no answer", attempt = 2);
        Err::<&str, laravel::Error>(std::io::Error::other("no stock").into())
    });
    route.get("/silent", async || {
        log::warn!("Told by another crate");
        tracing::error!(target: "silent", "Left out of the log");
        log::error!(target: "silent", "Left out of the log too");
        tracing::debug_span!("checkout").in_scope(|| {
            tracing::error!(target: "silent", "Kept by its span");
            tracing::debug!("Told by its span");
        });
        "shown"
    });
    route.get("/dispatched", async || {
        SendInvoice.dispatch().await?;
        ChargeCard.dispatch().await?;
        Ok::<_, laravel::Error>("sent")
    });
    route.get("/after", async || {
        laravel::task::background(async {
            tokio::time::sleep(Duration::from_millis(50)).await;
            tracing::info!("Once answered");
            Ok(())
        })?;
        Ok::<_, laravel::Error>("shown")
    });
    route.get("/last", async || "shown");
}

/// The level and the text of the lines of an entry.
fn lines_of(received: &Received, entry: &Event) -> Vec<(u16, String)> {
    let frames = received.0.0.lock().unwrap();
    let lines = frames.iter().filter_map(|frame| match frame {
        Frame::Event(event) if event.kind == Kind::Line && event.entry_id == entry.entry_id => {
            assert_eq!(event.trace_id, entry.trace_id);
            assert_eq!(
                (event.sample_percent, event.flags),
                (100, flag::KEPT | flag::DETAIL)
            );
            Some((event.status, event.label.clone()))
        }
        _ => None,
    });
    lines.collect()
}

#[track_caller]
fn assert_lines(received: &Received, entry: &Event, expected: &[(u16, &str)]) {
    let lines = lines_of(received, entry);
    let lines = lines.iter().map(|(level, text)| (*level, text.as_str()));
    assert_eq!(lines.collect::<Vec<_>>(), expected);
}

fn application(socket: &Path, database: String) -> Application {
    let env = [
        ("APP_ENV", "local"),
        ("CACHE_STORE", "memory"),
        // One channel is enough to write a line.
        ("LOG_CHANNEL", "stderr,stdout"),
        ("LOG_LEVEL", "info,silent=off,[checkout]=debug"),
        ("LOG_STDOUT_LEVEL", "off"),
        ("QUEUE_CONNECTION", "database"),
        ("VEILLE_LOGS", "true"),
        // The lines do not depend on it.
        ("VEILLE_SAMPLE_PERCENT", "0"),
        ("VEILLE_SOCKET", socket.to_str().unwrap()),
    ];
    Application::configure()
        .replace_env(env.into_iter().collect::<Env>())
        .with_config(move |config: &mut Config, _| {
            config.database.default = "sqlite".to_owned();
            let connection = ConnectionConfig::new(format!("sqlite:{database}?mode=rwc"));
            config.database.add_connection("sqlite", connection);
            config.queue.failed = FailedJobs::Discard;
        })
        .with_providers(|providers| {
            providers.add(VeilleServiceProvider::new());
        })
        .with_routing(|routing, _| {
            routing.api(routes);
        })
        .create()
}

#[tokio::test(flavor = "multi_thread")]
async fn every_line_is_sent_with_its_fields() {
    let folder = tempfile::tempdir().unwrap();
    let socket = folder.path().join("events.sock");
    let database = folder.path().join("database.sqlite").display().to_string();
    let received = Received::default();
    received.listen(UnixListener::bind(&socket).unwrap());
    let app = application(&socket, database);
    let _logs = app.init_logging().unwrap();
    app.scope(async || db::transaction(async |tx| tables::migrate(tx).await).await)
        .await
        .unwrap();
    tracing::info!("Outside any entry");
    app.scope(async || laravel::report(std::io::Error::other("reported outside")))
        .await;
    app.get("/api/orders").await.assert_ok();
    app.get("/api/refused").await.assert_status(500);
    app.get("/api/silent").await.assert_ok();
    app.get("/api/after").await.assert_ok();
    app.get("/api/dispatched").await.assert_ok();
    app.command("queue:work --stop-when-empty")
        .await
        .assert_successful();
    let request = |label: &str| received.event(|event| event.label == label);
    let line =
        |label: &str| received.event(|event| event.kind == Kind::Line && event.label == label);

    let outside = line("Outside any entry");
    assert_eq!(line("reported outside").status, level::ERROR);

    let orders = request("GET /api/orders");
    assert_ne!(outside.trace_id, orders.trace_id);
    line("Invoice sent order=7");
    assert_lines(
        &received,
        &orders,
        &[
            (
                level::INFO,
                "Order 290255 paid by [email] id=7 total=40.04 paid=true customer=? reference=ORD-290255",
            ),
            (
                level::WARNING,
                "Late: refused for ? user.id=5 user.password=? by=? note=? basket=? log.lines=3",
            ),
        ],
    );

    let refused = request("GET /api/refused");
    assert_lines(
        &received,
        &refused,
        &[
            (level::INFO, "First"),
            (level::INFO, "order=7"),
            (level::ERROR, "Order lost id=7"),
            (level::ERROR, "no answer attempt=2"),
            (level::ERROR, "no stock"),
        ],
    );
    // An error that the log leaves out is still an issue.
    let silent = request("GET /api/silent");
    assert_eq!(silent.exception_class, "Log::error");
    assert_lines(
        &received,
        &silent,
        &[
            (level::WARNING, "Told by another crate"),
            (level::ERROR, "Kept by its span"),
            (level::DEBUG, "Told by its span"),
        ],
    );

    // Veille knows by its time that a line comes twice.
    let before = received.event(|event| event.kind == Kind::Log && event.label == "First");
    assert_eq!(before.start_us, line("First").start_us);

    // It belongs to the request that is over, and that Veille shows.
    line("Once answered");
    assert_eq!(lines_of(&received, &request("GET /api/after")).len(), 1);

    let job =
        received.event(|event| event.kind == Kind::Job && event.label.contains("SendInvoice"));
    assert_eq!(job.trace_id, request("GET /api/dispatched").trace_id);
    assert_lines(&received, &job, &[(level::INFO, "Invoice sent order=7")]);

    // Laravel writes a warning when it will try again, then the error the last time.
    line("no answer");
    let is_charge = |event: &Event| event.kind == Kind::Job && event.label.contains("ChargeCard");
    let first = received.event(|event| is_charge(event) && event.attempt == 1);
    let lines = lines_of(&received, &first);
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].0, level::WARNING);
    let last = received.event(|event| is_charge(event) && event.attempt == 2);
    assert!(lines_of(&received, &last).contains(&(level::ERROR, "no answer".to_owned())));

    let frames = received.0.0.lock().unwrap();
    let texts = format!("{frames:?}");
    for hidden in ["Not written", "/api/orders HTTP", "Smith", "ada@"] {
        assert!(!texts.contains(hidden), "{hidden}");
    }
}
