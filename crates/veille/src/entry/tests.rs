use super::*;
use laravel::http::client;
use std::{cmp::Ordering::Less, fmt, iter};
use veille_protocol::{Event, Frame, MAX_ENTRY, MAX_LOG_LINES, level, parse_frame};

const QUERY: &str = "select * from \"users\" where \"id\" = ?";
const MS: Duration = Duration::from_millis(1);

fn request() -> Entry {
    Entry::new(Kind::Request, "GET /orders".to_owned(), Trace::start(100))
}

fn origin() -> Origin {
    Origin {
        server: "web-1".to_owned(),
        release: "4f1c".to_owned(),
        root: "/srv/app".to_owned(),
        masks_messages: false,
    }
}

/// What Veille reads, which refuses any event that breaks the protocol. One list for each send.
fn sent(entry: Entry, status: u16) -> Vec<Vec<Event>> {
    let finished = entry.finish(status).unwrap();
    let sends = origin().encode(finished).into_iter();
    let read = sends.map(|frames| {
        let mut bytes = frames.bytes.as_slice();
        let events = iter::from_fn(|| {
            let (length, rest) = bytes.split_first_chunk()?;
            let (frame, rest) = rest.split_at(u16::from_be_bytes(*length).into());
            bytes = rest;
            match parse_frame(frame) {
                Some(Frame::Event(event)) => Some(*event),
                other => panic!("{other:?}"),
            }
        });
        let events = events.collect::<Vec<_>>();
        assert_eq!(events.len(), usize::try_from(frames.count).unwrap());
        events
    });
    read.collect()
}

#[track_caller]
fn select(entry: &mut Entry, sql: &str) {
    entry.query(sql, Driver::Postgres, Location::caller(), 200, MS);
}

fn log_error(entry: &mut Entry, message: &str, line: u32) {
    let [file, module] = ["src/a.rs", "app"].map(str::to_owned);
    entry.log_error(message.to_owned(), Site::new(file, line, module));
}

#[test]
fn an_entry_is_sent_with_its_masked_details() {
    let mut entry = request();
    entry.trace.user = 5;
    select(&mut entry, "select 'bob'");
    select(&mut entry, "select 'bob'");
    entry.http("o4505123456.ingest.sentry.io".to_owned(), 204, 2 * MS);
    let trace = entry.trace.id;

    let [events] = &sent(entry, 200)[..] else {
        panic!("one send");
    };
    let [entry, first, second, http] = &events[..] else {
        panic!("{events:?}");
    };
    assert_eq!(
        (entry.kind, entry.status, &*entry.label),
        (Kind::Request, 200, "GET /orders")
    );
    assert_eq!((entry.trace_id, entry.user), (trace, 5));
    assert_eq!((&*entry.server, &*entry.release), ("web-1", "4f1c"));
    assert_eq!((entry.query_count, entry.query_us), (2, 2000));
    assert_eq!((entry.http_count, entry.http_us), (1, 2000));
    assert_eq!((entry.repeat_max, entry.repeat_key), (2, first.key));
    assert_eq!(entry.repeat_location, "");
    assert_eq!(entry.flags, flag::KEPT);
    // The label of a query is sent once.
    assert_eq!(
        (first.kind, &*first.label, first.duration_us),
        (Kind::Query, "select ?", 1000)
    );
    assert_eq!((second.key, &*second.label), (first.key, ""));
    assert_eq!((http.kind, http.status), (Kind::Http, 204));
    assert_eq!(http.label, "*.ingest.sentry.io");
}

