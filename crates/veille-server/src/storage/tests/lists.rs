use super::*;

#[test]
fn routes_count_every_request_of_the_last_day() {
    let mut store = Store::new();
    let mut events = vec![entry(THIS_HOUR, 7); 18];
    // The first whole hour of the 24.
    events.push(entry(THIS_HOUR - 23 * HOUR, 7));
    events.push(Event {
        status: 503,
        duration_us: 80_000,
        ..entry(THIS_HOUR + 60, 7)
    });
    events.push(Event {
        trace_id: u64::MAX,
        ..entry(THIS_HOUR - 2 * HOUR, 8)
    });
    // Just before the first quarter of the 24 hours, then in the future.
    events.push(entry(NOW - DAY - 1, 8));
    events.push(entry(NOW + 60, 8));
    store.insert(events);
    let check = |rows: Vec<Value>| {
        assert_eq!(rows.len(), 2, "{rows:?}");
        near(&rows[0]["p95_us"], 1000.0);
        let shown = pick_all(&rows, ["kind", "key", "label", "hits", "failures"]);
        assert_eq!(shown[0], json!(["request", "7", "GET /7", 20, 1]));
        assert_eq!(shown[1], json!(["request", "8", "GET /8", 1, 0]));
        assert_eq!(rows[1]["trace_id"], u64::MAX.to_string());
    };
    check(store.list(List::Routes));
    // The computed hours give the same answer as their minutes.
    store.refresh();
    assert_eq!(store.closed, THIS_HOUR);
    check(store.list(List::Routes));
}

#[test]
fn a_minute_adds_up_what_every_write_brings() {
    let mut store = Store::new();
    for duration_us in [80_000, 1000] {
        store.insert(vec![Event {
            duration_us,
            ..entry(THIS_HOUR, 7)
        }]);
    }
    let route = &store.list(List::Routes)[0];
    near(&route["p95_us"], 80_000.0);
    assert_eq!(route["mean_us"], 40_500.0);
}

#[test]
fn the_slowest_route_is_first_however_few_requests_it_takes() {
    let mut store = Store::new();
    let busy = (1..=5000).flat_map(|key| vec![entry(THIS_HOUR, key); 2]);
    let slow = Event {
        duration_us: 80_000,
        ..entry(THIS_HOUR, 9999)
    };
    store.insert(busy.chain([slow]).collect());
    for _ in 0..2 {
        let routes = store.list(List::Routes);
        assert_eq!((routes.len(), &routes[4999]["hits"]), (5000, &json!(2)));
        assert_eq!(store.list(List::SlowRoutes)[0]["label"], "GET /9999");
        store.refresh();
    }
}

#[test]
fn a_route_tells_how_many_requests_it_refused() {
    let mut store = Store::new();
    let answer = |at, status| Event {
        status,
        ..entry(at, 7)
    };
    store.insert(vec![
        answer(THIS_HOUR - 60, 404),
        answer(THIS_HOUR - 60, 404),
        answer(THIS_HOUR, 400),
        answer(THIS_HOUR, 499),
        answer(THIS_HOUR, 200),
        answer(THIS_HOUR, 302),
        answer(THIS_HOUR, 500),
        // A page shown after the response, and a job with an odd status: none has refused.
        Event {
            flags: KEPT | flag::COUNTED,
            ..answer(THIS_HOUR, 404)
        },
        Event {
            kind: Kind::Job,
            ..answer(THIS_HOUR, 404)
        },
        entry(THIS_HOUR, 8),
    ]);
    // The minutes, then the hours.
    for _ in 0..2 {
        let names = [
            "hits",
            "failures",
            "client_errors",
            "client_errors_by_status",
        ];
        assert_eq!(
            pick_all(&store.list(List::Routes), names),
            [
                json!([7, 1, 4, {"400": 1, "404": 2, "499": 1}]),
                json!([1, 0, 0, {}])
            ]
        );
        assert_eq!(store.list(List::Jobs)[0]["client_errors"], 0);
        store.refresh();
    }
}

