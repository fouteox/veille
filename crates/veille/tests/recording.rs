//! A whole application, with the socket of a Veille that only listens.
#![cfg(test)]
#![expect(
    clippy::unused_async,
    clippy::unused_async_trait_impl,
    reason = "Laravel awaits what an application gives it"
)]

mod support;

use laravel::{
    Application,
    auth::{Auth, AuthConfig, Authenticatable, RememberToken, UserProvider},
    config::{Config, Env, database::ConnectionConfig, queue::FailedJobs},
    db,
    hash::PasswordHash,
    http::client,
    process,
    queue::{Attempt, Queueable, job},
    routing::Params,
    testing::{MakesConsoleRequests, MakesHttpRequests},
    workflow::{Run, workflow},
};
use std::{
    fmt,
    io::{Read, Write},
    net::TcpListener,
    os::unix::net::UnixListener,
    sync::{
        LazyLock, Mutex,
        atomic::{AtomicUsize, Ordering::Relaxed},
    },
    time::Duration,
};
use support::Received;
use tokio::runtime::Runtime;
use tracing::{Instrument, Span, level_filters::LevelFilter};
use veille::laravel::VeilleServiceProvider;
use veille_protocol::{ERROR_ONLY, Event, Frame, Kind, NO_ANSWER, flag, level};

impl Received {
    fn entry(&self, kind: Kind, label: &str) -> Event {
        self.event(|event| event.kind == kind && event.label == label)
    }

    /// What this entry did.
    fn detail(&self, entry: &Event, kind: Kind) -> Event {
        self.event(|event| {
            event.is_detail() && event.entry_id == entry.entry_id && event.kind == kind
        })
    }

    async fn has_none(&self, app: &Application, labels: &[&str]) {
        self.has_no(app, |event| labels.contains(&&*event.label))
            .await;
    }

    async fn has_no_message(&self, app: &Application, message: &str) {
        self.has_no(app, |event| event.message == message).await;
    }

    /// What Veille receives comes in order: once this error is there, what precedes it is too. The other tests, which
    /// run at the same time, have their own.
    async fn has_no(&self, app: &Application, is_unexpected: impl Fn(&Event) -> bool) {
        static CHECKS: AtomicUsize = AtomicUsize::new(0);
        let check = CHECKS.fetch_add(1, Relaxed);
        app.get(format!("/check/{check}")).await.assert_ok();
        self.event(|event| event.message == format!("check {check}"));
        let frames = self.0.0.lock().unwrap();
        let unexpected = frames
            .iter()
            .find(|frame| matches!(frame, Frame::Event(event) if is_unexpected(event)));
        assert!(unexpected.is_none(), "{unexpected:?}");
    }
}

#[derive(Clone, Authenticatable)]
struct User {
    id: u64,
    password: Option<PasswordHash>,
    remember_token: Option<RememberToken>,
}

struct Users;

impl UserProvider for Users {
    type User = User;

    async fn find(&self, id: &u64) -> laravel::Result<Option<User>> {
        Ok(Some(User {
            id: *id,
            password: None,
            remember_token: None,
        }))
    }

    async fn find_for_login(&self, _: &str) -> laravel::Result<Option<User>> {
        Ok(None)
    }

    async fn update_password(&self, _: &User, _: &PasswordHash) -> laravel::Result<()> {
        Ok(())
    }

    async fn update_remember_token(&self, _: &User, _: &str) -> laravel::Result<()> {
        Ok(())
    }
}

/// Fails at its first attempt.
#[derive(Queueable)]
struct SendInvoice;

#[job(tries = 2, backoff = [0.seconds()], queue = "invoices")]
impl SendInvoice {
    async fn handle(self, attempt: &Attempt) -> laravel::Result<()> {
        db::query!("select 7").select().await?;
        if attempt.number() == 1 {
            return Err(std::io::Error::other("no printer for 'Ada'").into());
        }
        Ok(())
    }
}

/// Asks for another attempt, which fails for good.
#[derive(Queueable)]
struct ImportOrders;

#[job(tries = 2, queue = "imports")]
impl ImportOrders {
    async fn handle(self, attempt: &Attempt) -> laravel::Result<()> {
        if attempt.number() == 1 {
            attempt.release(Duration::ZERO);
            return Ok(());
        }
        Err(std::io::Error::other("no file").into())
    }
}

