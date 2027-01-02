//! The page of an issue.
use super::{
    issues::{TIMEOUT, other_job, repeated},
    *,
};

impl Store {
    fn page(&self, id: u64, period: Period) -> Option<Value> {
        let page = self.reader().issue(id.try_into().unwrap(), period).unwrap();
        page.map(|page| serde_json::from_slice(&serde_json::to_vec(&page).unwrap()).unwrap())
    }
}

#[test]
fn the_page_of_an_issue_shows_its_own_occurrences_and_no_other() {
    let mut store = Store::new();
    store.receive(vec![
        from_source(refusal(NOW - 90), ["", "web-1", "v1"]),
        // The same exception, elsewhere and in other words.
        from_source(
            job(Event {
                status: 200,
                ..error(NOW - 30, ["Refused", "never", "app/A.php:9"])
            }),
            ["", "web-1", "v2"],
        ),
        error(NOW - 20, ["Refused", "no", "app/B.php:1"]),
        job(error(NOW - 10, TIMEOUT)),
        other_job(error(NOW - 5, TIMEOUT)),
        entry(NOW, 7),
    ]);
    store.receive(vec![slow(NOW); 5]);
    let sampled = Event {
        flags: 0,
        ..repeated(NOW - 39)
    };
    store.receive([vec![repeated(NOW - 40); 4], vec![sampled]].concat());
    let id = |issue_type: &str, label: &str| {
        let issues = store.issues(State::Todo);
        let mut issues = issues.iter();
        let issue = issues.find(|issue| issue["label"] == label && issue["type"] == issue_type);
        issue.unwrap()["id"].as_u64().unwrap()
    };
    // The errors first, however recent the others are.
    let types = [
        "failure",
        "failure",
        "exception",
        "exception",
        "slow_request",
        "n_plus_one",
    ];
    let shown = pick_all(&store.issues(State::Todo), ["type"]);
    assert_eq!(shown, types.map(|name| json!([name])));
    let page = |id| store.page(id, Period::Day).unwrap();
    let occurrences = |id, names: [&str; 3]| {
        let page = page(id);
        pick_all(page["occurrences"].as_array().unwrap(), names)
    };

    let refused = id("exception", "App\\Jobs\\Send");
    let found = page(refused);
    // The same issue as in the list, which leaves the stacks out.
    let mut listed = found["issue"].clone();
    assert_eq!(listed["stack"], "app/A.php:9");
    listed["stack"] = "".into();
    assert!(store.issues(State::Todo).contains(&listed));
    assert_eq!(
        occurrences(refused, ["label", "message", "release"]),
        [
            json!(["App\\Jobs\\Send", "never", "v2"]),
            json!(["GET /1", "no", "v1"]),
        ]
    );
    assert_eq!(
        found["occurrences"][1],
        json!({"occurred_at": "2024-10-04T10:28:30Z", "kind": "request", "label": "GET /1", "message": "no",
            "status": 500, "flags": FAILED, "duration_us": 1000, "repeats": 0, "attempt": 0, "waited_us": 0,
            "queue": "", "server": "web-1", "release": "v1", "trace_id": (NOW - 90).to_string()})
    );
    assert_eq!(
        occurrences(
            id("failure", "App\\Jobs\\Send"),
            ["label", "message", "status"]
        ),
        [json!(["App\\Jobs\\Send", "too long", 500])]
    );
    assert_eq!(
        occurrences(
            id("slow_request", "GET /7"),
            ["duration_us", "repeats", "message"]
        ),
        vec![json!([2_000_000, 0, ""]); 5]
    );
    let again = id("n_plus_one", "GET /7");
    assert_eq!(
        occurrences(again, ["repeats", "kind", "status"]),
        vec![json!([5, "request", 200]); 5]
    );
    // Null: a trace that is not kept.
    assert_eq!(
        occurrences(again, ["occurred_at", "flags", "trace_id"])[..2],
        [
            json!(["2024-10-04T10:29:21Z", 0, null]),
            json!(["2024-10-04T10:29:20Z", KEPT, "9"]),
        ]
    );

    // The chart counts the same occurrences.
    let total = |id, period| store.total(Curve::Issues, Some(id), period);
    assert_eq!(total(refused, Period::Day), 2);
    assert_eq!(total(again, Period::Hour), 5);
    assert_eq!(store.page(99, Period::Day), None);
}

#[test]
fn the_page_of_an_issue_outlives_its_occurrences() {
    let mut store = Store::new();
    store.receive((0..25).map(|n| refusal(NOW - n)).collect());
    let count = |page: &Value| page["occurrences"].as_array().unwrap().len();
    let page = |store: &Store, period| store.page(1, period).unwrap();
    assert_eq!(count(&page(&store, Period::Hour)), 20);
    store.choose(Choice::Resolved);
    let resolved = page(&store, Period::Hour);
    assert_eq!(resolved["issue"]["state"], "resolved");
    store.now += 8 * DAY;
    store.refresh();
    let late = page(&store, Period::Month);
    assert_eq!((count(&late), &late["issue"]["hits"]), (0, &json!(25)));
    assert_eq!(late["issue"]["trace_id"], Value::Null);
}

