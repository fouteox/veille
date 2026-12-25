//! What an application does at its worst, with a Veille that listens.
#![cfg(test)]

mod support;

use laravel::{Application, config::Env, foundation::LogGuard, http::client};
use std::{
    fmt,
    io::{Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    os::unix::net::UnixListener,
    sync::LazyLock,
    thread,
    time::Duration,
};
use support::Received;
use tokio::runtime::Runtime;
use veille::laravel::VeilleServiceProvider;
use veille_protocol::Kind;

/// Its text logs.
struct Talkative;

impl fmt::Display for Talkative {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        tracing::error!("the text is being written");
        f.write_str("/orders")
    }
}

/// Its end logs, like that of a guard that nobody released.
#[derive(Debug)]
struct Reservation(usize);

impl fmt::Display for Reservation {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "the reservation {} is refused", "x".repeat(self.0))
    }
}

impl std::error::Error for Reservation {}

impl Drop for Reservation {
    fn drop(&mut self) {
        tracing::error!("a reservation was never released");
    }
}

/// An error of the application, with its cause.
#[derive(Debug)]
struct NotPaid(client::Error);

impl fmt::Display for NotPaid {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("not paid")
    }
}

impl std::error::Error for NotPaid {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.0)
    }
}

impl Drop for NotPaid {
    fn drop(&mut self) {
        tracing::error!("the order was never paid");
    }
}

struct Harness {
    address: SocketAddr,
    received: Received,
    _runtime: Runtime,
    _logs: LogGuard,
    _services: client::HttpFake,
    _folder: tempfile::TempDir,
}

static HARNESS: LazyLock<Harness> = LazyLock::new(|| {
    let folder = tempfile::tempdir().unwrap();
    let socket = folder.path().join("events.sock");
    let received = Received::default();
    received.listen(UnixListener::bind(&socket).unwrap());
    let env = [
        ("APP_ENV", "local"),
        ("CACHE_STORE", "memory"),
        ("LOG_LEVEL", "error"),
        // Lines of nine megabytes, which stop a runner of GitHub.
        ("LOG_STDERR_LEVEL", "off"),
        ("VEILLE_SOCKET", socket.to_str().unwrap()),
    ];
    let app = Application::configure()
        .replace_env(env.into_iter().collect::<Env>())
        .with_providers(|providers| {
            providers.add(VeilleServiceProvider::new());
        })
        .with_routing(|routing, _| {
            routing.api(|route: &mut laravel::routing::Router| {
                route.get("/own-span", async || {
                    let span = tracing::info_span!("import", route = tracing::field::Empty);
                    let _entered = span.enter();
                    span.record("route", tracing::field::display(Talkative));
                    "shown"
                });
                route.get("/many-errors", async || {
                    for _ in 0..12 {
                        laravel::report(Reservation(1));
                    }
                    "shown"
                });
                // Its text alone is larger than the queue.
                route.get("/huge-error", async || {
                    laravel::report(Reservation(9 << 20));
                    "shown"
                });
                route.get("/huge-log", async || {
                    tracing::error!("the reservation {}", "x".repeat(9 << 20));
                    "shown"
                });
                // Refused by the queue, which drops the errors.
                route.get("/huge-answer", async || {
                    let request = client::get("https://api.test").ensure_successful();
                    laravel::report(NotPaid(request.await.unwrap_err()));
                    "shown"
                });
            });
        })
        .create();
    let logs = app.init_logging().unwrap();
    let runtime = Runtime::new().unwrap();
    // The tests of Laravel keep the errors of a request until its response.
    let address = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let answer = client::response().status(500).body("a".repeat(9 << 20));
    let services = app.scope(async || client::fake().with("api.test/*", answer));
    let services = runtime.block_on(services);
    runtime.spawn(app.serve(address));
    while TcpStream::connect(address).is_err() {
        thread::sleep(Duration::from_millis(10));
    }
    Harness {
        _logs: logs,
        _services: services,
        address,
        received,
        _runtime: runtime,
        _folder: folder,
    }
});

/// The first line of the answer, which must not wait for itself forever.
fn get(path: &str) -> String {
    let mut stream = TcpStream::connect(HARNESS.address).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(20)))
        .unwrap();
    write!(
        stream,
        "GET {path} HTTP/1.1\r\nhost: localhost\r\nconnection: close\r\n\r\n"
    )
    .unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).expect("an answer");
    answer.lines().next().unwrap_or_default().to_owned()
}

#[test]
fn a_field_of_the_application_may_log_while_it_is_written() {
    assert_eq!(get("/api/own-span"), "HTTP/1.1 200 OK");
    let request = HARNESS
        .received
        .event(|event| event.kind == Kind::Request && event.label == "GET /api/own-span");
    assert_eq!(request.message, "the text is being written");
}

#[test]
fn an_error_may_log_when_it_is_dropped() {
    for path in ["/api/many-errors", "/api/huge-answer"] {
        assert_eq!(get(path), "HTTP/1.1 200 OK", "{path}");
    }
}

#[test]
fn an_error_with_a_huge_text_is_recorded() {
    for path in ["/api/huge-error", "/api/huge-log"] {
        assert_eq!(get(path), "HTTP/1.1 200 OK");
        let request = HARNESS.received.event(|event| {
            event.kind == Kind::Request && event.label.strip_prefix("GET ") == Some(path)
        });
        // Nothing tells what its endless word was.
        assert_eq!(request.message, "the reservation", "{path}");
    }
}