/// Runs inside the request that dispatches it.
#[derive(Queueable)]
struct Resize;

#[job]
impl Resize {
    async fn handle(self) -> laravel::Result<()> {
        Err(std::io::Error::other("no image").into())
    }
}

/// Runs another job inside its own.
#[derive(Queueable)]
struct Publish;

#[job(queue = "covers")]
impl Publish {
    async fn handle(self) -> laravel::Result<()> {
        let _ = Resize.dispatch().on_connection("sync").await;
        Ok(())
    }
}

#[derive(Queueable)]
struct ImportCatalog;

#[workflow(name = "catalog:import", queue = "catalogs")]
impl ImportCatalog {
    async fn handle(self, run: &Run) -> laravel::Result<()> {
        read_catalog(run).await
    }
}

#[derive(Queueable)]
struct ExportCatalog;

#[workflow(name = "catalog:export", queue = "catalogs")]
impl ExportCatalog {
    async fn handle(self, run: &Run) -> laravel::Result<()> {
        read_catalog(run).await
    }
}

/// Fails at each of its two attempts.
async fn read_catalog(run: &Run) -> laravel::Result<()> {
    let read = async {
        db::query!("select 9").select().await?;
        tracing::info!("Reading the catalog");
        Err(std::io::Error::other("no catalog").into())
    };
    run.step("read", read)
        .tries(2)
        .backoff([Duration::ZERO])
        .await
}

#[laravel::console::command("reports:send")]
async fn send_reports(#[arg(long)] key: Option<String>) -> laravel::Result<()> {
    db::query!("select 8 where 'x' = {key}").select().await?;
    SendInvoice.dispatch().await?;
    Err(std::io::Error::other("no reader").into())
}

#[laravel::console::command("cache:warm")]
async fn warm_cache() {
    leave_in_the_background();
}

/// It keeps the span of what started it open.
fn leave_in_the_background() {
    tokio::spawn(tokio::time::sleep(Duration::from_secs(60)).instrument(Span::current()));
}

/// An error whose text needs the application, and logs.
#[derive(Debug)]
struct OutOfStock;

impl fmt::Display for OutOfStock {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        tracing::error!("the text is being written");
        write!(f, "no stock at {}", laravel::config().app.name)
    }
}

impl std::error::Error for OutOfStock {}

mod tables {
    laravel::queue::tables!();
}

mod workflow_tables {
    laravel::workflow::tables!();
}

struct Harness {
    app: Application,
    received: Received,
    runtime: Runtime,
    _logs: laravel::foundation::LogGuard,
    _services: client::HttpFake,
    _folder: tempfile::TempDir,
}

