//! Failures of the server and of the relay: every event is stored once, or counted as lost.
use crate::{
    agent::QUERIES,
    installation::{Installation, wait},
};
use nix::sys::signal::Signal;
use rcgen::KeyPair;
use rusqlite::Connection;
use std::{
    fs,
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
    thread,
    time::{Duration, Instant},
};

/// Events of one entry.
const EVENTS: u64 = 1 + QUERIES as u64;

/// Each route has exactly these entries, now and after the next writes.
fn stored(veille: &Installation, sent: &[(&str, u64)]) {
    let hits = || sent.iter().map(|(route, _)| veille.hits(route));
    let expected = || sent.iter().map(|(_, count)| *count);
    wait("the entries are not stored", 45, || hits().eq(expected()));
    // A late duplicate would arrive in the next write.
    thread::sleep(Duration::from_secs(2));
    assert!(hits().eq(expected()), "{:?}", hits().collect::<Vec<_>>());
    let queries = veille.json("/api/queries?period=1h");
    let entries: u64 = veille
        .json("/api/routes?period=1h")
        .as_array()
        .unwrap()
        .iter()
        .map(|route| route["hits"].as_u64().unwrap())
        .sum();
    assert_eq!(queries[0]["hits"], u64::from(QUERIES) * entries);
}

#[test]
fn a_frozen_then_killed_server_gets_every_event_of_its_relay_once() {
    let veille = Installation::new();
    let server = veille.start();
    let relay = veille.relay();
    let _relay = relay.start();
    let send = |route: &str, count| (0..count).for_each(|_| assert!(relay.agent().send(route)));

    send("GET /before", 20);
    // Long enough for the current request to expire at the relay, and to end all the same.
    server.signal(Signal::SIGSTOP);
    send("GET /frozen", 100);
    thread::sleep(Duration::from_secs(6));
    server.signal(Signal::SIGCONT);
    let mut expected = vec![("GET /before", 20), ("GET /frozen", 100)];
    stored(&veille, &expected);

    // The admitted batches stay in memory for one second. The relay keeps them.
    send("GET /killed", 100);
    drop(server);
    send("GET /absent", 50);
    for _ in 0..5 {
        assert!(!veille.agent().send("GET /lost"));
    }
    let _again = veille.start();
    expected.extend([("GET /killed", 100), ("GET /absent", 50), ("GET /lost", 0)]);
    stored(&veille, &expected);
    wait("the losses are not counted", 15, || {
        veille.losses("agent") == 5 * EVENTS
    });
    for reason in ["relay", "refused", "storage", "invalid"] {
        assert_eq!(veille.losses(reason), 0, "{reason}");
    }
    let log = relay.read("log");
    assert!(log.contains("delivery failed"), "{log}");
}

#[test]
fn a_relay_keeps_its_access_to_a_new_server_with_the_same_keys() {
    let authority = KeyPair::generate().unwrap().serialize_pem();
    let key = "0123456789abcdef".repeat(4);
    let installed = |veille: Installation, authority: &str| {
        veille
            .with("VEILLE_KEY", &key)
            .with("VEILLE_CA_KEY", authority)
    };
    let first = installed(Installation::new(), &authority);
    // Its access is known before the first start.
    fs::create_dir(first.path("data")).unwrap();
    let relay = first.relay();
    let _relay = relay.start();
    let server = first.start();
    assert!(relay.agent().send("GET /first"));
    stored(&first, &[("GET /first", 1)]);
    drop(server);

    // Without its volume, and with the same key on one line.
    let line = authority.lines().filter(|line| !line.starts_with('-'));
    let mut second = Installation::bare();
    for name in ["VEILLE_LISTEN", "VEILLE_RELAY_LISTEN", "VEILLE_PASSWORD"] {
        second = second.with(name, first.setting(name));
    }
    let second = installed(second, &line.collect::<String>());
    let _again = second.start();
    assert!(relay.agent().send("GET /second"));
    stored(&second, &[("GET /second", 1)]);
}

#[test]
fn an_update_loses_nothing_that_it_has_taken() {
    let veille = Installation::new();
    let server = veille.start();
    let agent = veille.agent();
    let (stopped, sent) = (AtomicBool::new(false), AtomicU64::new(0));
    let refused = thread::scope(|scope| {
        let sender = scope.spawn(|| {
            let (mut refused, start) = (0, Instant::now());
            // A failed assertion does not stop it: it would keep the test waiting without a word.
            while !stopped.load(Ordering::Relaxed) && start.elapsed() < Duration::from_secs(30) {
                if agent.send("GET /update") {
                    sent.fetch_add(1, Ordering::Relaxed);
                } else {
                    refused += 1;
                }
                thread::sleep(Duration::from_millis(5));
            }
            refused
        });
        wait("nothing is sent", 15, || sent.load(Ordering::Relaxed) > 100);
        let (status, elapsed) = server.stop();
        assert!(status.success());
        // Docker kills after ten seconds.
        assert!(elapsed < Duration::from_secs(5), "{elapsed:?}");
        thread::sleep(Duration::from_millis(100));
        stopped.store(true, Ordering::Relaxed);
        sender.join().unwrap()
    });
    assert!(refused > 0);
    let _again = veille.start();
    stored(&veille, &[("GET /update", sent.into_inner())]);
    wait("the losses are not counted", 15, || {
        veille.losses("agent") == refused * EVENTS
    });
}

