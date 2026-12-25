//! An application whose messages never leave it.
#![cfg(test)]

mod support;

use laravel::{Application, config::Env, testing::MakesHttpRequests};
use std::os::unix::net::UnixListener;
use support::Received;
use veille::laravel::VeilleServiceProvider;
use veille_protocol::{Frame, Kind, MASKED_MESSAGE};

#[tokio::test(flavor = "multi_thread")]
async fn no_line_of_the_log_leaves_with_an_error() {
    let folder = tempfile::tempdir().unwrap();
    let socket = folder.path().join("events.sock");
    let received = Received::default();
    received.listen(UnixListener::bind(&socket).unwrap());
    let env = [
        ("APP_ENV", "local"),
        ("CACHE_STORE", "memory"),
        ("VEILLE_MASK_MESSAGES", "true"),
        ("VEILLE_SOCKET", socket.to_str().unwrap()),
    ];
    let app = Application::configure()
        .replace_env(env.into_iter().collect::<Env>())
        .with_providers(|providers| {
            providers.add(VeilleServiceProvider::new());
        })
        .with_routing(|routing, _| {
            routing.api(|route: &mut laravel::routing::Router| {
                route.get("/orders", async || {
                    tracing::info!("A customer called Martin");
                    tracing::error!("Refused to Martin");
                    Err::<&str, laravel::Error>(std::io::Error::other("no stock").into())
                });
                route.get("/last", async || "shown");
            });
        })
        .create();
    let _logs = app.init_logging().unwrap();
    app.get("/api/orders").await.assert_status(500);
    app.get("/api/last").await.assert_ok();
    // What Veille receives comes in order.
    received.event(|event| event.label == "GET /api/last");
    let error = received.event(|event| event.label == "GET /api/orders");
    assert_eq!(error.message, MASKED_MESSAGE);
    let frames = received.0.0.lock().unwrap();
    let is_line = |frame: &Frame| matches!(frame, Frame::Event(event) if event.kind == Kind::Log);
    assert!(!frames.iter().any(is_line), "{frames:?}");
}
