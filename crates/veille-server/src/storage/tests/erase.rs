//! What erasing an issue removes, and what it leaves.
use super::{
    super::erase::{erase_issue, erase_user},
    files::holds,
    issues::{TIMEOUT, other_job, repeated},
    log::found,
    *,
};
use std::{
    path::PathBuf,
    sync::atomic::{AtomicBool, Ordering},
    thread,
};

const CUSTOMER: &str = "Ana Smith";
const NOWHERE: [PathBuf; 0] = [];

/// An error that names a customer: its message, its stack, a line of the log before it and two of the whole log.
fn named(at: u64) -> Vec<Event> {
    let text = format!("Invoice of {CUSTOMER}");
    vec![
        error(at, ["Refused", &text, &format!("app/A.php:1 {CUSTOMER}")]),
        line(at - 1, at, level::INFO, &text),
        logged(at - 1, at, level::INFO, &text),
        logged(at, at, level::INFO, "Paid"),
    ]
}

impl Store {
    pub fn issue_of(&self, class: &str) -> u32 {
        let issues = self.issues(State::Todo);
        let mut issues = issues.iter();
        let issue = issues.find(|issue| issue["exception_class"] == class);
        issue.unwrap()["id"].as_u64().unwrap().try_into().unwrap()
    }

    pub fn erase(&self, class: &str) {
        assert!(erase_issue(&self.files, self.now, self.issue_of(class)).unwrap());
        self.files.clean().unwrap();
    }

    /// Every file of the folder, with the journals of SQLite.
    fn every_file(&self) -> Vec<PathBuf> {
        let files = |folder: PathBuf| {
            let files = folder.read_dir().unwrap().map(|file| file.unwrap().path());
            files.filter(|path| path.is_file()).collect::<Vec<_>>()
        };
        let folder = self.folder.path().to_owned();
        [files(folder.join("days")), files(folder)].concat()
    }

    /// The lines of the whole log, over a week.
    fn log_of(&self, words: &str) -> Vec<String> {
        let search = Search {
            q: words.into(),
            period: Period::Week,
            ..Search::default()
        };
        let pages = self.pages(search, Duration::from_mins(1));
        pages.iter().flat_map(found).map(Into::into).collect()
    }

    pub fn files_with(&self, text: &str) -> Vec<PathBuf> {
        let mut files = self.every_file();
        files.retain(|path| holds(path, text));
        files
    }
}

#[test]
fn an_erased_issue_leaves_no_text_in_any_file() {
    let mut store = Store::new();
    store.now -= DAY;
    // Texts of any length, among those of other issues: SQLite moves them from page to page, and leaves copies behind.
    let text = |who: &str, n: u64| {
        let [times, ..] = key(&n.to_string()).to_le_bytes();
        format!("{n} {}", who.repeat(usize::from(times % 30 + 1)))
    };
    for n in 0..400 {
        let mut events = named(store.now - n);
        events[0].message = text(CUSTOMER, n);
        events[1].label = text(CUSTOMER, n + 1000);
        events[1].key = key(&events[1].label);
        let other = error(
            store.now - n,
            [
                &format!("Lost{}", n % 50),
                &text("a parcel", n),
                "app/B.php:1",
            ],
        );
        events.push(Event {
            trace_id: 5,
            ..other
        });
        store.receive(events);
    }
    store.now += DAY;
    store.receive(named(store.now));
    // The durable file and that of each day, or their journals.
    assert!(store.files_with(CUSTOMER).len() >= 3);

    store.erase("Refused");
    assert_eq!(store.files_with(CUSTOMER), NOWHERE);
    assert_eq!(store.issues(State::Todo).len(), 50);
    assert!(store.trace(NOW).is_empty());
    assert!(store.log_of("").is_empty());
    // What was counted stays.
    assert_eq!(store.total(Curve::Routes, None, Period::Week), 801);
}

#[test]
fn an_error_without_details_leaves_no_text_either() {
    let mut store = Store::new();
    let named = named(NOW).swap_remove(0);
    store.receive(vec![named, refusal(NOW + 1), error(NOW, ["Other", "", ""])]);
    store.erase("Refused");
    assert_eq!(store.files_with(CUSTOMER), NOWHERE);
}