/// The logger of Laravel is installed once per process, with its application.
static HARNESS: LazyLock<Harness> = LazyLock::new(|| {
    let folder = tempfile::tempdir().unwrap();
    let socket = folder.path().join("events.sock");
    let database = folder.path().join("database.sqlite").display().to_string();
    let received = Received::default();
    received.listen(UnixListener::bind(&socket).unwrap());
    let env = [
        // While testing, Laravel sends every job to the default connection.
        ("APP_ENV", "local"),
        ("APP_NAME", "Shop"),
        ("CACHE_STORE", "memory"),
        ("LOG_LEVEL", "error"),
        // The only channel, with a level of its own.
        (
            "LOG_STDERR_LEVEL",
            "error,recording=info,laravel=warn,laravel::request=info,audit=debug",
        ),
        ("QUEUE_CONNECTION", "database"),
        ("VEILLE_RELEASE", "abc123"),
        ("VEILLE_SERVER_NAME", "web-1"),
        ("VEILLE_SOCKET", socket.to_str().unwrap()),
    ];
    let runtime = Runtime::new().unwrap();
    let app = Application::configure()
        .replace_env(env.into_iter().collect::<Env>())
        .with_config(move |config: &mut Config, _| {
            config.database.default = "sqlite".to_owned();
            let connection = ConnectionConfig::new(format!("sqlite:{database}?mode=rwc"));
            config.database.add_connection("sqlite", connection);
            let cipher = laravel::crypt::Cipher::Aes256Cbc;
            config.app.key = Some(laravel::crypt::Encrypter::generate_key(cipher));
            config.queue.failed = FailedJobs::Discard;
        })
        .with_providers(|providers| {
            providers.add(VeilleServiceProvider::new().users::<User>());
        })
        .with_services(|app| {
            app.instance(Users);
        })
        .with_auth(|auth: &mut AuthConfig, _| {
            auth.session::<Users>();
        })
        .with_commands(|commands, _| {
            commands.add::<send_reports>().add::<warm_cache>();
        })
        .with_schedule(|schedule, _| {
            schedule.command("reports:send --key=secret");
            schedule
                .call(async || Err::<(), laravel::Error>(std::io::Error::other("no disk").into()))
                .name("Backup of 'Ada'");
            schedule
                .call(async || leave_in_the_background())
                .name("Warm the cache");
            schedule
                .call(async || ())
                .name("Undecided for 'Ada'")
                .when(async || Err::<bool, laravel::Error>(std::io::Error::other("away").into()));
        })
        .with_routing(|routing, _| {
            routing.web(routes);
        })
        .create();
    let migrate = app.scope(async || {
        db::transaction(async |tx| {
            tables::migrate(tx).await?;
            workflow_tables::migrate(tx).await
        })
        .await
    });
    runtime.block_on(migrate).unwrap();
    // One for all the tests, which run at the same time: only the last fake answers.
    let services = app.scope(async || {
        client::fake()
            .with("api.test/*", 503)
            .with("beyond.test/*", 999)
            .with("unreachable.test/*", client::failed_connection())
    });
    Harness {
        _logs: app.init_logging().unwrap(),
        _services: runtime.block_on(services),
        app,
        received,
        runtime,
        _folder: folder,
    }
});

async fn stopped_import() -> &'static str {
    tracing::error!(error = "no route to 10.0.0.1", "The import stopped");
    "shown"
}

async fn start_catalogs(Params(connection): Params<String>) -> laravel::Result<&'static str> {
    ImportCatalog.start().on_connection(&*connection).await?;
    ExportCatalog.start().on_connection(connection).await?;
    Ok("started")
}

fn routes(route: &mut laravel::routing::Router) {
    route.get("/users/{user}", async || {
        for _ in 0..2 {
            db::query!("select 1 where 'secret' = 'x'").select().await?;
        }
        db::transaction(async |_| Ok(())).await?;
        client::get("https://user:password@api.test/customers/42").await?;
        Ok::<_, laravel::Error>("shown")
    });
    route.get("/check/{number}", async |Params(number): Params<usize>| {
        laravel::report(std::io::Error::other(format!("check {number}")));
        "shown"
    });
    route.get("/unreachable", async || {
        client::get("https://unreachable.test").await?;
        Ok::<_, laravel::Error>("found")
    });
    route.get("/reported", async || {
        laravel::report(std::io::Error::other("first"));
        laravel::report(std::io::Error::other("second"));
        "shown"
    });
    route.get("/broken-query", async || {
        db::query!("select * from missing").select().await?;
        Ok::<_, laravel::Error>("found")
    });
    route.get("/logged", stopped_import);
    route.get("/restock", async || {
        tracing::debug!("Not written to the log");
        tracing::info!(customer = "Ada", "Order received from ada@example.test");
        tracing::warn!(error = "timed out for 'Ada'", "Stock is low");
        laravel::task::background(async {
            // After the response, which Laravel writes to the log with the address of the page.
            tokio::time::sleep(Duration::from_millis(50)).await;
            tracing::info!("Restocking");
            Err(std::io::Error::other("the supplier is away").into())
        })?;
        tracing::debug!(target: "audit", "Stock counted");
        // Laravel warns about this name.
        Err::<&str, _>(laravel::Error::msg("no stock left").with_header("not a name", "1"))
    });
    route.get("/logged-by-the-crate-log", async || {
        log::error!("The printer stopped");
        "shown"
    });
    route.get("/out-of-stock", async || {
        tracing::error!(error = %OutOfStock, "The order stopped");
        "shown"
    });
    route.get("/sold-out", async || {
        Err::<&str, laravel::Error>(OutOfStock.into())
    });
    route.get("/beyond-the-standard", async || {
        client::get("https://beyond.test").await?;
        Ok::<_, laravel::Error>("shown")
    });
    route.get("/download", async || {
        static DOWNLOAD: Mutex<Option<client::StreamedResponse>> = Mutex::new(None);
        let started = client::get(half_an_answer()).stream().await?;
        *DOWNLOAD.lock().unwrap() = Some(started);
        Ok::<_, laravel::Error>("started")
    });
    route.get("/late", async || {
        laravel::task::background(async {
            tokio::time::sleep(Duration::from_millis(50)).await;
            for index in 0..20 {
                laravel::report(std::io::Error::other(format!("too late {index}")));
            }
            Ok(())
        })?;
        Ok::<_, laravel::Error>("shown")
    });
    route.get("/cancelled", async || {
        tokio::time::sleep(Duration::from_secs(60)).await;
    });
    route.get(
        "/login/{id}",
        async |Params(id): Params<u64>, auth: Auth<User>| {
            let user = User {
                id,
                password: None,
                remember_token: None,
            };
            auth.login(&user).await?;
            SendInvoice.dispatch().await?;
            Ok::<_, laravel::Error>("welcome")
        },
    );
    route.get("/import", async || {
        ImportOrders.dispatch().await?;
        Ok::<_, laravel::Error>("imported")
    });
    route.get("/publish", async || {
        Publish.dispatch().await?;
        Ok::<_, laravel::Error>("published")
    });
    route.get("/catalogs/{connection}", start_catalogs);
    route.get("/resize", async || {
        Resize.dispatch().on_connection("sync").await?;
        Ok::<_, laravel::Error>("resized")
    });
}