#[test]
fn a_robot_that_tries_thousands_of_addresses_adds_one_row_a_minute() {
    let mut store = Store::new();
    let robot = (0..3000).map(|n| Event {
        status: 404,
        trace_id: n + 1,
        // The agent gives the same name to every address without a route.
        label: "HTTP (unmatched route)".into(),
        ..entry(THIS_HOUR + n % 120, 9)
    });
    store.insert(robot.collect());
    let day = store.files.read_day(NOW / DAY).unwrap();
    let rows = "SELECT count(*) FROM minute WHERE kind BETWEEN 400 AND 499";
    assert_eq!(day.query_row(rows, [], |row| row.get(0)), Ok(2));
    let rows = store.list(List::Routes);
    assert_eq!((rows.len(), &rows[0]["client_errors"]), (1, &json!(3000)));
}

#[test]
fn jobs_and_tasks_are_counted_apart_from_routes_and_from_each_other() {
    let mut store = Store::new();
    let quarter = THIS_HOUR - 15 * MINUTE;
    // A scheduled task has the name of the job it launches.
    let task = Event {
        kind: Kind::Task,
        ..job(entry(THIS_HOUR - 60, 7))
    };
    store.insert(vec![
        job(entry(THIS_HOUR - 60, 7)),
        Event {
            status: 500,
            duration_us: 3000,
            ..job(entry(THIS_HOUR - 60, 7))
        },
        // Successful, but it reported an exception.
        Event {
            flags: FAILED,
            duration_us: 5000,
            ..job(entry(THIS_HOUR, 7))
        },
        task,
        entry(THIS_HOUR, 7),
    ]);
    for _ in 0..2 {
        let rows = store.list(List::Jobs);
        assert_eq!(
            pick_all(&rows, ["kind", "hits", "failures", "mean_us"]),
            [json!(["job", 3, 2, 3000.0]), json!(["task", 1, 0, 1000.0])]
        );
        near(&rows[0]["p95_us"], 5000.0);
        assert_eq!(rows[0]["label"], "App\\Jobs\\Send");
        let points = |curve, key| store.points(curve, key, Period::Day);
        assert_eq!(
            points(Curve::Jobs, None),
            [(quarter, 3, 1), (THIS_HOUR, 1, 1)]
        );
        assert_eq!(
            points(Curve::RunsJob, Some(5)),
            [(quarter, 2, 1), (THIS_HOUR, 1, 1)]
        );
        assert_eq!(points(Curve::RunsTask, Some(5)), [(quarter, 1, 0)]);
        // The chart holds the requested name: the list may not go as far as it.
        let label = |curve, key| store.chart(curve, key, Period::Day)["label"].clone();
        assert_eq!(label(Curve::RunsJob, Some(5)), "App\\Jobs\\Send");
        assert_eq!(label(Curve::RunsJob, Some(6)), Value::Null);
        assert_eq!(label(Curve::Jobs, None), Value::Null);
        store.refresh();
    }
}

#[test]
fn a_background_task_counts_without_a_duration() {
    let mut store = Store::new();
    let task = |flags, duration_us| Event {
        kind: Kind::Task,
        flags,
        duration_us,
        ..entry(THIS_HOUR - 60, 7)
    };
    let names = ["hits", "mean_us"];
    store.insert(vec![task(KEPT | flag::BACKGROUND, 9)]);
    let row = store.list(List::Jobs).remove(0);
    assert_eq!(pick(&row, names), json!([1, null]));
    assert_eq!(row["p95_us"], Value::Null);
    store.insert(vec![task(KEPT, 1000)]);
    let rows = store.list(List::Jobs);
    assert_eq!(pick_all(&rows, names), [json!([2, 1000.0])]);
}

#[test]
fn a_command_counts_unless_a_scheduled_task_counts_it_already() {
    let mut store = Store::new();
    let command = |trace_id, flags| Event {
        kind: Kind::Command,
        trace_id,
        flags,
        label: "artisan report".into(),
        ..entry(THIS_HOUR - 60, 5)
    };
    let task = Event {
        kind: Kind::Task,
        trace_id: 2,
        ..entry(THIS_HOUR - 60, 7)
    };
    store.insert(vec![command(2, KEPT | flag::COUNTED), task]);
    let hits = |store: &Store| pick_all(&store.list(List::Jobs), ["kind", "hits"]);
    assert_eq!(hits(&store), [json!(["task", 1])]);
    let quarter = THIS_HOUR - 15 * MINUTE;
    assert_eq!(
        store.points(Curve::Jobs, None, Period::Day),
        [(quarter, 1, 0)]
    );
    // The trace shows the command and its name.
    let labels = pick_all(&store.trace(2), ["label"]);
    assert!(labels.contains(&json!(["artisan report"])));
    store.insert(vec![command(3, KEPT)]);
    assert_eq!(hits(&store), [json!(["command", 1]), json!(["task", 1])]);
    assert_eq!(
        store.points(Curve::RunsCommand, Some(5), Period::Day),
        [(quarter, 1, 0)]
    );
    // Neither does the page of the command show more runs than its chart.
    assert_eq!(
        pick_all(&store.runs(RunKind::Command, Order::Latest), ["trace_id"]),
        [json!(["3"])]
    );
}