#[test]
fn erasing_an_issue_touches_no_other_one() {
    let mut store = Store::new();
    let other = |at| error(at, ["Lost", "a parcel", "app/B.php:1"]);
    store.receive(
        [
            named(NOW - 9),
            // A job that the same request queued.
            [
                job(entry(NOW - 9, 5)),
                query(NOW - 9, 3),
                logged(NOW - 9, NOW - 9, level::INFO, "Invoice sent"),
            ]
            .map(|event| Event {
                entry_id: 77,
                trace_id: NOW - 9,
                ..event
            })
            .to_vec(),
            vec![
                other(NOW - 5),
                line(
                    NOW - 6,
                    NOW - 5,
                    level::INFO,
                    &format!("Invoice of {CUSTOMER}"),
                ),
                line(NOW - 6, NOW - 5, level::INFO, "Parcel sent"),
                logged(NOW - 6, NOW - 5, level::INFO, "Parcel sent"),
                // The same failure of two jobs is written once.
                job(error(NOW - 4, TIMEOUT)),
                other_job(error(NOW - 3, TIMEOUT)),
            ],
        ]
        .concat(),
    );
    let before = store.page(store.issue_of("Lost").into(), Period::Day);
    let trace = store.trace(NOW - 5);
    store.erase("Refused");
    let left = store.trace(NOW - 9);
    assert_eq!(
        pick_all(&left, ["label"]),
        [
            json!(["App\\Jobs\\Send"]),
            json!(["select 3"]),
            json!(["Invoice sent"])
        ]
    );
    store.erase(TIMEOUT[0]);
    assert_eq!(
        store.page(store.issue_of("Lost").into(), Period::Day),
        before
    );
    assert_eq!(store.trace(NOW - 5), trace);
    assert_eq!(store.log_of(""), ["Parcel sent", "Invoice sent"]);
    let id = store.issue_of(TIMEOUT[0]);
    let left = store.page(id.into(), Period::Day).unwrap();
    assert_eq!(left["occurrences"][0]["message"], TIMEOUT[1]);
}

#[test]
fn a_line_that_only_repeats_a_name_leaves_it_to_what_bears_it() {
    let mut store = Store::new();
    let run = |kind, flags, name: &str| Event {
        kind,
        flags,
        label: name.into(),
        trace_id: 4,
        ..entry(NOW, key(name))
    };
    // Nothing counts a command that its task already counts.
    store.receive(vec![
        run(Kind::Request, KEPT, "GET /cart"),
        run(Kind::Command, KEPT | flag::COUNTED, "orders:sync"),
        refusal(NOW),
        line(NOW, NOW, level::INFO, "GET /cart"),
        line(NOW, NOW, level::INFO, "orders:sync"),
        line(NOW, NOW, level::INFO, CUSTOMER),
        repeated(NOW),
        line(NOW, NOW, level::INFO, "app/Orders.php:12"),
    ]);
    let repeated = store.list(List::NPlusOne);
    store.erase("Refused");
    assert_eq!(store.list(List::NPlusOne), repeated);
    let labels = pick_all(&store.trace(4), ["label"]);
    assert_eq!(labels, [json!(["GET /cart"]), json!(["orders:sync"])]);
    assert!(store.files_with(CUSTOMER).is_empty());
}

#[test]
fn an_error_that_arrives_after_an_erasure_is_an_issue_again() {
    let mut store = Store::new();
    store.receive(vec![entry(NOW, 7), refusal(NOW), refusal(NOW)]);
    store.erase("Refused");
    // The next one does not take the number of an erased one, which the tracking of the issues already knows.
    store.receive(vec![refusal(NOW)]);
    assert_eq!(store.todo(), [json!(["exception", "GET /1", 1, false])]);
    // Nor does its issue: a screen left open would erase it.
    assert_eq!(store.issue_of("Refused"), 2);
}