#[test]
fn the_page_of_an_error_shows_what_was_logged_before_its_last_occurrence() {
    let mut store = Store::new();
    let of = |entry_id, event| Event { entry_id, ..event };
    let log = |store: &Store, id| {
        let page = store.page(id, Period::Hour).unwrap();
        pick_all(page["log"].as_array().unwrap(), ["level", "message", "cut"])
    };
    store.receive(vec![
        of(1, refusal(NOW - 90)),
        of(1, line(NOW - 91, NOW - 90, level::INFO, "Older")),
    ]);
    assert_eq!(log(&store, 1), [json!([200, "Older", false])]);
    // Another error of the same trace has its own lines.
    let last = |event| Event {
        trace_id: NOW,
        ..event
    };
    let mut truncated = line(NOW - 6, NOW, level::ERROR, "No stock");
    truncated.flags |= flag::CUT_TEXT;
    store.receive(vec![
        of(4, last(refusal(NOW - 20))),
        of(4, line(NOW - 21, NOW, level::INFO, "The time before")),
        of(2, last(error(NOW - 9, ["Refused", "no", "app/B.php:1"]))),
        of(2, line(NOW - 12, NOW, level::INFO, "Elsewhere")),
        of(3, last(refusal(NOW - 5))),
        // The threads of an entry may write them in any order.
        of(3, truncated),
        of(3, last(query(NOW - 10, 9))),
        of(3, last(http(NOW, "api.test", 500))),
        of(3, line(NOW - 11, NOW, level::WARNING, "Stock is low")),
    ]);
    let lines = [
        json!([300, "Stock is low", false]),
        json!([400, "No stock", true]),
    ];
    assert_eq!(log(&store, 1), lines);
    assert_eq!(log(&store, 2), [json!([200, "Elsewhere", false])]);
    // The period of the page changes the occurrences, not the last one.
    store.now += 2 * HOUR;
    assert_eq!(log(&store, 1), lines);
}

#[test]
fn the_lines_before_an_error_show_their_data_when_the_whole_log_is_sent() {
    let mut store = Store::new();
    let cut = |event| Event {
        flags: DETAIL | flag::CUT_TEXT,
        ..event
    };
    let before = |ago, text| line(NOW - ago, NOW, level::INFO, text);
    let whole = |ago, text| logged(NOW - ago, NOW, level::INFO, text);
    let sent = [
        refusal(NOW),
        before(9, "Order paid"),
        before(8, "Order paid"),
        // In Go and Rust, the error that a line holds ends its text.
        before(7, "Not paid: no stock"),
        before(5, "Lost"),
        before(4, "Same time"),
        before(4, "Same time"),
    ];
    let of_one = |event| Event {
        entry_id: 1,
        ..event
    };
    store.receive(sent.map(of_one).into());
    let log = |store: &Store| {
        let page = store.page(1, Period::Hour).unwrap();
        let lines = page["log"].as_array().unwrap().iter();
        let lines = lines.map(|line| match &line["whole"] {
            Value::Null => line["message"].clone(),
            whole => {
                assert_eq!(whole["start_us"], line["start_us"]);
                json!([line["message"], whole["message"], whole["cut"]])
            }
        });
        lines.collect::<Vec<_>>()
    };
    let alone = [
        "Order paid",
        "Order paid",
        "Not paid: no stock",
        "Lost",
        "Same time",
        "Same time",
    ];
    assert_eq!(log(&store), alone);

    let lines = [
        of_one(whole(10, "Before those of the error order=7")),
        of_one(whole(9, "Order paid order=1")),
        of_one(cut(whole(8, "Order paid order=2"))),
        of_one(whole(7, "Not paid order=3 err=no stock")),
        // Another trace, then another entry.
        of_one(logged(NOW - 5, 1, level::INFO, "Lost order=6")),
        whole(5, "Lost order=6"),
        // Nothing tells which one is which.
        of_one(whole(4, "Same time order=4")),
        of_one(whole(4, "Same time order=5")),
    ];
    // Each one in its own block, to read none too few.
    for line in lines {
        store.insert(vec![line]);
    }
    let shown = [
        json!(["Order paid", "Order paid order=1", false]),
        json!(["Order paid", "Order paid order=2", true]),
        json!(["Not paid: no stock", "Not paid order=3 err=no stock", false]),
        json!("Lost"),
        json!("Same time"),
        json!("Same time"),
    ];
    assert_eq!(log(&store), shown);

    // The file is damaged, but it still has the error and its lines.
    let day = store.files.write_day(NOW / DAY).unwrap();
    day.execute_batch("ALTER TABLE line RENAME COLUMN block TO lost")
        .unwrap();
    assert_eq!(log(&store), alone);
}