#[test]
fn the_runs_of_a_job_can_be_read_by_date_by_error_and_by_duration() {
    let mut store = Store::new();
    let run = |at, trace_id, status, flags, duration_us| Event {
        status,
        duration_us,
        trace_id,
        flags,
        ..job(entry(at, 7))
    };
    // Received yesterday, then today: two files.
    store.now = NOW - DAY;
    store.insert(vec![
        run(NOW - DAY - 1000, 9, 200, KEPT, 9000),
        run(NOW - DAY, 1, 200, KEPT, 4000),
        run(NOW - 40_000, 2, 500, KEPT, 1000),
    ]);
    store.now = NOW;
    store.insert(vec![
        run(NOW - 30, u64::MAX, 200, 0, 5000),
        run(NOW - 20, 4, 200, FAILED, 2000),
        Event {
            kind: Kind::Task,
            ..run(NOW - 10, 5, 500, FAILED, 8000)
        },
        entry(NOW, 5),
        // Its run is above: this error came on its own.
        run(NOW - 5, 4, ERROR_ONLY, FAILED | flag::COUNTED, 0),
    ]);
    let traces = |rows: Vec<Value>| {
        let traces = rows.iter().map(|row| row["trace_id"].clone());
        Value::from_iter(traces)
    };
    let job_runs = |order| traces(store.runs(RunKind::Job, order));
    // Null: a known run whose trace is not kept.
    assert_eq!(job_runs(Order::Latest), json!(["4", null, "2", "1"]));
    assert_eq!(job_runs(Order::Errors), json!(["4", "2"]));
    assert_eq!(job_runs(Order::Longest), json!([null, "1", "4", "2"]));
    let reader = store.reader();
    let week = reader.runs(RunKind::Job, 5, Order::Longest, Period::Week);
    assert_eq!(to_rows(week.unwrap())[0]["trace_id"], "9");
    let task = store.runs(RunKind::Task, Order::Latest);
    assert_eq!(traces(task), json!(["5"]));
    let unknown = reader.runs(RunKind::Job, 9, Order::Latest, Period::Day);
    assert!(unknown.unwrap().is_empty());
    assert_eq!(
        store.runs(RunKind::Job, Order::Latest)[0],
        json!({"started_at": "2024-10-04T10:29:40Z", "kind": "job", "status": 200, "flags": FAILED,
            "duration_us": 2000, "query_count": 0, "query_us": 0, "trace_id": "4", "attempt": 0,
            "waited_us": 0, "queue": "", "server": "", "release": ""})
    );
    store.insert(vec![
        from_source(
            Event {
                attempt: 2,
                waited_us: 7,
                ..run(NOW, 6, 500, FAILED | flag::REQUEUED, 1)
            },
            ["high", "web-1", "4f1c"],
        ),
        // Without a known duration, it cannot be the longest.
        Event {
            kind: Kind::Task,
            ..run(NOW, 7, 200, KEPT | flag::BACKGROUND, 9_000_000)
        },
    ]);
    let names = [
        "attempt",
        "waited_us",
        "flags",
        "queue",
        "server",
        "release",
    ];
    assert_eq!(
        pick(&store.runs(RunKind::Job, Order::Latest)[0], names),
        json!([2, 7, FAILED | flag::REQUEUED, "high", "web-1", "4f1c"])
    );
    let last = store.runs(RunKind::Task, Order::Latest).remove(0);
    assert_eq!(last["flags"], KEPT | flag::BACKGROUND);
    let longest = store.runs(RunKind::Task, Order::Longest);
    assert_eq!(traces(longest), json!(["5"]));
}

