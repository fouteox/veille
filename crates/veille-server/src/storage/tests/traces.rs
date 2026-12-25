use super::*;

#[test]
fn a_trace_tells_where_each_entry_comes_from() {
    let mut store = Store::new();
    let request = Event {
        user: 0xab,
        ..from_source(entry(NOW - 9, 7), ["", "web-1", "4f1c"])
    };
    let sent = Event {
        attempt: 2,
        waited_us: u64::MAX,
        user: u64::MAX,
        ..from_source(job(entry(NOW - 8, 7)), ["high", "web-1", "4f1c"])
    };
    // Two writes: the same source is only stored once.
    store.insert(vec![request.clone(), sent]);
    store.insert(vec![request]);
    let names = [
        "kind",
        "user",
        "attempt",
        "waited_us",
        "queue",
        "server",
        "release",
    ];
    let page = json!(["request", "00000000000000ab", 0, 0, "", "web-1", "4f1c"]);
    let job = json!(["job", "f".repeat(16), 2, u64::MAX, "high", "web-1", "4f1c"]);
    assert_eq!(pick_all(&store.trace(9), names), [page.clone(), page, job]);
    let day = store.files.read_day(NOW / DAY).unwrap();
    let count = day.query_row("SELECT count(*) FROM source", [], |row| row.get(0));
    assert_eq!(count, Ok(2));
}

#[test]
fn an_event_shows_all_that_is_known() {
    let mut store = Store::new();
    let repeated = Event {
        entry_id: u64::MAX,
        query_count: 3,
        query_us: 30,
        repeat_max: 2,
        repeat_key: u64::MAX,
        ..refusal(NOW)
    };
    store.insert(vec![repeated]);
    assert_eq!(
        store.trace(NOW),
        [
            json!({"entry_id": u64::MAX.to_string(), "start_us": NOW * 1_000_000, "kind": "request",
            "key": "1", "status": 500, "duration_us": 1000, "flags": FAILED,
            "query_count": 3, "query_us": 30, "repeat_max": 2, "repeat_key": u64::MAX.to_string(),
            "http_count": 0, "http_us": 0, "attempt": 0, "waited_us": 0, "user": null,
            "label": "GET /1", "exception_class": "Refused", "message": "no", "stack": "app/A.php:1",
            "queue": "", "server": "", "release": "", "issues": []})
        ]
    );
}

#[test]
fn a_trace_leads_to_the_issues_of_its_entries() {
    let mut store = Store::new();
    let sent = |event| Event {
        trace_id: 9,
        ..event
    };
    let failed = Event {
        repeat_max: 5,
        repeat_key: 9,
        duration_us: 2_000_000,
        ..sent(refusal(NOW - 3))
    };
    store.receive(vec![
        failed.clone(),
        sent(query(NOW - 3, 9)),
        sent(job(error(NOW - 2, ["Refused", "no", "app/A.php:1"]))),
        sent(entry(NOW - 1, 7)),
    ]);
    let issues = |store: &Store| {
        let entries = store.trace(9).into_iter();
        let issues = entries.map(|event| pick_all(event["issues"].as_array().unwrap(), ["type"]));
        issues.collect::<Vec<_>>()
    };
    let named = |types: &[&str]| types.iter().map(|name| json!([name])).collect::<Vec<_>>();
    // Once, neither the slowness nor the repeated query is an issue.
    let [exception, failure] = [named(&["exception"]), named(&["failure"])];
    assert_eq!(issues(&store), [exception, failure.clone(), vec![], vec![]]);
    store.receive(vec![failed; 4]);
    let all = named(&["exception", "slow_request", "n_plus_one"]);
    let first = vec![all; 5];
    assert_eq!(
        issues(&store),
        [first, vec![failure, vec![], vec![]]].concat()
    );

    // Each number opens the page of this issue, whatever was decided about it.
    let request = &store.trace(9)[0]["issues"];
    store.choose(Choice::Resolved);
    assert_eq!(&store.trace(9)[0]["issues"], request);
    for issue in request.as_array().unwrap() {
        let id = issue["id"].as_u64().unwrap().try_into().unwrap();
        let page = store.reader().issue(id, Period::Day).unwrap().unwrap();
        let page = serde_json::from_str::<Value>(page.issue.get()).unwrap();
        assert_eq!(page["type"], issue["type"]);
    }
}

