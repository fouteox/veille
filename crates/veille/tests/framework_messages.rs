//! What Laravel copies in its errors stays in the application.
//!
//! These copies have no quotes around them: only the words of Laravel tell them. They may change with each version, and
//! the copies would then leave the application.
#![cfg(test)]

mod support;

use laravel::{
    Application,
    config::{Config, Env, database::ConnectionConfig},
    db,
    http::client,
    process,
    testing::MakesHttpRequests,
};
use std::os::unix::net::UnixListener;
use support::Received;
use veille::laravel::VeilleServiceProvider;

fn routes(route: &mut laravel::routing::Router) {
    route.get("/refused", async || {
        client::get("https://refused.test")
            .ensure_successful()
            .await?;
        Ok::<_, laravel::Error>("shown")
    });
    route.get("/unreadable", async || {
        client::get("https://unreadable.test")
            .await?
            .json::<u64>()?;
        Ok::<_, laravel::Error>("shown")
    });
    route.get("/process", async || {
        let script = "echo Martin left; echo Martin is away >&2; exit 3";
        process::run(["sh", "-c", script])
            .await?
            .ensure_successful()?;
        Ok::<_, laravel::Error>("shown")
    });
    route.get("/query", async || {
        db::query!("insert into missing values ('x', Martin)")
            .insert()
            .await?;
        Ok::<_, laravel::Error>("shown")
    });
}

#[tokio::test(flavor = "multi_thread")]
async fn what_laravel_copies_in_its_errors_stays_in_the_application() {
    let folder = tempfile::tempdir().unwrap();
    let socket = folder.path().join("events.sock");
    let received = Received::default();
    received.listen(UnixListener::bind(&socket).unwrap());
    let env = [
        ("APP_ENV", "local"),
        ("CACHE_STORE", "memory"),
        ("VEILLE_SOCKET", socket.to_str().unwrap()),
    ];
    let app = Application::configure()
        .replace_env(env.into_iter().collect::<Env>())
        .with_config(|config: &mut Config, _| {
            config.database.default = "sqlite".to_owned();
            let connection = ConnectionConfig::new("sqlite::memory:");
            config.database.add_connection("sqlite", connection);
        })
        .with_providers(|providers| {
            providers.add(VeilleServiceProvider::new());
        })
        .with_routing(|routing, _| {
            routing.api(routes);
        })
        .create();
    let _logs = app.init_logging().unwrap();
    let refusal = client::response().status(422).body("Martin has no account");
    let _services = app
        .scope(async || {
            client::fake()
                .with("refused.test*", refusal)
                .with("unreadable.test*", "Martin has no account")
        })
        .await;
    for (path, words) in [
        ("refused", "returned 422"),
        ("unreadable", "its body starts"),
        ("process", "exit code 3"),
        ("query", "no such table"),
    ] {
        app.get(format!("/api/{path}")).await.assert_status(500);
        let error = received.event(|event| event.label == format!("GET /api/{path}"));
        assert!(error.message.contains(words), "{}", error.message);
        assert!(!error.message.contains("Martin"), "{}", error.message);
    }
}