#[test]
fn a_queue_shows_how_long_its_jobs_wait() {
    let mut store = Store::new();
    let sent = |queue: &str, waited_us, status| {
        let sent = Event {
            status,
            waited_us,
            attempt: 1,
            ..job(entry(THIS_HOUR - 60, 7))
        };
        from_source(sent, [queue, "web-1", ""])
    };
    store.insert(vec![
        sent("high", 2000, 200),
        sent("high", 4000, 200),
        // Already queued again: this job counts, its wait is unknown.
        sent("high", 0, 500),
        // Longer than 32 bits of microseconds can tell.
        sent("slow", 7_200_000_000, 200),
        entry(THIS_HOUR - 60, 7),
        job(entry(THIS_HOUR - 60, 7)),
    ]);
    for _ in 0..2 {
        let rows = store.list(List::Queues);
        assert_eq!(
            pick_all(&rows, ["kind", "label", "hits", "failures", "mean_us"]),
            [
                json!(["queue", "high", 3, 1, 3000.0]),
                json!(["queue", "slow", 1, 0, 7.2e9])
            ]
        );
        near(&rows[0]["p95_us"], 4000.0);
        near(&rows[1]["p95_us"], 7.2e9);
        // The queues do not mix with the jobs.
        assert_eq!(store.list(List::Jobs).len(), 1);
        store.refresh();
    }
}

#[test]
fn a_kept_trace_stays_reachable_among_minutes_without_one() {
    let mut store = Store::new();
    let not_kept = |event: Event| Event {
        flags: event.flags & !KEPT,
        ..event
    };
    for minute in [0, 1, 2] {
        let at = THIS_HOUR - 600 + 60 * minute;
        let events = [entry(at, 7), entry(at, 8), query(at, 9), query(at, 10)];
        store.insert(events.map(not_kept).into());
    }
    // Beyond half of the integers, SQLite stores this identifier below zero.
    let kept = [entry(THIS_HOUR - 540, 7), query(THIS_HOUR - 540, 9)].map(|event| Event {
        trace_id: u64::MAX,
        ..event
    });
    store.insert(kept.into());
    for _ in 0..2 {
        for list in [List::Routes, List::Queries] {
            let traces = pick_all(&store.list(list), ["trace_id"]);
            assert_eq!(traces, [json!([u64::MAX.to_string()]), json!([null])]);
        }
        // Then the hours, computed from these minutes.
        store.refresh();
    }
}

#[test]
fn the_last_trace_stays_the_same_once_its_hour_is_computed() {
    let mut store = Store::new();
    // The number of a trace says nothing of its time. The last minute has none.
    for (minute, trace_id, flags) in [(1, 900, KEPT), (55, 100, KEPT), (58, 800, 0)] {
        let at = THIS_HOUR - HOUR + minute * MINUTE;
        let events = [
            entry(at, 7),
            job(entry(at, 5)),
            query(at, 9),
            http(0, "api.test", 200),
        ];
        let events = events.map(|event| Event {
            start_us: at * SECOND,
            trace_id,
            flags: event.flags & !KEPT | flags,
            ..event
        });
        store.insert(events.into());
    }
    for _ in 0..2 {
        for list in [
            List::Routes,
            List::Jobs,
            List::Queries,
            List::OutgoingRequests,
        ] {
            let rows = pick_all(&store.list(list), ["hits", "trace_id"]);
            assert_eq!(rows, [json!([3, "100"])], "{list:?}");
        }
        store.refresh();
    }
}

#[test]
fn refused_and_sampled_queries_do_not_distort_costs() {
    let mut store = Store::new();
    let at = THIS_HOUR - HOUR / 2;
    let mut events = vec![Event {
        status: 500,
        flags: FAILED,
        ..entry(at, 1)
    }];
    // More numerous than the successes, the refusals do not make this query look fast.
    events.extend(vec![refused_query(at, 9); 12]);
    events.extend((0..9).map(|minute| query(at + minute * MINUTE, 9)));
    // At a rate of 10 %, each kept detail counts for ten. An entry counts for one.
    let sampled = Event {
        sample_percent: 10,
        duration_us: 2000,
        ..query(at, 10)
    };
    events.extend(vec![sampled; 5]);
    // A query that is always refused cost nothing.
    events.push(refused_query(at, 12));
    store.insert(events);
    for _ in 0..2 {
        let rows = store.list(List::Queries);
        assert_eq!(
            pick_all(&rows, ["hits", "total_us", "mean_us", "overall_us"]),
            [
                json!([50, 100_000.0, 2000.0, 109_000.0]),
                json!([9, 9000.0, 1000.0, 109_000.0])
            ]
        );
        near(&rows[0]["p95_us"], 2000.0);
        near(&rows[1]["p95_us"], 1000.0);
        assert_eq!(rows[1]["label"], "select 9");

        let point = |key| store.chart(Curve::Queries, Some(key), Period::Day)["points"][0].clone();
        near(&point(10)[1], 100_000.0);
        near(&point(9)[3], 1000.0);
        // A missing duration, not zero.
        assert_eq!(point(12)[3], Value::Null);
        store.refresh();
    }
}