#[test]
fn the_lines_of_an_erased_error_leave_the_other_days_too() {
    let mut store = Store::new();
    let text = format!("Invoice of {CUSTOMER}");
    let late = |n: u64| logged(NOW, NOW, level::INFO, &format!("{text} {n:<300}"));
    store.insert(vec![late(0)]);
    store.now += DAY;
    store.receive(vec![refusal(NOW)]);
    store.now += DAY;
    // Enough for finished blocks, among the lines of another trace.
    for n in 0..1500 {
        let other = logged(NOW, 4, level::INFO, &format!("Order {n}"));
        store.insert(vec![late(n), other]);
    }
    store.erase("Refused");
    assert_eq!(store.files_with(CUSTOMER), NOWHERE);
    assert_eq!(store.log_of("order").len(), 1500);
    assert!(store.log_of("smith").is_empty());
}

#[test]
fn the_other_issues_of_its_entries_forget_the_error() {
    for stack in ["", CUSTOMER] {
        let mut store = Store::new();
        let all = Event {
            duration_us: 2_000_000,
            repeat_max: 5,
            repeat_key: 9,
            repeat_location: "app/Orders.php:12".into(),
            ..error(NOW, ["Refused", CUSTOMER, stack])
        };
        store.receive(vec![all; 5]);
        store.erase("Refused");
        assert_eq!(store.files_with(CUSTOMER), NOWHERE);
        let left = [
            json!(["slow_request", "GET /1", 5, false]),
            json!(["n_plus_one", "GET /1", 5, false]),
        ];
        assert_eq!(store.todo(), left);
    }
}

#[test]
fn the_other_attempts_of_a_failed_job_stay() {
    let mut store = Store::new();
    let second = Event {
        trace_id: NOW,
        entry_id: 2,
        ..job(entry(NOW, 1))
    };
    store.receive(vec![
        job(refusal(NOW)),
        logged(NOW, NOW, level::INFO, CUSTOMER),
        second,
        Event {
            entry_id: 2,
            ..logged(NOW, NOW, level::INFO, "Parcel sent")
        },
    ]);
    store.erase("Refused");
    assert_eq!(store.log_of(""), ["Parcel sent"]);
    assert_eq!(pick_all(&store.trace(NOW), ["label"]).len(), 2);
}

#[test]
fn an_issue_is_erased_from_the_files_of_an_older_veille() {
    let mut store = Store::new();
    store.receive(named(NOW));
    store.writer = {
        store.now += DAY;
        Writer::open(&store.files, store.now).unwrap()
    };
    let old = Connection::open(store.folder.path().join(format!("days/{}.db", NOW / DAY))).unwrap();
    old.execute_batch(
        "DROP TABLE line; DROP INDEX entry_failed_command; DROP INDEX detail_entry;
         CREATE INDEX detail_trace ON detail (trace_id); PRAGMA user_version = 1; VACUUM",
    )
    .unwrap();
    drop(old);
    store.erase("Refused");
    assert_eq!(store.files_with(CUSTOMER), NOWHERE);
}

#[test]
fn an_issue_that_no_longer_exists_is_not_erased() {
    let store = Store::new();
    assert!(!erase_issue(&store.files, store.now, 99).unwrap());
}

#[test]
fn a_repeated_query_is_erased_with_its_requests_and_a_missed_task_alone() {
    let mut store = Store::new();
    store.receive([vec![repeated(NOW); 5], vec![refusal(NOW)]].concat());
    store.schedule(&[
        (NOW - 2 * DAY, &[("backup", NOW - DAY)]),
        (NOW, &[("backup", NOW + DAY)]),
    ]);
    store.track();
    let id = |issue_type: &str| {
        let issues = store.issues(State::Todo);
        let issue = issues.iter().find(|issue| issue["type"] == issue_type);
        issue.unwrap()["id"].as_u64().unwrap().try_into().unwrap()
    };
    for issue_type in ["n_plus_one", "missed_task"] {
        assert!(erase_issue(&store.files, store.now, id(issue_type)).unwrap());
    }
    store.track();
    assert_eq!(store.todo(), [json!(["exception", "GET /1", 1, false])]);
    assert!(store.list(List::NPlusOne).is_empty());
}

#[test]
fn a_line_leaves_a_name_to_the_sums_that_outlive_it() {
    let mut store = Store::new();
    let name = "GET /cart";
    let known = Event {
        key: key(name),
        label: name.into(),
        ..refusal(NOW)
    };
    store.receive(vec![
        known,
        error(NOW + 1, ["Other", "", ""]),
        line(NOW + 1, NOW + 1, level::INFO, name),
    ]);
    store.erase("Refused");
    store.erase("Other");
    let routes = store.list(List::Routes);
    assert!(pick_all(&routes, ["label"]).contains(&json!([name])));
}