/// The address of a server that never ends its answer.
fn half_an_answer() -> String {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", server.local_addr().unwrap());
    std::thread::spawn(move || {
        let (mut client, _) = server.accept().unwrap();
        let _ = client.read(&mut [0; 1024]).unwrap();
        client
            .write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 10\r\n\r\nhalf")
            .unwrap();
        std::thread::sleep(Duration::from_secs(60));
    });
    address
}

fn run<T>(test: impl AsyncFnOnce(&Application, &Received) -> T) -> T {
    let Harness {
        app,
        received,
        runtime,
        ..
    } = &*HARNESS;
    runtime.block_on(test(app, received))
}

#[test]
fn a_request_is_recorded_with_its_queries_and_its_outgoing_requests() {
    run(async |app, received| {
        app.get("/users/42").await.assert_ok();
        let request = received.entry(Kind::Request, "GET /users/{user}");
        assert_eq!((request.status, request.flags), (200, flag::KEPT));
        assert_eq!((request.query_count, request.repeat_max), (2, 2));
        assert_eq!(request.http_count, 1);
        assert_eq!((&*request.server, &*request.release), ("web-1", "abc123"));
        let name = received.find(|frame| match frame {
            Frame::Application(name) => Some(name.clone()),
            _ => None,
        });
        assert_eq!(name, "Shop");
        let query = received.detail(&request, Kind::Query);
        assert_eq!(
            (&*query.label, query.trace_id),
            ("select ? where ? = ?", request.trace_id)
        );
        let outgoing = received.detail(&request, Kind::Http);
        assert_eq!((&*outgoing.label, outgoing.status), ("api.test", 503));
    });
}

#[test]
fn what_nobody_logs_stays_disabled() {
    run(async |_, _| assert_eq!(LevelFilter::current(), LevelFilter::DEBUG));
}

#[test]
fn a_page_that_does_not_exist_does_not_name_its_address() {
    run(async |app, received| {
        app.get("/secret").await.assert_not_found();
        let request = received.entry(Kind::Request, "HTTP (unmatched route)");
        assert_eq!((request.status, &*request.message), (404, ""));
    });
}

#[test]
fn an_outgoing_request_without_an_answer_is_a_failure() {
    run(async |app, received| {
        app.get("/unreachable").await.assert_status(500);
        let request = received.entry(Kind::Request, "GET /unreachable");
        assert_eq!(received.detail(&request, Kind::Http).status, NO_ANSWER);
    });
}

#[test]
fn an_answer_is_recorded_before_the_end_of_its_body() {
    run(async |app, received| {
        app.get("/download").await.assert_ok();
        let request = received.entry(Kind::Request, "GET /download");
        assert_eq!(received.detail(&request, Kind::Http).status, 200);
    });
}