#[test]
fn an_estimated_count_is_shown_whole() {
    let mut store = Store::new();
    let sampled = Event {
        sample_percent: 30,
        ..query(NOW - 60, 9)
    };
    store.insert(vec![sampled; 5]);
    let row = &store.list(List::Queries)[0];
    assert_eq!(pick(row, ["hits", "failures"]), json!([17, 0]));
    near(&row["mean_us"], 1000.0);
}

#[test]
fn an_outgoing_request_is_kept_in_its_trace_and_counted_by_host() {
    let mut store = Store::new();
    let http = |status| Event {
        kind: Kind::Http,
        status,
        label: "api.test".into(),
        ..query(THIS_HOUR - 60, 9)
    };
    let request = Event {
        http_count: 3,
        http_us: 3000,
        ..entry(THIS_HOUR - 60, 7)
    };
    let trace = request.trace_id;
    // Without an answer, the time spent waiting is real: it counts, unlike a refused query.
    store.insert(vec![request, http(200), http(503), http(599)]);
    let events = store.trace(trace);
    assert_eq!(
        pick(&events[0], ["http_count", "http_us"]),
        json!([3, 3000])
    );
    assert_eq!(
        pick(&events[1], ["kind", "label"]),
        json!(["http", "api.test"])
    );
    assert!(store.list(List::Queries).is_empty());
    let hosts = store.list(List::OutgoingRequests);
    let names = ["key", "label", "hits", "failures"];
    assert_eq!(pick_all(&hosts, names), [json!(["9", "api.test", 3, 2])]);
    near(&hosts[0]["total_us"], 3000.0);
    let point = |key| store.chart(Curve::OutgoingRequests, key, Period::Day)["points"][0].clone();
    assert_eq!(point(None)[1], 3000);
    near(&point(Some(9))[3], 1000.0);
}

#[test]
fn a_sampled_request_weighs_as_much_in_errors_as_in_calls() {
    let mut store = Store::new();
    let http = |status, sample_percent, ago| Event {
        kind: Kind::Http,
        status,
        sample_percent,
        ..query(THIS_HOUR - ago, 9)
    };
    // Twice in the same minute, then in another one.
    store.insert(vec![http(200, 10, 60), http(503, 10, 60)]);
    store.insert(vec![http(503, 100, 60), http(503, 100, 120)]);
    // The minutes, then the hours.
    for _ in 0..2 {
        let hosts = store.list(List::OutgoingRequests);
        assert_eq!(pick_all(&hosts, ["hits", "failures"]), [json!([22, 12])]);
        store.refresh();
    }
}

#[test]
fn slow_requests_come_first_and_ignore_jobs() {
    let mut store = Store::new();
    let slow = |duration_us, trace_id, kind| Event {
        duration_us,
        trace_id,
        kind,
        ..entry(NOW - 5, 7)
    };
    store.insert(vec![
        slow(1_000_000, 1, Kind::Request),
        slow(1_000_001, 2, Kind::Request),
        slow(9_000_000, 3, Kind::Job),
        slow(5_000_000, 4, Kind::Request),
    ]);
    let rows = store.list(List::SlowRequests);
    assert_eq!(pick_all(&rows, ["trace_id"]), [json!(["4"]), json!(["2"])]);
    assert_eq!(
        rows[0],
        json!({"label": "GET /7", "status": 200, "duration_us": 5_000_000, "trace_id": "4",
            "occurred_at": "2024-10-04T10:29:55Z"})
    );
}