#[test]
fn an_error_sent_on_its_own_finds_its_entry_on_the_day_before() {
    let mut store = Store::new();
    let ended = Event {
        trace_id: NOW,
        ..entry(NOW, 1)
    };
    store.receive(vec![ended, logged(NOW, NOW, level::INFO, CUSTOMER)]);
    store.now += DAY;
    store.receive(vec![Event {
        entry_id: 8,
        status: ERROR_ONLY,
        flags: FAILED | flag::COUNTED,
        ..refusal(NOW)
    }]);
    store.erase("Refused");
    assert_eq!(store.files_with(CUSTOMER), NOWHERE);
}

#[test]
fn what_arrives_during_an_erasure_goes_with_it() {
    let mut store = Store::new();
    store.receive(vec![refusal(NOW)]);
    let today = NOW + DAY;
    for now in [today, today + DAY] {
        store.now = now;
        store.receive(vec![entry(now, 7)]);
    }
    store.now = today;
    let id = store.issue_of("Refused");
    let files = Files::open(store.folder.path().into()).unwrap();
    // The erasure, done with the other days, waits for the last file: the next day may begin at any time.
    let held = store.files.write_day(today / DAY + 1).unwrap();
    held.execute_batch("BEGIN IMMEDIATE").unwrap();
    thread::scope(|scope| {
        let erased = scope.spawn(|| erase_issue(&files, today, id).unwrap());
        thread::sleep(Duration::from_millis(500));
        let again = error(today, ["Refused", CUSTOMER, "app/A.php:1"]);
        let late = logged(NOW, NOW, level::INFO, CUSTOMER);
        store.receive(vec![again, late]);
        held.execute_batch("ROLLBACK").unwrap();
        assert!(erased.join().unwrap());
    });
    store.files.clean().unwrap();
    assert_eq!(store.files_with(CUSTOMER), NOWHERE);
    assert!(store.todo().is_empty());
}

#[test]
fn an_erasure_hides_no_other_issue_of_what_it_did_not_know_yet() {
    let mut store = Store::new();
    store.receive(vec![repeated(NOW); 5]);
    store.insert(vec![Event {
        trace_id: 5,
        repeat_max: 5,
        repeat_key: 9,
        key: 7,
        label: "GET /7".into(),
        ..refusal(NOW)
    }]);
    let id = store.issues(State::Todo)[0]["id"].as_u64().unwrap();
    assert!(erase_issue(&store.files, NOW, id.try_into().unwrap()).unwrap());
    assert!(store.todo().is_empty());
    store.track();
    assert_eq!(store.todo()[0], json!(["exception", "GET /7", 1, false]));
}

#[test]
fn a_line_that_arrives_at_the_end_of_an_erasure_goes_with_it() {
    let mut store = Store::new();
    store.receive(vec![refusal(NOW)]);
    let id = store.issue_of("Refused");
    let files = Files::open(store.folder.path().into()).unwrap();
    // The entry has left, but the issue not yet.
    let held = store.files.write_durable().unwrap();
    held.execute_batch("BEGIN IMMEDIATE").unwrap();
    thread::scope(|scope| {
        let erased = scope.spawn(|| erase_issue(&files, NOW, id).unwrap());
        while !store.trace(NOW).is_empty() {
            thread::sleep(Duration::from_millis(10));
        }
        thread::sleep(Duration::from_millis(500));
        store.insert(vec![logged(NOW, NOW, level::INFO, CUSTOMER)]);
        held.execute_batch("ROLLBACK").unwrap();
        assert!(erased.join().unwrap());
    });
    assert!(store.log_of("").is_empty());
}