#[test]
fn a_status_beyond_the_standard_is_a_failure() {
    run(async |app, received| {
        app.get("/beyond-the-standard").await.assert_ok();
        let request = received.entry(Kind::Request, "GET /beyond-the-standard");
        assert_eq!(received.detail(&request, Kind::Http).status, 500);
    });
}

#[test]
fn a_failed_query_is_recorded_with_its_error() {
    run(async |app, received| {
        app.get("/broken-query").await.assert_status(500);
        let request = received.entry(Kind::Request, "GET /broken-query");
        assert!(
            request.exception_class.ends_with("DatabaseError"),
            "{request:?}"
        );
        assert!(request.stack.contains("tests/recording.rs:"), "{request:?}");
        assert!(request.stack.lines().count() > 5, "{request:?}");
        let query = received.detail(&request, Kind::Query);
        assert_eq!(
            (&*query.label, query.status),
            ("select * from missing", 500)
        );
    });
}

#[test]
fn each_reported_error_is_recorded() {
    run(async |app, received| {
        app.get("/reported").await.assert_ok();
        let request = received.event(|event| event.message == "second");
        assert_eq!((request.status, &*request.label), (200, "GET /reported"));
        let other = received.event(|event| event.message == "first");
        assert_eq!(
            (other.status, other.trace_id),
            (ERROR_ONLY, request.trace_id)
        );
    });
}

#[test]
fn an_error_after_the_response_follows_its_request() {
    run(async |app, received| {
        app.get("/late").await.assert_ok();
        let late = received.event(|event| event.message == "too late 9");
        let request = received.event(|event| event.label == "GET /late" && event.status == 200);
        assert_eq!((late.status, late.trace_id), (ERROR_ONLY, request.trace_id));
        assert!(late.has(flag::COUNTED));
        // A loop must not send thousands of them.
        received.has_no_message(app, "too late 10").await;
    });
}

#[test]
fn a_logged_error_is_recorded_with_its_line_and_its_function() {
    run(async |app, received| {
        app.get("/logged").await.assert_ok();
        let request = received.entry(Kind::Request, "GET /logged");
        assert_eq!(request.exception_class, "Log::error");
        assert!(
            request
                .message
                .starts_with("The import stopped: no route to ")
        );
        assert!(!request.message.contains("10.0.0.1"));
        let calls = request.stack.lines().take(2).collect::<Vec<_>>();
        assert!(calls[0].contains("tests/recording.rs:"), "{request:?}");
        assert!(
            calls[1].ends_with(" recording::stopped_import"),
            "{request:?}"
        );
    });
}

#[test]
fn an_error_comes_with_what_the_application_logged_before() {
    run(async |app, received| {
        app.get("/restock?token=secret").await.assert_status(500);
        let late = received.event(|event| event.message == "the supplier is away");
        // Its last line: the frames of an entry are read one by one.
        received.event(|event| event.entry_id == late.entry_id && event.label == "Restocking");
        let request = received.entry(Kind::Request, "GET /restock");
        let lines = |entry: &Event| {
            let frames = received.0.0.lock().unwrap();
            let lines = frames.iter().filter_map(|frame| match frame {
                Frame::Event(line) if line.is_detail() && line.entry_id == entry.entry_id => {
                    Some((line.status, line.label.clone()))
                }
                _ => None,
            });
            lines.collect::<Vec<_>>()
        };
        let line = |level, text: &str| (level, text.to_owned());
        let before = [
            line(level::INFO, "Order received from [email]"),
            line(level::WARNING, "Stock is low: timed out for ?"),
            line(level::DEBUG, "Stock counted"),
            line(
                level::WARNING,
                "Skipped an error's header with an invalid name: InvalidHeaderName",
            ),
        ];
        assert_eq!(lines(&request), before);
        let after = [
            line(level::ERROR, "no stock left"),
            line(level::INFO, "Restocking"),
        ];
        assert_eq!(lines(&late), [&before[..], &after].concat());
    });
}

#[test]
fn an_error_of_the_crate_log_is_recorded_with_its_line() {
    run(async |app, received| {
        app.get("/logged-by-the-crate-log").await.assert_ok();
        let request = received.entry(Kind::Request, "GET /logged-by-the-crate-log");
        assert_eq!(request.message, "The printer stopped");
        let calls = request.stack.lines().take(2).collect::<Vec<_>>();
        assert!(calls[0].contains("tests/recording.rs:"), "{request:?}");
        assert!(calls[1].contains(" recording::routes"), "{request:?}");
    });
}