#[test]
fn one_error_with_a_variable_message_keeps_one_row() {
    const LINE: &str = "app/Orders.php:12";
    let mut store = Store::new();
    let stacks = [
        (
            format!("{LINE}\nvendor/a.php:1 App\\Orders->refuse\napp/Page.php:3 b"),
            "Refused",
        ),
        (
            format!("{LINE}\nvendor/b.php:9 App\\Orders->refuse\napp/Job.php:8 c"),
            "Refused",
        ),
        // Thrown again: the first line of the application counts.
        (
            format!("vendor/db.php:7\ncaused by: PDOException vendor/pdo.php:2\n{LINE} find"),
            "Refused",
        ),
        (format!("vendor/db.php:9\n{LINE} find"), "Refused"),
        (format!("{LINE}\nvendor/a.php:1"), "Other"),
    ];
    for (n, (stack, class)) in stacks.iter().enumerate() {
        // The first two arrive in the same second, and the last one twice.
        let message = format!("Order {n} refused");
        let ago = if n == 2 { 90 } else { 60 };
        let event = Event {
            start_us: (NOW - ago) * 1_000_000 + n as u64,
            trace_id: n as u64 + 1,
            ..error(0, [class, &message, stack])
        };
        store.insert(vec![event; if n == 4 { 2 } else { 1 }]);
    }
    let rows = store.list(List::Exceptions);
    let names = [
        "exception_class",
        "hits",
        "distinct_messages",
        "message",
        "trace_id",
    ];
    assert_eq!(
        pick_all(&rows, names),
        [
            json!(["Other", 2, 1, "Order 4 refused", "5"]),
            json!(["Refused", 2, 2, "Order 3 refused", "4"]),
            json!(["Refused", 2, 2, "Order 1 refused", "2"]),
        ]
    );
    assert_eq!(rows[1]["stack"], stacks[3].0);
    assert_eq!(rows[1]["last_seen"], "2024-10-04T10:29:00Z");
}

#[test]
fn repeated_queries_are_grouped_by_entry() {
    let mut store = Store::new();
    let repeats = [(4, KEPT), (5, KEPT), (6, KEPT), (30, KEPT), (40, 0)];
    // An even number: the median is the highest of the two in the middle.
    // The most repeated one was not kept: its trace would lead nowhere.
    let repeated = (0..).zip(repeats).map(|(n, (times, flags))| Event {
        repeat_max: times,
        repeat_key: 9,
        // The entries start in order: only the last one tells where this query comes from.
        repeat_location: format!("app/Orders.php:{n}"),
        query_count: times,
        trace_id: n + 1,
        flags,
        ..entry(NOW - 60 + n, 7)
    });
    let other = Event {
        repeat_max: 5,
        repeat_key: 10,
        flags: 0,
        ..entry(NOW - 50, 7)
    };
    let events = [query(NOW - 60, 9), query(NOW - 60, 10), other];
    store.insert(events.into_iter().chain(repeated).collect());
    let rows = store.list(List::NPlusOne);
    assert_eq!(
        rows[0],
        json!({"label": "GET /7", "kind": "request", "query": "select 9", "entries": 4, "median": 30,
            "max": 40, "total": 81, "query_location": "app/Orders.php:4", "trace_id": "4", "issue": null})
    );
    // The same route repeats another query, in no entry that was kept.
    assert_eq!(
        pick_all(&rows[1..], ["query", "total", "trace_id"]),
        [json!(["select 10", 5, null])]
    );
}

#[test]
fn an_error_and_a_repeated_query_lead_to_their_issue() {
    let mut store = Store::new();
    let repeated = |at, key, repeat_key| Event {
        repeat_max: 5,
        repeat_key,
        ..entry(at, key)
    };
    let mut events = vec![
        refusal(NOW - 90),
        // The same error, then in a job, which has an issue of its own.
        job(refusal(NOW - 80)),
        error(NOW - 70, ["Late", "no", "app/A.php:1"]),
        job(error(NOW - 60, ["Late", "no", "app/A.php:1"])),
        // Not often enough.
        repeated(NOW - 50, 7, 10),
        query(NOW - 50, 9),
        query(NOW - 50, 10),
    ];
    events.extend((0..5).flat_map(|n| [repeated(NOW - n, 7, 9), repeated(NOW - n, 8, 9)]));
    // A task and its command can have the same name, thus the same key.
    let command = Event {
        kind: Kind::Command,
        ..repeated(NOW - 50, 7, 9)
    };
    events.push(command);
    // Their last occurrences are not in the order of the issues.
    events.push(refusal(NOW - 40));
    store.insert(events);
    assert_eq!(
        pick_all(&store.list(List::Exceptions), ["issue"]),
        [json!([null]), json!([null])]
    );
    store.track();
    let page = |id: &Value| {
        let id = id.as_u64().unwrap().try_into().unwrap();
        let page = store.reader().issue(id, Period::Day).unwrap().unwrap();
        let page = serde_json::from_str::<Value>(page.issue.get()).unwrap();
        pick(&page, ["type", "exception_class", "label", "query"])
    };
    let found = |list| {
        let rows = store.list(list).into_iter();
        let rows = rows.filter(|row| row["issue"] != Value::Null);
        rows.map(|row| page(&row["issue"])).collect::<Vec<_>>()
    };
    assert_eq!(
        found(List::Exceptions),
        [
            json!(["exception", "Refused", "GET /1", ""]),
            json!(["failure", "Late", "App\\Jobs\\Send", ""]),
        ]
    );
    assert_eq!(store.list(List::NPlusOne).len(), 4);
    assert_eq!(
        found(List::NPlusOne),
        [
            json!(["n_plus_one", "", "GET /7", "select 9"]),
            json!(["n_plus_one", "", "GET /8", "select 9"]),
        ]
    );
}