#[test]
fn an_error_sent_on_its_own_takes_the_lines_of_its_entry() {
    let mut store = Store::new();
    let error = Event {
        entry_id: 8,
        status: ERROR_ONLY,
        flags: FAILED | flag::COUNTED,
        ..refusal(NOW)
    };
    let of_trace = |event| Event {
        trace_id: NOW,
        ..event
    };
    store.receive(vec![
        of_trace(entry(NOW, 1)),
        error,
        logged(NOW, NOW, level::INFO, CUSTOMER),
        // Another route, in the same trace.
        of_trace(Event {
            entry_id: 9,
            ..entry(NOW, 2)
        }),
        Event {
            entry_id: 9,
            ..logged(NOW, NOW, level::INFO, "Parcel sent")
        },
    ]);
    store.erase("Refused");
    assert_eq!(store.log_of(""), ["Parcel sent"]);
    assert_eq!(pick_all(&store.trace(NOW), ["label"]).len(), 3);
}

#[test]
fn a_trace_shows_without_the_text_of_a_line_erased_elsewhere() {
    let mut store = Store::new();
    // Its entry never arrives: nothing says that an error came with it.
    store.receive(vec![
        line(NOW, 4, level::INFO, "Paid"),
        refusal(NOW),
        line(NOW, NOW, level::INFO, "Paid"),
    ]);
    store.erase("Refused");
    assert_eq!(pick_all(&store.trace(4), ["label"]), [json!([""])]);
}

#[test]
fn a_trace_shows_while_its_error_is_erased() {
    let mut store = Store::new();
    store.receive(vec![refusal(NOW)]);
    // As the trace sees it, once it has found the entry.
    let day = store.files.write_day(NOW / DAY).unwrap();
    day.execute_batch("DELETE FROM failure").unwrap();
    let event = pick_all(&store.trace(NOW), ["label", "status", "exception_class"]);
    assert_eq!(event, [json!(["GET /1", 500, ""])]);
}

#[test]
fn an_interrupted_erasure_starts_again() {
    let mut store = Store::new();
    store.receive(vec![refusal(NOW)]);
    store.now += DAY;
    store.receive(vec![
        logged(NOW, NOW, level::INFO, CUSTOMER),
        line(NOW, NOW, level::INFO, CUSTOMER),
    ]);
    let id = store.issue_of("Refused");
    let held = store.files.write_day(store.now / DAY).unwrap();
    held.execute_batch("BEGIN IMMEDIATE").unwrap();
    assert!(erase_issue(&store.files, store.now, id).is_err());
    held.execute_batch("ROLLBACK").unwrap();
    store.erase("Refused");
    assert_eq!(store.files_with(CUSTOMER), NOWHERE);
}

#[test]
fn an_erased_text_leaves_the_files_once_nothing_reads_them() {
    for opened in [
        |files: &Files| files.read_day(NOW / DAY),
        Files::read_durable,
    ] {
        let mut store = Store::new();
        store.receive(named(NOW));
        let read = opened(&store.files).unwrap();
        read.execute_batch("BEGIN; SELECT count(*) FROM entry")
            .unwrap();
        assert!(erase_issue(&store.files, store.now, store.issue_of("Refused")).unwrap());
        assert!(store.files.clean().is_err());
        read.execute_batch("ROLLBACK").unwrap();
        store.files.clean().unwrap();
        assert_eq!(store.files_with(CUSTOMER), NOWHERE);
    }
}

#[test]
fn an_erasure_ends_once_the_disk_has_room_again() {
    let mut store = Store::new();
    store.receive(named(NOW));
    let kept_free = std::mem::replace(&mut store.files.kept_free, u128::MAX / 2);
    assert!(erase_issue(&store.files, store.now, store.issue_of("Refused")).unwrap());
    let error = store.files.clean().unwrap_err();
    assert!(error.to_string().contains("MiB free"), "{error:#}");
    store.files.kept_free = kept_free;
    store.files.clean().unwrap();
    assert_eq!(store.files_with(CUSTOMER), NOWHERE);
}

#[test]
fn the_checkpoints_of_the_reception_do_not_keep_an_erased_text() {
    let mut store = Store::new();
    for n in 0..20 {
        store.receive(named(NOW + n));
    }
    assert!(erase_issue(&store.files, store.now, store.issue_of("Refused")).unwrap());
    let is_over = AtomicBool::new(false);
    thread::scope(|scope| {
        for _ in 0..3 {
            scope.spawn(|| {
                let day = store.files.write_day(NOW / DAY).unwrap();
                while !is_over.load(Ordering::Relaxed) {
                    day.execute_batch("PRAGMA wal_checkpoint").unwrap();
                }
            });
        }
        let cleaned = store.files.clean();
        is_over.store(true, Ordering::Relaxed);
        cleaned.unwrap();
    });
    assert_eq!(store.files_with(CUSTOMER), NOWHERE);
}