#[test]
fn an_entry_and_its_details_have_their_dates() {
    let before = now_us();
    let mut entry = request();
    entry.clock = entry.clock.checked_sub(Duration::from_secs(5)).unwrap();
    select(&mut entry, QUERY);
    entry.report(laravel::Error::msg("first"), "first".to_owned());
    entry.report(laravel::Error::msg("last"), "last".to_owned());

    let sends = sent(entry, 500);
    let (entry, query, error) = (&sends[0][0], &sends[0][1], &sends[1][0]);
    let after = now_us();
    assert!((before..=after).contains(&entry.start_us));
    let lasted = u64::from(entry.duration_us);
    assert!((5_000_000..=5_000_000 + after - before).contains(&lasted));
    // The query ended five seconds after the start of the entry, and lasted one millisecond.
    let ended = query.start_us + 1000 - entry.start_us;
    assert!((5_000_000..=5_000_000 + after - before).contains(&ended));
    assert!(error.start_us >= query.start_us + 1000);
}

#[test]
fn an_entry_that_is_not_kept_still_sends_its_sums() {
    let mut entry = Entry::new(Kind::Command, "report".to_owned(), Trace::start(0));
    select(&mut entry, QUERY);
    let sends = sent(entry, 200);
    assert_eq!((sends.len(), sends[0].len()), (1, 1));
    let entry = &sends[0][0];
    assert_eq!(
        (entry.query_count, entry.flags, entry.sample_percent),
        (1, 0, 0)
    );
    assert_eq!(entry.repeat_key, key(QUERY));
}

#[test]
fn an_error_or_a_slowness_is_always_kept() {
    let entry = || Entry::new(Kind::Request, "GET /".to_owned(), Trace::start(0));
    let slow = Entry {
        clock: Instant::now().checked_sub(2 * SLOW).unwrap(),
        ..entry()
    };
    let mut reported = entry();
    reported.report(laravel::Error::msg("refused"), "refused".to_owned());
    let mut logged = entry();
    log_error(&mut logged, "refused", 1);
    for (entry, status) in [(entry(), 500), (slow, 200), (reported, 200), (logged, 200)] {
        let entry = &sent(entry, status)[0][0];
        assert_eq!(entry.sample_percent, 100);
        assert!(entry.has(flag::KEPT));
    }
}

#[test]
fn a_repeated_query_says_which_line_runs_it() {
    for sample_percent in [0, 100] {
        let mut entry = Entry::new(
            Kind::Request,
            "GET /".to_owned(),
            Trace::start(sample_percent),
        );
        select(&mut entry, "select 1");
        let line = line!() + 2;
        for _ in 0..5 {
            select(&mut entry, QUERY);
        }
        let entry = &sent(entry, 200)[0][0];
        assert_eq!((entry.repeat_max, entry.repeat_key), (5, key(QUERY)));
        let place = format!("crates/veille/src/entry/tests.rs:{line}");
        assert_eq!(entry.repeat_location, place);
    }
}

#[test]
fn among_equals_the_first_query_is_the_most_repeated() {
    let mut entry = request();
    for name in ["a", "b", "c"] {
        select(&mut entry, &format!("select {name}"));
    }
    let entry = &sent(entry, 200)[0][0];
    assert_eq!((entry.repeat_max, entry.repeat_key), (1, key("select a")));
}

#[test]
fn queries_that_differ_only_by_their_values_are_the_same_query() {
    let mut entry = request();
    for id in 0..6 {
        select(&mut entry, &format!("select * from t where id = {id}"));
    }
    let entry = &sent(entry, 200)[0][0];
    assert_eq!((entry.repeat_max, entry.query_count), (6, 6));
}

#[test]
fn a_query_seen_before_keeps_the_label_of_its_driver() {
    const SQL: &str = r#"select "name" from "users""#;
    let mut entry = request();
    entry.query(SQL, Driver::Postgres, Location::caller(), 200, MS);
    entry.query(SQL, Driver::MySql, Location::caller(), 200, MS);
    for index in 0..encoder::MAX_KNOWN_QUERIES {
        select(&mut entry, &format!("select c{index}"));
    }
    let mut known = encoder::KnownQueries::default();
    for query in &entry.queries {
        known.label(query);
        assert!(known.0.len() <= encoder::MAX_KNOWN_QUERIES);
    }
    for _ in 0..2 {
        assert_eq!(known.label(&entry.queries[0]).text, SQL);
        assert_eq!(known.label(&entry.queries[1]).text, "select ? from ?");
    }
}