#[test]
fn a_trace_gathers_its_entries_and_details_across_days() {
    let mut store = Store::new();
    let sent = |entry_id, event| Event {
        trace_id: u64::MAX,
        entry_id,
        ..event
    };
    let again = Event {
        label: String::new(),
        ..query(NOW + 2, 9)
    };
    store.insert(vec![
        sent(5, entry(NOW, 7)),
        sent(5, query(NOW + 1, 9)),
        sent(5, again),
        sent(6, query(NOW + 1, 9)),
        entry(NOW, 8),
    ]);
    // The job leaves the next day.
    store.now += DAY;
    store.insert(vec![sent(6, refusal(NOW + DAY))]);
    assert_eq!(
        pick_all(
            &store.trace(u64::MAX),
            ["entry_id", "kind", "key", "label", "message"]
        ),
        [
            json!(["5", "request", "7", "GET /7", ""]),
            json!(["6", "request", "1", "GET /1", "no"]),
            json!(["5", "query", "9", "select 9", ""]),
            json!(["6", "query", "9", "select 9", ""]),
            json!(["5", "query", "9", "", ""]),
        ]
    );
    assert!(store.trace(12345).is_empty());
}

#[test]
fn a_long_trace_keeps_its_entries_and_stays_readable() {
    let mut store = Store::new();
    let details = (0..2500).map(|n| Event {
        start_us: NOW * 1_000_000 + n,
        label: "x".repeat(12_000),
        ..query(NOW, n + 100)
    });
    store.insert(details.chain([entry(NOW + 60, 7)]).collect());
    let events = store.trace(9);
    assert_eq!(events.len(), 2001);
    assert_eq!(events[0]["label"], "GET /7");
    let named = events.iter().filter(|event| event["label"] != "").count();
    assert_eq!(named, 1 + 700_000 / 12_000);
}

#[test]
fn long_names_of_queues_and_servers_do_not_make_a_trace_unreadable() {
    let mut store = Store::new();
    let names = ["f", "s", "v"].map(|name| name.repeat(255));
    let sent = |n| Event {
        start_us: NOW * 1_000_000 + n,
        ..from_source(job(entry(NOW, 7)), names.each_ref().map(String::as_str))
    };
    store.insert((0..2100).map(sent).collect());
    let events = store.trace(9);
    assert_eq!(events.len(), 2001);
    let size = Value::from(events.clone()).to_string().len();
    assert!(size < 2 << 20, "{size}");
    assert_eq!(events[0]["server"], names[1]);
}

#[test]
fn the_lines_of_the_log_follow_the_entries_without_any_sum() {
    let mut store = Store::new();
    store.insert(vec![
        refusal(NOW),
        line(NOW - 2, NOW, level::WARNING, "Stock is low, one left"),
        line(NOW - 1, NOW, level::EMERGENCY, "No stock"),
        Event {
            trace_id: NOW,
            ..query(NOW - 3, 9)
        },
    ]);
    assert_eq!(
        pick_all(&store.trace(NOW), ["kind", "status", "label"]),
        [
            json!(["request", 500, "GET /1"]),
            json!(["log", 300, "Stock is low, one left"]),
            json!(["log", 599, "No stock"]),
            json!(["query", 200, "select 9"]),
        ]
    );
    let day = store.files.read_day(NOW / DAY).unwrap();
    let sums = "SELECT json_group_array(kind) FROM (SELECT DISTINCT kind FROM minute)";
    let sums = day.query_row(sums, [], |row| row.get::<_, String>(0));
    assert_eq!(sums.unwrap(), "[0,1,4]");
}