const PERSON: u64 = 0xfeed_beef_0123_4567;

/// What this user did.
fn by(user: u64, events: Vec<Event>) -> Vec<Event> {
    let signed = |event: Event| Event {
        user: if event.is_detail() || event.kind == Kind::Line {
            0
        } else {
            user
        },
        ..event
    };
    events.into_iter().map(signed).collect()
}

impl Store {
    fn erase_person(&self) -> bool {
        {
            let erased = erase_user(&self.files, self.now, PERSON).unwrap();
            self.files.clean().unwrap();
            erased
        }
    }

    /// The files that hold this fingerprint, as a number or as a text.
    fn files_about(&self, user: u64) -> Vec<PathBuf> {
        let number = user.to_be_bytes();
        let text = user.cast_signed().to_string();
        let mut files = self.every_file();
        files.retain(|path| {
            let file = std::fs::read(path).unwrap();
            file.windows(8).any(|bytes| bytes == number) || holds(path, &text)
        });
        files
    }
}

#[test]
fn an_erased_user_leaves_nothing_in_any_file() {
    let mut store = Store::new();
    store.now -= DAY;
    let order = |at: u64, user, text: &str| {
        let request = vec![
            Event {
                trace_id: at,
                ..entry(at, 7)
            },
            logged(at, at, level::INFO, text),
        ];
        by(user, request)
    };
    store.receive(
        [
            by(PERSON, named(store.now - 9)),
            order(store.now - 8, PERSON, CUSTOMER),
            order(store.now - 7, 2, "Order of somebody else"),
        ]
        .concat(),
    );
    store.now += DAY;
    store.receive(by(PERSON, named(store.now)));
    assert!(store.files_about(PERSON).len() >= 3);

    assert!(store.erase_person());
    assert_eq!(store.files_about(PERSON), NOWHERE);
    assert_eq!(store.files_with(CUSTOMER), NOWHERE);
    assert_eq!(store.log_of(""), ["Order of somebody else"]);
    assert!(store.trace(NOW).is_empty());
    assert_eq!(store.trace(NOW - DAY - 7).len(), 2);
    // What was counted stays.
    assert_eq!(store.total(Curve::Routes, None, Period::Week), 4);
    assert!(!store.erase_person());
}

#[test]
fn an_issue_of_everyone_forgets_one_user_and_what_they_made_it_say() {
    let mut store = Store::new();
    let met = |at, user, text: &str| {
        let refusal = error(at, ["Refused", text, &format!("app/A.php:1 {text}")]);
        by(user, vec![refusal])
    };
    store.now -= DAY;
    store.receive(
        [
            met(store.now, 2, "Order of Bo"),
            met(store.now - 5, 3, "Order of Cy"),
        ]
        .concat(),
    );
    let first = store.now;
    store.now += DAY;
    store.receive(met(NOW, PERSON, CUSTOMER));
    let names = ["message", "stack", "trace_id", "hits", "users"];
    let issue = |store: &Store| {
        let page = store.page(store.issue_of("Refused").into(), Period::Week);
        let page = page.unwrap();
        let occurrences = page["occurrences"].as_array().unwrap().len();
        (pick(&page["issue"], names), occurrences)
    };
    assert_eq!(issue(&store).0[0], CUSTOMER);

    assert!(store.erase_person());
    let trace = first.to_string();
    let left = json!(["Order of Bo", "app/A.php:1 Order of Bo", trace, 3, 3]);
    assert_eq!(issue(&store), (left, 2));
    assert_eq!(store.files_about(PERSON), NOWHERE);
    assert_eq!(store.files_with(CUSTOMER), NOWHERE);
    // The next occurrence speaks again for the issue, and its user is one more.
    store.receive(met(NOW + 1, 4, "Order of Di"));
    assert_eq!(issue(&store).0[0], "Order of Di");
    assert_eq!(issue(&store).0[4], 4);
}