#[test]
fn details_are_limited_but_all_are_counted() {
    let mut entry = request();
    for _ in 0..=MAX_DETAILS {
        select(&mut entry, QUERY);
    }
    let events = &sent(entry, 200)[0];
    assert_eq!(events.len(), 1 + MAX_DETAILS);
    assert_eq!(events[0].query_count, 1001);
    assert!(events[0].has(flag::MISSING_DETAILS));
}

#[test]
fn long_queries_fill_neither_the_memory_nor_a_send() {
    let mut entry = request();
    for index in 0..200 {
        select(&mut entry, &format!("select {}{index}", "a".repeat(20_000)));
        select(
            &mut entry,
            &format!("select b{index}, {}", "a".repeat(20_000)),
        );
    }
    assert!(entry.sql_bytes <= MAX_SQL_BYTES);
    assert_eq!(entry.query_count, 400);
    let finished = entry.finish(200).unwrap();
    assert!(finished.weight() > MAX_SQL_BYTES / 2);
    let sends = origin().encode(finished);
    assert!(sends[0].bytes.len() <= 128 << 10);
}

/// The error keeps the whole body.
fn refused_by_a_server(body: String) -> client::Error {
    let app = laravel::Application::configure().create();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let request = app.scope(async || {
        let _http = client::fake().with("api.test/*", client::response().status(500).body(body));
        let request = client::get("https://api.test").ensure_successful();
        request.await.unwrap_err()
    });
    runtime.block_on(request)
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

#[test]
fn an_error_weighs_what_it_holds() {
    let weight = |entry: Entry| entry.finish(500).unwrap().weight();
    let mut reported = request();
    reported.report(laravel::Error::msg("refused"), "refused".to_owned());
    let mut logged = request();
    log_error(&mut logged, &"a".repeat(20_000), 1);
    assert!(weight(reported) > weight(request()) + 5_000);
    let refused = refused_by_a_server("a".repeat(50_000));
    for error in [refused.clone().into(), NotPaid(refused).into()] {
        let mut refused = request();
        refused.report(error, "b".repeat(20_000));
        assert!(weight(refused) > weight(request()) + 70_000);
    }
    // The message, and the calls that led to it.
    assert!(weight(logged) > weight(request()) + 20_100);
}

#[test]
fn what_would_be_lost_is_what_is_sent() {
    for sample_percent in [0, 100] {
        let trace = Trace::start(sample_percent);
        let mut light = Entry::new(Kind::Request, "GET /".to_owned(), trace);
        select(&mut light, QUERY);
        select(&mut light, QUERY);
        let mut failed = Entry::new(Kind::Request, "GET /".to_owned(), trace);
        select(&mut failed, QUERY);
        failed.log(level::INFO, "before the first".to_owned());
        failed.report(laravel::Error::msg("first"), "first".to_owned());
        failed.log(level::INFO, "before the last".to_owned());
        failed.report(laravel::Error::msg("last"), "last".to_owned());
        for entry in [light, failed] {
            let finished = entry.finish(200).unwrap();
            let expected = finished.event_count();
            let sends = origin().encode(finished);
            let count = sends.iter().map(|frames| frames.count).sum::<u32>();
            assert_eq!(count, expected);
        }
    }
}

/// The level and the text of each line sent with an entry.
fn lines(events: &[Event]) -> Vec<(u16, &str)> {
    let lines = events.iter().filter(|event| event.kind == Kind::Log);
    lines.map(|line| (line.status, &*line.label)).collect()
}

#[test]
fn an_error_comes_with_the_last_lines_of_the_log() {
    let failing = |status| {
        let mut entry = Entry::new(Kind::Request, "GET /".to_owned(), Trace::start(0));
        select(&mut entry, QUERY);
        for index in 1..=21 {
            entry.log(level::DEBUG, format!("line {index}"));
        }
        let last = "/srv/app/data/a.json is missing for ada@example.test,\none left";
        entry.log(level::WARNING, last.to_owned());
        // Only data, which the whole log alone has.
        entry.log(level::INFO, " ".to_owned());
        sent(entry, status)
    };
    let sends = failing(500);
    let sent = lines(&sends[0]);
    assert_eq!(sent.len(), MAX_LOG_LINES);
    assert_eq!(sent[0], (level::DEBUG, "line 3"));
    assert_eq!(
        sent[19],
        (
            level::WARNING,
            "data/a.json is missing for [email], one left"
        )
    );
    // They are not counted among the queries.
    assert_eq!(sends[0][0].flags, flag::KEPT);
    assert_eq!(sends[0][0].start_us.cmp(&sends[0][1].start_us), Less);
    for status in [200, 404] {
        assert_eq!(lines(&failing(status)[0]), []);
    }
}

#[test]
fn each_error_has_the_lines_that_precede_it() {
    let mut entry = request();
    entry.log(level::INFO, "first".to_owned());
    entry.report(laravel::Error::msg("a"), "a".to_owned());
    entry.log(level::ERROR, "a".to_owned());
    log_error(&mut entry, "b", 1);
    entry.report(laravel::Error::msg("b"), "b".to_owned());
    entry.log(level::ERROR, "b".to_owned());
    // What still runs after the response goes on from there.
    let mut next = entry.follow_up();
    log_error(&mut next, "c", 1);
    let sends = sent(entry, 200);
    let [first, a, b] = [(200, "first"), (400, "a"), (400, "b")];
    assert_eq!(lines(&sends[0]), [first, a]);
    assert_eq!(lines(&sends[1]), [first]);
    assert_eq!(lines(&sent(next, ERROR_ONLY)[0]), [first, a, b]);
}

#[test]
fn the_lines_of_an_error_that_comes_again_precede_its_last_time() {
    let mut entry = request();
    for line in ["first", "second"] {
        entry.log(level::INFO, line.to_owned());
        entry.report(laravel::Error::msg("a"), "a".to_owned());
    }
    entry.log(level::ERROR, "a".to_owned());
    let sends = sent(entry, 200);
    assert_eq!(sends.len(), 1);
    assert_eq!(lines(&sends[0]), [(200, "first"), (200, "second")]);
}

#[test]
fn a_line_weighs_once_whatever_the_errors_that_it_precedes() {
    let weight = |lines: usize| {
        let mut entry = request();
        for _ in 0..lines {
            entry.log(level::INFO, "a".repeat(8000));
        }
        entry.report(laravel::Error::msg("a"), "a".to_owned());
        entry.log(level::INFO, "b".repeat(8000 * lines));
        entry.report(laravel::Error::msg("b"), "b".to_owned());
        entry.finish(500).unwrap().weight()
    };
    let lines = weight(2) - weight(0);
    assert!((32_000..34_000).contains(&lines), "{lines}");
}

#[test]
fn a_text_that_comes_again_is_sent_once_among_the_lines_and_once_among_the_queries() {
    let mut entry = request();
    entry.log(level::INFO, "select ?".to_owned());
    entry.log(level::INFO, "select ?".to_owned());
    select(&mut entry, "select 1");
    let events = &sent(entry, 500)[0];
    let labels = events.iter().skip(1).map(|event| &*event.label);
    assert_eq!(labels.collect::<Vec<_>>(), ["select ?", "", "select ?"]);
    assert_eq!(events[1].key, events[2].key);
}

#[test]
fn the_lines_stay_whatever_the_queries_weigh() {
    let mut entry = request();
    for index in 0..20 {
        entry.log(level::INFO, format!("{index} {}", "word ".repeat(1000)));
        select(
            &mut entry,
            &format!("select c{index}, {}", "a".repeat(13_000)),
        );
    }
    let finished = entry.finish(500).unwrap();
    assert!(finished.weight() > 20 * (13_000 + 5000));
    let sends = origin().encode(finished);
    assert!(sends[0].bytes.len() <= MAX_ENTRY);
}

#[test]
fn an_error_is_masked_and_says_where_it_comes_from() {
    let mut entry = request();
    let line = line!() + 1;
    let error = laravel::Error::from(std::io::Error::other(
        "no file /srv/app/storage/a.csv for 'bob'",
    ));
    let message = error.to_string();
    entry.report(error, message);
    let entry = &sent(entry, 500)[0][0];
    assert_eq!(
        entry.exception_class,
        std::any::type_name::<std::io::Error>()
    );
    assert_eq!(entry.message, "no file storage/a.csv for ?");
    assert_eq!(
        entry.stack,
        format!("crates/veille/src/entry/tests.rs:{line}")
    );
    assert_eq!(entry.flags, flag::KEPT | flag::EXCEPTION);
}

#[test]
fn a_call_of_a_dependency_is_not_one_of_the_application() {
    for (file, is_in_app, expected) in [
        (
            "axum-0.8.9/src/util.rs",
            false,
            "vendor/axum-0.8.9/src/util.rs:7",
        ),
        ("src/orders.rs", true, "src/orders.rs:7"),
        (
            "/rustc/20ddd0171/library/core/src/option.rs",
            false,
            "[internal]",
        ),
    ] {
        assert_eq!(failure::place(file, 7, is_in_app), expected);
    }
}

#[test]
fn a_message_tells_its_causes_and_can_be_masked_as_a_whole() {
    let error = || laravel::Error::msg("refused").context("the order can't be sent");
    let report = |masks_messages| {
        let origin = Origin {
            masks_messages,
            ..Origin::default()
        };
        Failure::Error(error(), format!("{:#}", error()))
            .report(&origin, None)
            .message
    };
    assert_eq!(report(false), "the order can't be sent: refused");
    assert_eq!(report(true), "[masked]");
}

#[test]
fn a_logged_error_gives_way_to_a_reported_one() {
    let mut entry = request();
    log_error(&mut entry, "first", 3);
    log_error(&mut entry, "again", 4);
    let logged = &sent(entry, 200)[0][0];
    assert_eq!(
        (&*logged.exception_class, &*logged.message),
        ("Log::error", "first")
    );
    assert_eq!(logged.stack, "src/a.rs:3");

    let mut entry = request();
    log_error(&mut entry, "first", 3);
    entry.report(laravel::Error::msg("second"), "second".to_owned());
    log_error(&mut entry, "third", 3);
    let sends = sent(entry, 500);
    assert_eq!((sends.len(), &*sends[0][0].message), (1, "second"));
}

#[test]
fn each_reported_error_is_sent_and_a_loop_counts_once() {
    let mut entry = request();
    entry.report(laravel::Error::msg("first"), "first".to_owned());
    for _ in 0..100 {
        entry.report(laravel::Error::msg("again"), "again".to_owned());
    }
    entry.report(laravel::Error::msg("last"), "last".to_owned());
    // The memory of the others is not kept.
    assert_eq!(entry.failures.len(), 3);
    let sends = sent(entry, 500);
    let read = sends
        .iter()
        .map(|events| (events[0].status, &*events[0].message));
    let read = read.collect::<Vec<_>>();
    assert_eq!(
        read,
        [(500, "last"), (ERROR_ONLY, "again"), (ERROR_ONLY, "first")]
    );
    let earlier = &sends[1][0];
    assert_eq!(earlier.trace_id, sends[0][0].trace_id);
    assert!(earlier.has(flag::COUNTED));
}

#[test]
fn an_entry_keeps_its_first_errors_and_the_last_one() {
    use laravel::Error;
    // Each has its own line.
    let errors = [
        Error::msg("refused"),
        Error::msg("refused"),
        Error::msg("refused"),
        Error::msg("refused"),
        Error::msg("refused"),
        Error::msg("refused"),
        Error::msg("refused"),
        Error::msg("refused"),
        Error::msg("refused"),
        Error::msg("refused"),
        Error::msg("refused"),
        Error::msg("refused"),
        Error::msg("refused"),
    ];
    let mut entry = request();
    for (index, error) in errors.into_iter().enumerate() {
        entry.report(error, index.to_string());
    }
    let sends = sent(entry, 500);
    let messages = sends.iter().map(|events| &*events[0].message);
    let expected = ["12", "9", "8", "7", "6", "5", "4", "3", "2", "1", "0"];
    assert_eq!(messages.collect::<Vec<_>>(), expected);
}

#[test]
fn an_error_of_laravel_that_comes_again_is_sent_once() {
    let app = laravel::Application::configure().create();
    let mut entry = request();
    for name in ["first", "last", "last"] {
        // Laravel makes them all on the same line of its own.
        let error = app.scope(async || laravel::cache::store(name).map(drop).unwrap_err());
        let error = tokio::runtime::Runtime::new().unwrap().block_on(error);
        entry.report(error, name.to_owned());
    }
    let sends = sent(entry, 500);
    let messages = sends.iter().map(|events| &*events[0].message);
    assert_eq!(messages.collect::<Vec<_>>(), ["last", "first"]);
}

#[test]
fn what_follows_a_job_is_sent_only_for_its_errors() {
    let mut job = Entry {
        attempt: 2,
        queue: "high".to_owned(),
        ..Entry::new(Kind::Job, "SendInvoice".to_owned(), Trace::start(100))
    };
    job.flags = flag::REQUEUED;
    job.schedule = "0 2 * * *".to_owned();
    assert_eq!(job.follow_up().schedule, job.schedule);
    assert!(job.follow_up().finish(200).is_none());
    let mut next = job.follow_up();
    next.report(laravel::Error::msg("refused"), "refused".to_owned());
    let next = &sent(next, ERROR_ONLY)[0][0];
    assert_eq!((next.attempt, &*next.queue), (2, "high"));
    assert_eq!(next.flags, flag::KEPT | flag::EXCEPTION | flag::COUNTED);
    assert_eq!(next.trace_id, job.trace.id);
}

#[test]
fn every_text_is_cut_at_the_limit_of_the_protocol() {
    let long = "é".repeat(10_000);
    let job = Entry {
        attempt: 1,
        queue: long.clone(),
        ..Entry::new(Kind::Job, long.clone(), Trace::start(100))
    };
    let origin = Origin {
        server: long.clone(),
        release: long,
        ..Origin::default()
    };
    let frames = origin.encode(job.finish(200).unwrap());
    let Some(Frame::Event(job)) = parse_frame(&frames[0].bytes[2..]) else {
        panic!("invalid");
    };
    assert!(job.has(flag::CUT_TEXT));
    assert_eq!((job.label.len(), job.queue.len()), (4096, 254));
    let mut failed = request();
    failed.report(laravel::Error::msg("é".repeat(10_000)), "é".repeat(10_000));
    assert!(sent(failed, 500)[0][0].has(flag::CUT_TEXT));
    for (size, is_cut) in [(16_384, false), (16_385, true)] {
        let mut slow = request();
        select(&mut slow, &format!("select a{}", " ".repeat(size - 8)));
        assert_eq!(sent(slow, 500)[0][1].has(flag::CUT_TEXT), is_cut);
    }
    let mut unnamed = request();
    unnamed.label.clear();
    assert_eq!(sent(unnamed, 200)[0][0].label, "[unknown]");
}