#[test]
fn an_error_may_need_the_application_and_log_to_write_its_text() {
    run(async |app, received| {
        app.get("/out-of-stock").await.assert_ok();
        let logged = received.entry(Kind::Request, "GET /out-of-stock");
        // The first error is the one that writing the text logged.
        assert_eq!(logged.message, "the text is being written");
        app.get("/sold-out").await.assert_status(500);
        let reported = received.entry(Kind::Request, "GET /sold-out");
        assert_eq!(reported.message, "no stock at Shop");
    });
}

#[test]
fn a_request_whose_client_left_is_still_recorded() {
    run(async |app, received| {
        let request = app.get("/cancelled").into_future();
        let _ = tokio::time::timeout(Duration::from_millis(100), request).await;
        assert_eq!(received.entry(Kind::Request, "GET /cancelled").status, 499);
    });
}

#[test]
fn a_job_belongs_to_the_trace_and_the_user_of_the_request_that_dispatched_it() {
    run(async |app, received| {
        app.get("/login/42").await.assert_ok();
        let request = received.entry(Kind::Request, "GET /login/{id}");
        assert_ne!(request.user, 0);
        app.command("queue:work --queue=invoices --stop-when-empty")
            .await
            .assert_successful();
        let attempt = |number| {
            received.event(|event| event.attempt == number && event.trace_id == request.trace_id)
        };
        let failed = attempt(1);
        assert_eq!((failed.kind, &*failed.queue), (Kind::Job, "invoices"));
        assert!(failed.label.ends_with("SendInvoice"), "{failed:?}");
        assert_eq!((failed.status, failed.user), (500, request.user));
        assert_eq!(failed.message, "no printer for ?");
        assert!(failed.has(flag::REQUEUED));
        let retried = attempt(2);
        assert_eq!((retried.status, retried.has(flag::REQUEUED)), (200, false));
        assert_eq!(received.detail(&retried, Kind::Query).label, "select ?");
        received.has_none(app, &["queue:work"]).await;
        let frames = received.0.0.lock().unwrap();
        let is_first = |frame: &&Frame| {
            matches!(frame, Frame::Event(event)
                if event.attempt == 1 && event.trace_id == request.trace_id && !event.is_detail())
        };
        assert_eq!(frames.iter().filter(is_first).count(), 1);
    });
}

#[test]
fn a_released_job_succeeds_and_its_last_failure_is_not_requeued() {
    run(async |app, received| {
        app.get("/import").await.assert_ok();
        let request = received.entry(Kind::Request, "GET /import");
        // The queries of Laravel itself are counted, but nobody can fix their repetition.
        assert_eq!((request.query_count, request.repeat_max), (1, 0));
        app.command("queue:work --queue=imports --stop-when-empty")
            .await
            .assert_successful();
        let attempt = |number| {
            let job = received
                .event(|event| event.attempt == number && event.trace_id == request.trace_id);
            (job.status, job.has(flag::REQUEUED), job.message)
        };
        assert_eq!(attempt(1), (200, true, String::new()));
        assert_eq!(attempt(2), (500, false, "no file".to_owned()));
    });
}

#[test]
fn a_job_run_by_its_request_is_an_entry_of_the_same_trace() {
    run(async |app, received| {
        app.get("/resize").await;
        let request = received.entry(Kind::Request, "GET /resize");
        let job =
            received.event(|event| event.kind == Kind::Job && event.trace_id == request.trace_id);
        assert_eq!((&*job.queue, job.status), ("", 500));
        // The request fails with it, and Laravel reports it there.
        assert_eq!((request.status, &*request.message), (500, "no image"));
    });
}

#[test]
fn a_job_run_by_another_job_is_an_entry_of_the_same_trace() {
    run(async |app, received| {
        app.get("/publish").await.assert_ok();
        let request = received.entry(Kind::Request, "GET /publish");
        app.command("queue:work --queue=covers --stop-when-empty")
            .await
            .assert_successful();
        for (job, status) in [("Publish", 200), ("Resize", 500)] {
            let job = received
                .event(|event| event.label.ends_with(job) && event.trace_id == request.trace_id);
            assert_eq!((job.kind, job.status), (Kind::Job, status));
        }
    });
}