#[test]
fn a_long_list_keeps_the_hundred_rows_that_matter_most() {
    let mut store = Store::new();
    let costs = |kind| {
        move |n: u32| Event {
            kind,
            duration_us: 1000 + n,
            label: n.to_string(),
            ..query(NOW - 60, 1000 + u64::from(n))
        }
    };
    let slow = |n: u32| Event {
        duration_us: 2_000_000 + n,
        label: n.to_string(),
        ..entry(NOW - 60, 2000 + u64::from(n))
    };
    let repeated = |n: u32| Event {
        repeat_max: 5 + n,
        repeat_key: 1000,
        label: n.to_string(),
        ..entry(NOW - 60, 3000 + u64::from(n))
    };
    let run = |n: u32| Event {
        label: n.to_string(),
        waited_us: n.into(),
        ..job(entry(NOW - 200 + u64::from(n), 5))
    };
    let failed = |n: u32| {
        let texts = [&format!("Error{n}"), "no", "app/A.php:1"];
        error(NOW - 200 + u64::from(n), texts)
    };
    let of = |event: &dyn Fn(u32) -> Event| (0..=100).map(event).collect::<Vec<_>>();
    let events = [
        of(&costs(Kind::Query)),
        of(&costs(Kind::Http)),
        of(&slow),
        of(&repeated),
        of(&run),
        of(&failed),
    ];
    // More runs in the file of the day before.
    let yesterday = Event {
        waited_us: 200,
        ..run(0)
    };
    store.now -= DAY - HOUR;
    store.insert(vec![
        Event {
            start_us: store.now * 1_000_000,
            ..yesterday
        };
        9
    ]);
    store.now = NOW;
    store.receive(events.concat());
    // The hundred and first one is the least important.
    let check = |rows: Vec<Value>, name: &str, [first, last]: [Value; 2]| {
        let ends = (rows.len(), &rows[0][name], &rows[99][name]);
        assert_eq!(ends, (100, &first, &last), "{name}");
    };
    let labels = || ["100", "1"].map(Value::from);
    let classes = || ["Error100", "Error1"].map(Value::from);
    check(store.list(List::Queries), "label", labels());
    check(store.list(List::OutgoingRequests), "label", labels());
    check(store.list(List::SlowRequests), "label", labels());
    check(store.list(List::NPlusOne), "label", labels());
    check(store.list(List::Exceptions), "exception_class", classes());
    let runs = store.runs(RunKind::Job, Order::Latest);
    check(runs, "waited_us", [100, 1].map(Value::from));
}

#[test]
fn a_route_never_leads_to_an_expired_trace() {
    let mut store = Store::new();
    let kept = |at, key, trace_id| Event {
        trace_id,
        ..entry(at, key)
    };
    store.insert(vec![kept(NOW, 7, u64::MAX), kept(NOW, 8, 5)]);
    store.now += 9 * DAY;
    // In the first hour of the oldest day.
    store.insert(vec![kept(store.now / DAY * DAY, 7, 2)]);
    store.refresh();
    store.now += DAY;
    store.insert(vec![kept(store.now, 9, 3)]);
    store.refresh();
    let rows = store.list_of(List::Routes, Period::Month);
    assert_eq!(
        pick_all(&rows, ["key", "trace_id"]),
        [json!(["7", "2"]), json!(["8", null]), json!(["9", "3"])]
    );
}