#[test]
fn an_issue_older_than_its_traces_forgets_a_user() {
    let mut store = Store::new();
    store.receive(by(PERSON, named(NOW)));
    store.now += 30 * DAY;
    store.refresh();
    assert!(store.erase_person());
    assert_eq!(store.files_about(PERSON), NOWHERE);
    assert_eq!(store.files_with(CUSTOMER), NOWHERE);
    let names = ["message", "trace_id", "users"];
    assert_eq!(
        pick_all(&store.issues(State::Todo), names),
        [json!(["", null, 1])]
    );
}

#[test]
fn an_issue_that_no_longer_writes_down_its_users_forgets_what_one_of_them_did() {
    let mut store = Store::new();
    let met = |at, user| by(user, vec![refusal(at)]);
    store.receive((1..=299).flat_map(|user| met(NOW - 9, user)).collect());
    // The list has the lowest numbers: this one is not among them.
    let refusal = error(NOW, ["Refused", CUSTOMER, "app/A.php:1"]);
    store.receive(by(300, vec![refusal]));
    assert!(erase_user(&store.files, store.now, 300).unwrap());
    store.files.clean().unwrap();
    assert_eq!(store.files_with(CUSTOMER), NOWHERE);
    let names = ["message", "users", "hits"];
    let left = [json!(["no", 101, 300])];
    assert_eq!(pick_all(&store.issues(State::Todo), names), left);
}

#[test]
fn an_issue_shows_the_last_kept_trace_of_somebody_else() {
    let mut store = Store::new();
    let met = |at, user, text| by(user, vec![error(at, ["Refused", text, "app/A.php:1"])]);
    let days = [
        met(NOW - 3 * DAY, 2, "the oldest"),
        [
            met(NOW - 2 * DAY - 9, 2, "the one before"),
            met(NOW - 2 * DAY, 3, "the last"),
        ]
        .concat(),
        met(NOW - DAY, 4, "without its trace"),
        met(NOW, PERSON, CUSTOMER),
    ];
    for (ago, mut events) in (0..4).rev().zip(days) {
        store.now = NOW - ago * DAY;
        if ago == 1 {
            events[0].flags &= !KEPT;
        }
        store.receive(events);
    }
    assert!(store.erase_person());
    let trace = (NOW - 2 * DAY).to_string();
    let names = ["message", "trace_id"];
    let left = [json!(["the last", trace])];
    assert_eq!(pick_all(&store.issues(State::Todo), names), left);
}

#[test]
fn the_trace_of_a_clock_ahead_gives_way_to_the_next_one() {
    let mut store = Store::new();
    let ahead = error(NOW + 3 * DAY, ["Refused", "ahead", "app/A.php:1"]);
    store.receive([by(2, vec![ahead]), by(PERSON, vec![refusal(NOW)])].concat());
    assert!(store.erase_person());
    store.receive(by(2, vec![refusal(NOW)]));
    let trace = NOW.to_string();
    let left = [json!([trace])];
    assert_eq!(pick_all(&store.issues(State::Todo), ["trace_id"]), left);
}

#[test]
fn a_repeated_query_forgets_a_user() {
    let mut store = Store::new();
    let seen = |at, user| {
        let request = Event {
            trace_id: at,
            ..repeated(at)
        };
        by(user, vec![request])
    };
    store.receive(
        (1..=5)
            .flat_map(|n| seen(NOW - n, 2))
            .chain(seen(NOW, PERSON))
            .collect(),
    );
    assert!(store.erase_person());
    assert_eq!(store.files_about(PERSON), NOWHERE);
    let names = ["type", "trace_id", "hits", "users"];
    let trace = (NOW - 1).to_string();
    let left = [json!(["n_plus_one", trace, 6, 2])];
    assert_eq!(pick_all(&store.issues(State::Todo), names), left);
}

#[test]
fn an_interrupted_erasure_of_a_user_starts_again() {
    let mut store = Store::new();
    store.receive(by(PERSON, named(NOW)));
    let held = store.files.write_day(NOW / DAY).unwrap();
    held.execute_batch("BEGIN IMMEDIATE").unwrap();
    assert!(erase_user(&store.files, store.now, PERSON).is_err());
    held.execute_batch("ROLLBACK").unwrap();
    assert!(store.erase_person());
    assert_eq!(store.files_about(PERSON), NOWHERE);
    assert_eq!(store.files_with(CUSTOMER), NOWHERE);
}