#[test]
fn the_job_that_advances_a_workflow_has_its_name() {
    run(async |app, received| {
        for (connection, queue) in [("database", "catalogs"), ("sync", "")] {
            app.get(format!("/catalogs/{connection}")).await.assert_ok();
            app.command("queue:work --queue=catalogs --stop-when-empty")
                .await
                .assert_successful();
            let problems = ["import", "export"].map(|workflow| {
                let job = received.event(|event| {
                    event.label == format!("workflow catalog:{workflow}")
                        && event.queue == queue
                        && !event.message.is_empty()
                });
                received.event(|event| {
                    event.label == "GET /catalogs/{connection}" && event.trace_id == job.trace_id
                });
                assert_eq!(job.kind, Kind::Job);
                assert_eq!(job.message, "the step ? failed: no catalog");
                let has = |kind, label| {
                    received.event(|event| {
                        (event.entry_id, event.kind, &*event.label) == (job.entry_id, kind, label)
                    });
                };
                has(Kind::Query, "select ?");
                has(Kind::Log, "Reading the catalog");
                // Without a line of the application, Veille gathers the errors by this line and its function.
                let mut stack = job.stack.lines().map(str::to_owned);
                (job.exception_class, stack.next(), stack.next())
            });
            assert_ne!(problems[0], problems[1]);
        }
        received
            .has_none(app, &["laravel.workflow.advance.v1"])
            .await;
    });
}

#[test]
fn a_command_is_recorded_with_its_error() {
    run(async |app, received| {
        app.command("reports:send").await.assert_failed();
        let command = received.entry(Kind::Command, "reports:send");
        assert_eq!((command.status, &*command.message), (500, "no reader"));
        // Its own, then that of the job.
        assert_eq!((command.query_count, command.flags & flag::COUNTED), (2, 0));
        app.command("cache:warm").await.assert_successful();
        // What it leaves in the background does not delay it.
        assert_eq!(received.entry(Kind::Command, "cache:warm").status, 200);
        app.command("list").await.assert_successful();
        // A success of a deployment teaches nothing.
        app.command("cache:clear").await.assert_successful();
        received.has_none(app, &["list", "cache:clear"]).await;
    });
}

#[test]
fn a_scheduled_task_is_recorded_without_its_arguments() {
    run(async |app, received| {
        let list = r#"[{"expression": "* * * * *", "command": "app backup", "description": null, "next_due_date": "2026-12-23 13:00:00 +00:00", "environments": []}]"#;
        app.scope(async || {
            let _processes = process::fake().with("*schedule:list*", list);
            app.command("schedule:run").await.assert_failed();
        })
        .await;
        let backup = received.entry(Kind::Task, "Backup of ?");
        assert_eq!((backup.status, &*backup.message), (500, "no disk"));
        let task = received.entry(Kind::Task, "reports:send");
        // Its command says why.
        assert_eq!((task.status, &*task.exception_class), (500, ""));
        let command =
            received.event(|event| event.kind == Kind::Command && event.trace_id == task.trace_id);
        assert_eq!(
            (command.has(flag::COUNTED), &*command.message),
            (true, "no reader")
        );
        assert_eq!(received.entry(Kind::Task, "Warm the cache").status, 200);
        let undecided = received.entry(Kind::Task, "Undecided for ?");
        assert_eq!((undecided.status, &*undecided.message), (500, "away"));
        let tasks = received.find(|frame| match frame {
            Frame::Schedule(schedule) => Some(schedule.tasks.clone()),
            Frame::Application(_) | Frame::Event(_) => None,
        });
        assert_eq!(tasks, [("backup".to_owned(), 1_798_030_800)]);
        received
            .has_none(app, &["schedule:run", "veille:announce-schedule"])
            .await;
        // In the same test, because the whole application shares its fake processes.
        let run = app
            .scope(async || {
                let _processes = process::fake().with("*schedule:list*", "Loading\n[]");
                app.command("schedule:run").await
            })
            .await;
        run.assert_error_output_contains("Backup")
            .assert_error_output_missing("veille:announce-schedule failed");
    });
}