#[test]
fn the_data_of_a_line_written_before_midnight_follow_an_error_after_it() {
    let midnight = (NOW / DAY + 1) * DAY;
    let mut store = Store::new();
    let of_one = |event| Event {
        entry_id: 1,
        ..event
    };
    for (now, event) in [
        (
            midnight - 1,
            logged(midnight - 1, midnight, level::INFO, "Paid order=1"),
        ),
        (
            midnight + 1,
            logged(midnight + 1, midnight, level::INFO, "Sent order=1"),
        ),
    ] {
        store.now = now;
        store.insert(vec![of_one(event)]);
    }
    store.receive(vec![
        of_one(refusal(midnight)),
        of_one(line(midnight - 1, midnight, level::INFO, "Paid")),
        of_one(line(midnight + 1, midnight, level::INFO, "Sent")),
    ]);
    let page = store.page(1, Period::Hour).unwrap();
    let lines = page["log"].as_array().unwrap().iter();
    let lines = lines.map(|line| &line["whole"]["message"]);
    assert!(lines.eq(["Paid order=1", "Sent order=1"]));
}

#[test]
fn the_page_of_an_error_reads_a_limited_log() {
    let mut store = Store::new();
    let of = |entry_id, event| Event { entry_id, ..event };
    let refused = |at| Event {
        trace_id: NOW,
        ..refusal(at)
    };
    // The text comes after the first line, which could be lost.
    let mut lines = (0..30).map(|n| line(NOW - 50 + n, NOW, level::INFO, "Retry"));
    let unnamed = lines.next().map(|line| Event {
        label: String::new(),
        ..line
    });
    let failure = of(1, refused(NOW - 9));
    let sent = iter::once(failure)
        .chain(unnamed)
        .chain(lines)
        .map(|event| of(1, event));
    store.receive(sent.collect());
    let log = |store: &Store| {
        let page = store.page(1, Period::Hour).unwrap();
        pick_all(page["log"].as_array().unwrap(), ["message"])
    };
    assert_eq!(log(&store), vec![json!(["Retry"]); MAX_LOG_LINES]);

    // Two entries that take turns make as many blocks as details.
    let turns = (0..1001).flat_map(|n| {
        let query = |entry_id, key| Event {
            trace_id: NOW,
            ..of(entry_id, query(NOW - 8, key))
        };
        [query(2, n), query(3, n)]
    });
    let mut events = vec![of(2, refused(NOW - 7))];
    events.extend(turns);
    events.push(of(2, line(NOW - 8, NOW, level::INFO, "Too far")));
    store.receive(events);
    assert_eq!(log(&store), Vec::<Value>::new());
}

#[test]
fn an_issue_without_an_error_has_no_log() {
    let mut store = Store::new();
    store.receive(vec![
        repeated(NOW - 40),
        repeated(NOW - 30),
        repeated(NOW - 20),
        repeated(NOW - 10),
        Event {
            status: 500,
            ..repeated(NOW)
        },
        line(NOW - 1, 9, level::INFO, "Refused"),
    ]);
    let issues = store.issues(State::Todo);
    let logs = issues.iter().map(|issue| {
        let page = store.page(issue["id"].as_u64().unwrap(), Period::Day);
        let lines = page.unwrap()["log"].as_array().unwrap().len();
        json!([issue["type"], lines])
    });
    let logs = logs.collect::<Vec<_>>();
    assert_eq!(logs, [json!(["failure", 1]), json!(["n_plus_one", 0])]);
}

#[test]
fn every_ordinary_issue_is_listed() {
    let mut store = Store::new();
    let other = |n: u64| error(NOW, ["Refused", "no", &format!("app/{n}.php:1")]);
    store.receive((0..1500).map(other).collect());
    assert_eq!(store.issues(State::Todo).len(), 1500);
}

/// Whoever writes to the socket can send many of them: without the list, nobody could resolve them.
#[test]
fn a_list_of_issues_with_the_longest_texts_is_cut_and_says_so() {
    let mut store = Store::new();
    let quotes = |count| "\"".repeat(count);
    let huge = |n: u64| Event {
        label: quotes(4096),
        ..error(
            NOW,
            [
                &quotes(255),
                &quotes(1024),
                &format!("{n}.php:1\n{}", quotes(8000)),
            ],
        )
    };
    let list = |store: &Store| {
        let list = store.reader().issues(State::Todo).unwrap();
        (list.issues.len(), list.more)
    };
    store.receive((0..200).map(huge).collect());
    assert_eq!(list(&store), (200, false));
    store.receive((200..600).map(huge).collect());
    let (shown, more) = list(&store);
    assert!(shown > 300 && more, "{shown}");
}