/// A copy or a backup holds the file of the day, for example.
#[test]
fn a_storage_that_refuses_writes_neither_holds_the_stop_nor_hides_its_losses() {
    let veille = Installation::new();
    let server = veille.start();
    let files = fs::read_dir(veille.path("data/days")).unwrap();
    let mut files = files.map(|file| file.unwrap().path());
    let day = files.find(|file| file.extension().is_some_and(|end| end == "db"));
    let blocked = Connection::open(day.unwrap()).unwrap();
    blocked.execute_batch("BEGIN IMMEDIATE").unwrap();
    assert!(veille.agent().send("GET /held"));
    wait("nothing is refused", 15, || {
        veille.read("log").contains("events not written")
    });
    // Each write waits five seconds for the file: one of them begins just before the limit of the stop.
    thread::sleep(Duration::from_millis(4500));
    let (status, elapsed) = server.stop();
    // Docker kills after ten seconds.
    assert!(
        status.success() && elapsed < Duration::from_secs(10),
        "{elapsed:?}"
    );
    drop(blocked);
    let _again = veille.start();
    wait("the losses are not counted", 15, || {
        veille.losses("agent") == EVENTS
    });
    assert_eq!(veille.hits("GET /held"), 0);
}

#[test]
fn a_stopped_relay_sends_what_it_has() {
    let veille = Installation::new();
    let _server = veille.start();
    let relay = veille.relay();
    let running = relay.start();
    for _ in 0..50 {
        assert!(relay.agent().send("GET /last"));
    }
    // An empty array is not an event.
    relay.agent().write(&[0, 1, 0x90]).unwrap();
    let (status, elapsed) = running.stop();
    assert!(status.success() && elapsed < Duration::from_secs(10));
    stored(&veille, &[("GET /last", 50)]);
    assert_eq!(veille.losses("invalid"), 1);
    let log = relay.read("log");
    assert!(!log.contains(relay.setting("VEILLE_KEY")), "{log}");
}

#[test]
fn a_refused_relay_says_which_setting_to_check() {
    let veille = Installation::new();
    let server = veille.start();
    let relay = veille
        .relay()
        .with("VEILLE_KEY", &"0123456789abcdef".repeat(4));
    let _relay = relay.start();
    assert!(relay.agent().send("GET /refused"));
    let logged = |text: &str| relay.read("log").contains(text);
    wait("the key is not named", 15, || logged("VEILLE_KEY"));
    drop(server);
    wait("the outage is not logged", 15, || logged("connection"));
    let log = relay.read("log");
    let failures = log.lines().filter(|line| line.contains("delivery failed"));
    for line in failures {
        assert!(
            line.contains(veille.setting("VEILLE_RELAY_LISTEN")),
            "{log}"
        );
    }
    assert!(!log.contains("0123456789abcdef"), "{log}");
}

#[test]
fn a_relay_sends_nothing_to_the_server_of_another_installation() {
    let (veille, other) = (Installation::new(), Installation::new());
    let _servers = (veille.start(), other.start());
    let relay = other.relay();
    // The right address and the right key, with another authority.
    let relay = ["VEILLE_SERVER", "VEILLE_KEY"]
        .into_iter()
        .fold(relay, |relay, name| {
            relay.with(name, veille.relay().setting(name))
        });
    let _relay = relay.start();
    assert!(relay.agent().send("GET /kept"));
    wait("the authority is not named", 15, || {
        relay.read("log").contains("VEILLE_CA")
    });
    assert_eq!(veille.hits("GET /kept"), 0);
}

#[test]
fn a_relay_stopped_without_its_server_leaves_the_count_of_what_it_held() {
    let veille = Installation::new();
    let server = veille.start();
    let relay = veille.relay();
    let running = relay.start();
    assert!(relay.agent().send("GET /before"));
    stored(&veille, &[("GET /before", 1)]);
    drop(server);
    for _ in 0..30 {
        assert!(relay.agent().send("GET /held"));
    }
    let (status, _) = running.stop();
    assert!(status.success());
    let _again = (veille.start(), relay.start());
    wait("the losses are not counted", 15, || {
        veille.losses("agent") == 30 * EVENTS
    });
}
