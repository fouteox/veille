//! What becomes an issue, and what brings it back.
use super::{
    super::{catch_up, issues},
    *,
};
use std::time::{Duration, Instant};

const SHOWN: [&str; 4] = ["type", "label", "hits", "reopened"];

impl Store {
    pub fn track(&self) {
        self.track_since(0);
    }

    pub fn track_since(&self, started: u64) {
        let started = self.files.attentive_since(self.now, started);
        issues::track(&self.files, self.now * SECOND, started, self.closed).unwrap();
    }

    pub fn receive(&mut self, events: Vec<Event>) {
        self.insert(events);
        self.track();
    }

    pub fn todo(&self) -> Vec<Value> {
        pick_all(&self.issues(State::Todo), SHOWN)
    }

    /// Those of the issues to handle.
    fn numbers(&self) -> Vec<u64> {
        issues::todo(&self.files.read_durable().unwrap()).unwrap()
    }

    /// The choice made now for the last issue of the screen.
    pub fn choose(&self, choice: Choice) {
        self.choose_at(self.now * SECOND, choice);
    }

    fn choose_at(&self, now_us: u64, choice: Choice) {
        let mut states = [State::Todo, State::Resolved, State::Ignored].into_iter();
        let issue = states.find_map(|state| self.issues(state).pop());
        let id = issue.unwrap()["id"].as_u64().unwrap().try_into().unwrap();
        assert!(issues::choose(&self.files, now_us, id, choice).unwrap());
    }
}

pub fn repeated(at: u64) -> Event {
    Event {
        repeat_max: 5,
        repeat_key: 9,
        repeat_location: "app/Orders.php:12".into(),
        ..entry(at, 7)
    }
}

/// Another job than that of `job`.
pub fn other_job(event: Event) -> Event {
    Event {
        key: 6,
        label: "App\\Jobs\\Sort".into(),
        ..job(event)
    }
}

pub const TIMEOUT: [&str; 3] = ["TimeoutExceededException", "too long", "vendor/a.php:1"];

#[test]
fn an_error_is_one_issue_from_its_first_to_its_last_occurrence() {
    let mut store = Store::new();
    store.receive(vec![entry(NOW - 90, 7), refusal(NOW - 60)]);
    // The next deployment moves the line and changes the message. Another route fails there too.
    let last = Event {
        status: 502,
        duration_us: 8,
        repeat_max: 3,
        repeat_key: 9,
        key: 3,
        label: "GET /3".into(),
        ..error(NOW - 30, ["Refused", "still no", "app/A.php:9"])
    };
    store.receive(vec![last, refusal(NOW - 70)]);
    // Received late, these are not the last ones: nothing of them is shown, except the first date.
    for ago in [80, 45] {
        store.receive(vec![Event {
            status: 503,
            duration_us: 9,
            repeat_max: 2,
            repeat_key: 9,
            key: 2,
            label: "GET /2".into(),
            ..error(NOW - ago, ["Refused", "already no", "app/A.php:1"])
        }]);
    }
    let issues = store.issues(State::Todo);
    assert_eq!(
        issues,
        [json!({
            "id": 1, "type": "exception", "state": "todo", "newest_release": "", "reopened": false, "entry_kind": null,
            "label": "GET /3", "exception_class": "Refused", "message": "still no", "stack": "",
            "query": "", "query_location": "", "hits": 5, "users": 0,
            "first_seen": "2024-10-04T10:28:40Z", "last_seen": "2024-10-04T10:29:30Z",
            "first_release": "", "last_release": "", "status": 502, "duration_us": 8, "repeats": 3,
            "limit": 0, "cause_host": "", "cause_status": 0, "trace_id": (NOW - 30).to_string(),
            "scheduled_at": null, "next_run_at": null,
        })]
    );
    // Nothing new: nothing is counted twice.
    store.track();
    assert_eq!(store.issues(State::Todo), issues);
}

#[test]
fn an_exhausted_memory_is_one_issue_for_each_route() {
    let fatal = "Symfony\\Component\\ErrorHandler\\Error\\FatalError";
    let memory = "Allowed memory size of 9 bytes exhausted";
    let time = "Maximum execution time of 9 seconds exceeded";
    let mistake = "Cannot redeclare total()";
    let errors = [
        [fatal, memory, "vendor/a.php:1"],
        [fatal, memory, "vendor/b.php:1"],
        [fatal, time, "vendor/b.php:1"],
        // Xdebug gives the calls.
        [fatal, time, "app/A.php:1\napp/B.php:2 slow"],
        // Whatever the route, the line is the mistake.
        [fatal, mistake, "app/C.php:1"],
        ["App\\Exhausted", memory, "app/D.php:1"],
    ];
    let mut store = Store::new();
    let seen = [(NOW - 60, "GET /orders"), (NOW - 50, "POST /users")];
    let seen = seen.into_iter().flat_map(|(start, route)| {
        (start..).zip(errors).map(move |(at, said)| Event {
            key: key(route),
            label: route.into(),
            ..error(at, said)
        })
    });
    store.receive(seen.collect());
    let issues = store.issues(State::Todo);
    assert_eq!(
        pick_all(&issues, ["message", "label", "hits"]),
        [
            json!([memory, "POST /users", 2]),
            json!([mistake, "POST /users", 2]),
            json!([time, "POST /users", 2]),
            // Two in vendor/b.php, then one in vendor/a.php.
            json!([time, "POST /users", 2]),
            json!([memory, "POST /users", 1]),
            json!([time, "GET /orders", 2]),
            json!([memory, "GET /orders", 1]),
        ]
    );
    // This list tells where the errors are, whatever the route, and leads to the issue of the last one.
    let errors = store.list(List::Exceptions);
    assert_eq!(errors[0]["issue"], issues[3]["id"]);
    assert_eq!(
        pick_all(&errors, ["stack", "hits"]),
        [
            json!(["vendor/b.php:1", 4]),
            json!(["app/D.php:1", 2]),
            json!(["app/C.php:1", 2]),
            json!(["app/A.php:1\napp/B.php:2 slow", 2]),
            json!(["vendor/a.php:1", 2]),
        ]
    );
}

#[test]
fn the_errors_of_a_day_that_starts_again_are_still_examined() {
    let mut store = Store::new();
    store.receive(vec![refusal(NOW - 30); 2]);
    // As numerous as before, then fewer: the two ways to take them for known ones.
    for (events, hits) in [(2, 4), (1, 5)] {
        store.files.remove(NOW / DAY).unwrap();
        store.receive(vec![refusal(NOW - 30); events]);
        assert_eq!(store.issues(State::Todo)[0]["hits"], hits);
    }
}

#[test]
fn an_issue_counts_its_users_and_knows_its_releases() {
    let mut store = Store::new();
    let seen = |at, user, release: &str| {
        let event = Event {
            user,
            ..refusal(at)
        };
        from_source(event, ["", "web-1", release])
    };
    let known = |store: &Store| {
        let names = ["users", "first_release", "last_release"];
        pick(&store.issues(State::Todo)[0], names)
    };
    store.receive(vec![
        seen(NOW - 60, u64::MAX, "v2"),
        seen(NOW - 50, 1, "v2"),
        seen(NOW - 40, 1, "v3"),
        // Nobody was signed in.
        seen(NOW - 30, 0, "v3"),
    ]);
    assert_eq!(known(&store), json!([2, "v2", "v3"]));
    let exceptions = store.list(List::Exceptions);
    assert_eq!(pick(&exceptions[0], ["users", "hits"]), json!([2, 4]));
    // Received later, but it happened before all the others.
    store.receive(vec![seen(NOW - 90, 1, "v1"), seen(NOW - 80, 2, "v1")]);
    assert_eq!(known(&store), json!([3, "v1", "v3"]));
    // The list has an end, reached in one or several times.
    for users in [2..80, 60..300, 500..900] {
        store.receive(users.map(|user| seen(NOW - 20, user, "v4")).collect());
    }
    assert_eq!(known(&store), json!([101, "v1", "v4"]));
    let mut store = Store::new();
    store.receive((1..=300).map(|user| seen(NOW, user, "v3")).collect());
    assert_eq!(known(&store)[0], 101);
}

#[test]
fn each_failure_is_a_single_issue() {
    let mut store = Store::new();
    let handled = Event {
        status: 200,
        ..job(refusal(NOW - 4))
    };
    let silent = Event {
        status: 502,
        ..entry(NOW - 5, 7)
    };
    store.receive(vec![
        // The same error in a request, and in a job that succeeded despite it.
        refusal(NOW - 3),
        handled,
        // Two jobs stopped at the same place of Laravel stay two issues.
        job(error(NOW - 2, TIMEOUT)),
        other_job(error(NOW - 1, TIMEOUT)),
        silent,
        // A refused query belongs to its entry. A 404 is not an error.
        refused_query(NOW, 9),
        Event {
            status: 404,
            ..entry(NOW, 7)
        },
    ]);
    assert_eq!(
        store.todo(),
        [
            json!(["failure", "App\\Jobs\\Sort", 1, false]),
            json!(["failure", "App\\Jobs\\Send", 1, false]),
            json!(["exception", "GET /1", 2, false]),
            json!(["failure", "GET /7", 1, false]),
        ]
    );
}

#[test]
fn a_repeated_query_is_an_issue_after_five_entries_in_a_day() {
    let mut store = Store::new();
    // Four days in a row, only once: a task of the night, not a slow screen. The text of the query was lost, except
    // on the second day.
    for day in 0..4 {
        if day == 1 {
            store.insert(vec![query(store.now, 9)]);
        }
        store.receive(vec![repeated(store.now)]);
        store.now += DAY + 1;
    }
    let first = store.now;
    store.receive((0..4).map(|n| repeated(first + n)).collect());
    assert!(store.todo().is_empty());
    store.receive(vec![repeated(first + 5)]);
    assert_eq!(store.todo(), [json!(["n_plus_one", "GET /7", 9, false])]);
    assert_eq!(store.issues(State::Todo)[0]["query"], "select 9");
}

#[test]
fn a_slow_request_and_a_repeated_query_start_where_the_package_says() {
    let protocol = include_str!("../../../../../protocol/v1.json");
    let protocol = serde_json::from_str::<Value>(protocol).unwrap();
    let [slow_us, repeats] =
        ["slow_us", "repeats"].map(|name| protocol["thresholds"][name].as_u64().unwrap());
    let mut store = Store::new();
    for (over, count) in [(0, 0), (1, 1)] {
        store.receive(vec![
            Event {
                duration_us: u32::try_from(slow_us + over).unwrap(),
                ..entry(NOW, 7)
            },
            Event {
                repeat_max: u32::try_from(repeats + over - 1).unwrap(),
                ..repeated(NOW)
            },
        ]);
        assert_eq!(store.list(List::SlowRequests).len(), count);
        assert_eq!(store.list(List::NPlusOne).len(), count);
    }
    store.receive([vec![slow(NOW); 5], vec![repeated(NOW); 5]].concat());
    let mut limits = pick_all(&store.issues(State::Todo), ["type", "limit"]);
    limits.sort_by_key(Value::to_string);
    let expected = [
        json!(["n_plus_one", repeats]),
        json!(["slow_request", slow_us]),
    ];
    assert_eq!(limits, expected);
}

#[test]
fn five_occurrences_count_together_whenever_the_day_starts() {
    let mut store = Store::new();
    // One occurrence, then five in two hours, across the 24 hours of the first one.
    for (hours, count) in [(0, 1), (23, 3), (2, 2)] {
        store.now += hours * HOUR;
        assert!(store.todo().is_empty());
        store.receive(vec![repeated(store.now); count]);
    }
    assert_eq!(store.todo(), [json!(["n_plus_one", "GET /7", 6, false])]);
}

#[test]
fn only_the_last_five_occurrences_count_among_those_received_together() {
    for (recent, issues) in [(4, 0), (5, 1)] {
        let mut store = Store::new();
        let old = vec![repeated(NOW - 2 * DAY); 5];
        store.receive([old, vec![repeated(NOW); recent]].concat());
        assert_eq!(store.todo().len(), issues);
    }
}

#[test]
fn a_route_is_slow_when_more_than_one_request_in_twenty_is() {
    let mut store = Store::new();
    let quick = |count| vec![entry(NOW - 60, 7); count];
    store.receive([vec![slow(NOW - 50); 5], quick(200)].concat());
    assert!(store.todo().is_empty());
    store.receive(vec![slow(NOW - 40); 10]);
    assert_eq!(store.todo(), [json!(["slow_request", "GET /7", 15, false])]);

    // Neither do a few isolated slow requests of a small application.
    let mut store = Store::new();
    store.receive([vec![slow(NOW - 50); 4], quick(1)].concat());
    assert!(store.todo().is_empty());
}

#[test]
fn a_resolved_issue_comes_back_only_with_a_new_occurrence() {
    let mut store = Store::new();
    store.receive(vec![refusal(NOW - 60)]);
    store.choose(Choice::Resolved);
    // Started before the fix, arrived after it.
    store.receive(vec![refusal(NOW - 1)]);
    assert!(store.todo().is_empty());
    let resolved = store.issues(State::Resolved);
    assert_eq!(
        pick_all(&resolved, SHOWN),
        [json!(["exception", "GET /1", 2, false])]
    );

    store.now += 60;
    store.receive(vec![refusal(store.now - 1)]);
    assert_eq!(store.todo(), [json!(["exception", "GET /1", 3, true])]);
    assert!(store.issues(State::Resolved).is_empty());

    // Resolved again, then opened by hand: it did not come back.
    store.choose(Choice::Resolved);
    assert!(store.todo().is_empty());
    store.choose(Choice::Todo);
    assert_eq!(store.todo(), [json!(["exception", "GET /1", 3, false])]);
}

#[test]
fn an_error_of_the_same_second_counts_on_its_side_of_the_choice() {
    let chosen = NOW * SECOND + 800_000;
    for choice in [Choice::Resolved, Choice::NextDeployment] {
        for (start_us, comes_back) in [
            (chosen - 600_000, false),
            (chosen, false),
            (chosen + 1, true),
            (chosen + 100_000, true),
        ] {
            let mut store = Store::new();
            store.receive(vec![released("v1", refusal(NOW - 60))]);
            store.choose_at(chosen, choice);
            store.now += 1;
            let again = Event {
                start_us,
                ..refusal(NOW)
            };
            store.receive(vec![released("v2", again)]);
            assert_eq!(store.todo().len(), usize::from(comes_back), "{start_us}");
        }
    }
}

#[test]
fn an_ignored_issue_is_still_counted_and_never_comes_back() {
    let mut store = Store::new();
    store.receive(vec![refusal(NOW - 60)]);
    store.choose(Choice::Ignored);
    store.now += 60;
    store.receive(vec![refusal(store.now - 1)]);
    assert!(store.todo().is_empty());
    let ignored = pick_all(&store.issues(State::Ignored), ["hits", "state"]);
    assert_eq!(ignored, [json!([2, "ignored"])]);
    assert!(!issues::choose(&store.files, NOW * SECOND, 99, Choice::Todo).unwrap());
}

#[test]
fn a_slow_route_is_found_in_the_hour_that_is_not_finished() {
    let mut store = Store::new();
    // Another route is quick, before and now.
    store.insert(
        [THIS_HOUR - 60, NOW]
            .map(|at| vec![entry(at, 8); 200])
            .concat(),
    );
    store.refresh();
    assert_eq!(store.closed, THIS_HOUR);
    store.receive(vec![slow(NOW); 5]);
    assert_eq!(store.todo(), [json!(["slow_request", "GET /7", 5, false])]);
}

#[test]
fn old_slowness_does_not_count_once_quick_requests_of_its_time_are_gone() {
    let mut store = Store::new();
    store.receive([vec![slow(NOW); 4], vec![entry(NOW, 7); 200]].concat());
    store.now += 23 * HOUR;
    // The first 204 are in a finished hour.
    store.refresh();
    store.receive(vec![slow(store.now)]);
    assert!(store.todo().is_empty());
    // The first 204 leave the 24 hours together: only one request is left, a slow one.
    store.now += 3700;
    store.track();
    assert!(store.todo().is_empty());
}

#[test]
fn a_route_is_judged_from_the_first_minutes_of_its_24_hours() {
    let mut store = Store::new();
    // Yesterday, in an hour that starts before the 24 hours.
    store.now = NOW - DAY + 2 * MINUTE;
    store.insert(vec![entry(NOW - DAY + MINUTE, 7); 200]);
    store.now = NOW;
    store.refresh();
    store.receive(vec![slow(NOW); 5]);
    assert!(store.todo().is_empty());
}

#[test]
fn a_fixed_route_is_not_judged_on_its_past() {
    let mut store = Store::new();
    store.receive(vec![slow(NOW - 50); 20]);
    store.choose(Choice::Resolved);
    store.now += 600;
    let later = store.now - 60;
    // Five slow ones among a hundred requests: fine, despite the twenty from before.
    store.receive([vec![slow(later); 5], vec![entry(later, 7); 100]].concat());
    assert!(store.todo().is_empty());
    store.receive(vec![slow(later); 5]);
    assert_eq!(store.todo(), [json!(["slow_request", "GET /7", 30, true])]);
}

#[test]
fn the_oldest_issues_leave_beyond_ten_thousand() {
    let mut store = Store::new();
    let numbered = |n| {
        let stack = format!("app/A{n}.php:1");
        error(NOW - n, ["Refused", "no", &stack])
    };
    store.receive((0..=10_000).map(numbered).collect());
    let db = store.files.read_durable().unwrap();
    let kept = "SELECT count(*), min(last_us) / 1000000 FROM issue";
    let kept = db.query_row(kept, [], |row| row.try_into());
    assert_eq!(kept, Ok((10_000, NOW - 9_999)));
}

#[test]
fn a_route_still_slow_just_after_its_resolution_comes_back() {
    let mut store = Store::new();
    store.receive(vec![slow(NOW - 50); 20]);
    store.choose(Choice::Resolved);
    store.receive(vec![slow(NOW + 5); 4]);
    assert!(store.todo().is_empty());
    store.receive(vec![slow(NOW + 5)]);
    // The choice, the slow requests and the end of the hour follow each other closely.
    store.now += 5;
    store.receive(vec![slow(NOW + 5); 5]);
    store.now += HOUR;
    store.refresh();
    store.track();
    assert_eq!(store.todo(), [json!(["slow_request", "GET /7", 30, true])]);
}

#[test]
fn a_trace_is_shown_for_as_long_as_its_own_file() {
    let mut store = Store::new();
    let trace = |store: &Store| store.issues(State::Todo)[0]["trace_id"].clone();
    // The next ones are not kept.
    let sampled = |at| Event {
        flags: 0,
        trace_id: 8,
        ..repeated(at)
    };
    store.receive([vec![repeated(NOW - 1); 5], vec![sampled(NOW)]].concat());
    assert_eq!(trace(&store), "9");
    store.now += 8 * DAY;
    store.receive(vec![sampled(store.now)]);
    assert_eq!(trace(&store), Value::Null);
    store.receive(vec![repeated(store.now)]);
    assert_eq!(trace(&store), "9");
}

#[test]
fn a_trace_received_after_midnight_lasts_as_long_as_the_day_that_holds_it() {
    let mut store = Store::new();
    let midnight = (NOW / DAY + 1) * DAY;
    store.now = midnight + 60;
    store.receive(vec![refusal(midnight - 60)]);
    assert_eq!(store.total(Curve::Exceptions, None, Period::Day), 1);
    store.now += 7 * DAY;
    store.refresh();
    assert_eq!(store.files.days().unwrap().len(), 1);
    assert_ne!(store.issues(State::Todo)[0]["trace_id"], Value::Null);
}

#[test]
fn issues_outlive_their_traces_and_expire_after_ninety_days() {
    let mut store = Store::new();
    store.receive(vec![refusal(NOW)]);
    let trace = |store: &Store| store.issues(State::Todo)[0]["trace_id"].clone();
    store.now += 7 * DAY;
    assert_eq!(trace(&store), NOW.to_string());
    store.now += DAY;
    store.refresh();
    assert!(store.files.days().unwrap().is_empty());
    assert_eq!(trace(&store), Value::Null);
    store.track();
    assert_eq!(store.todo().len(), 1);
    store.now += 83 * DAY;
    store.track();
    assert!(store.todo().is_empty());
}

#[test]
fn the_number_of_an_issue_that_is_gone_is_never_given_again() {
    let mut store = Store::new();
    let failure = |class| error(NOW, [class, "no", "app/A.php:1"]);
    store.receive(["A", "B", "C"].map(failure).to_vec());
    assert_eq!(store.numbers(), [1, 2, 3]);
    // The last two are erased by hand, as docs/personal-data.md says.
    let erase = "DELETE FROM issue WHERE id > 1; VACUUM";
    store
        .files
        .write_durable()
        .unwrap()
        .execute_batch(erase)
        .unwrap();
    store.receive(["A", "D", "B"].map(failure).to_vec());
    // A number can be skipped.
    assert_eq!(store.numbers(), [1, 5, 6]);
    // Every issue expires.
    store.now += 91 * DAY;
    store.track();
    store.track();
    assert!(store.numbers().is_empty());
    let due = [("backup", store.now + 60), ("report", store.now + 60)];
    let later = [("backup", store.now + DAY), ("report", store.now + DAY)];
    store.schedule(&[(store.now, &due), (store.now + 120, &later)]);
    store.now += 120;
    store.track();
    assert_eq!(store.numbers(), [7, 8]);
}

#[test]
fn the_number_of_an_issue_that_expires_during_an_update_is_kept() {
    let mut store = Store::new();
    store.receive(vec![refusal(NOW)]);
    // Veille 0.8 did not keep it.
    let forget = "DELETE FROM sqlite_sequence";
    let changed = store.files.write_durable().unwrap().execute(forget, []);
    assert_eq!(changed, Ok(1));
    store.now += 91 * DAY;
    store.track();
    store.receive(vec![refusal(store.now)]);
    assert_eq!(store.numbers(), [2]);
}

#[test]
fn issues_keep_their_numbers_after_an_older_veille_gave_more_of_them() {
    let mut store = Store::new();
    let failure = |class| error(NOW, [class, "no", "app/A.php:1"]);
    store.receive(["A", "B", "C"].map(failure).to_vec());
    let forget = "UPDATE sqlite_sequence SET seq = 1 WHERE name = 'issue'";
    let changed = store.files.write_durable().unwrap().execute(forget, []);
    assert_eq!(changed, Ok(1));
    store.receive(["D", "B"].map(failure).to_vec());
    assert_eq!(store.numbers(), [1, 2, 3, 4]);
    let hits = pick_all(&store.issues(State::Todo), ["exception_class", "hits"]);
    assert!(hits.contains(&json!(["B", 2])), "{hits:?}");
}

#[test]
fn a_clock_ahead_does_not_undo_a_choice() {
    let mut store = Store::new();
    store.receive(vec![refusal(NOW + HOUR)]);
    store.choose(Choice::Resolved);
    assert!(store.todo().is_empty());
}

#[test]
fn entries_are_examined_once_a_clock_that_was_ahead_is_right() {
    let mut store = Store::new();
    for now in [NOW + 30 * DAY, NOW] {
        store.now = now;
        store.receive(vec![refusal(now)]);
    }
    // At the end of the day, and read on the next one.
    store.insert(vec![refusal(NOW)]);
    store.now += DAY;
    store.track();
    assert_eq!(store.issues(State::Todo)[0]["hits"], 3);
}

#[test]
fn entries_of_a_new_day_and_of_a_long_stop_are_examined() {
    let mut store = Store::new();
    store.receive(vec![refusal(NOW)]);
    store.insert(vec![refusal(NOW + 1)]);
    store.now += DAY;
    store.receive(vec![refusal(store.now)]);
    assert_eq!(store.todo(), [json!(["exception", "GET /1", 3, false])]);
    // Stopped for ten days, Veille reads its oldest file before it removes it.
    store.files.remove(NOW / DAY).unwrap();
    store.insert(vec![refusal(store.now)]);
    store.now += 10 * DAY;
    store.closed = catch_up(&store.files, store.now * SECOND, 7).unwrap();
    assert!(store.files.days().unwrap().is_empty());
    assert_eq!(store.todo(), [json!(["exception", "GET /1", 4, false])]);
}

#[test]
fn a_scheduled_command_that_fails_is_one_issue() {
    let ended = |kind, label: &str, status, event| Event {
        kind,
        key: u8::from(kind).into(),
        trace_id: 1,
        status,
        label: label.into(),
        ..event
    };
    let command = |status, event: Event| Event {
        flags: event.flags | flag::COUNTED,
        ..ended(Kind::Command, "artisan report", status, event)
    };
    let task = |event| ended(Kind::Task, "evening report", 500, event);
    let [silent, raised] = [entry(NOW, 1), refusal(NOW)];
    for (events, expected) in [
        // The command knows why. The task only knows that it failed.
        (
            vec![command(500, raised.clone()), task(silent.clone())],
            vec![json!(["artisan report", "Refused", 1])],
        ),
        (
            vec![command(500, silent.clone()), task(silent.clone())],
            vec![json!(["artisan report", "", 1])],
        ),
        // Killed, a command sends nothing: the task is the only one to tell.
        (
            vec![task(silent.clone())],
            vec![json!(["evening report", "", 1])],
        ),
        // The command did its work, and what the task did next failed.
        (
            vec![command(200, silent.clone()), task(silent.clone())],
            vec![json!(["evening report", "", 1])],
        ),
        (
            vec![command(500, silent), task(raised)],
            vec![
                json!(["artisan report", "", 1]),
                json!(["evening report", "Refused", 1]),
            ],
        ),
    ] {
        let mut store = Store::new();
        store.receive(events);
        let names = ["label", "exception_class", "hits"];
        let issues = pick_all(&store.issues(State::Todo), names);
        assert_eq!(issues, expected);
    }
}

#[test]
fn an_issue_shows_what_its_last_occurrence_did() {
    let shown = |events: Vec<Event>| {
        let mut store = Store::new();
        store.receive(events);
        let names = [
            "status",
            "duration_us",
            "repeats",
            "limit",
            "query_location",
        ];
        pick(&store.issues(State::Todo)[0], names)
    };
    let repeats = |n: u32| Event {
        repeat_max: 7 + n,
        ..repeated(NOW - u64::from(n))
    };
    let events = (0..5).map(repeats).collect();
    assert_eq!(shown(events), json!([200, 1000, 7, 5, "app/Orders.php:12"]));
    let slow = |n: u32| Event {
        duration_us: 2_000_000 + n,
        ..slow(NOW - u64::from(n))
    };
    let events = (0..5).map(slow).collect();
    assert_eq!(shown(events), json!([200, 2_000_000, 0, 1_000_000, ""]));
    // The queries that it repeats are not what makes it an issue.
    let failed = |status, at| Event {
        status,
        ..repeated(at)
    };
    let events = vec![failed(503, NOW), failed(502, NOW - 1)];
    assert_eq!(shown(events), json!([503, 1000, 5, 0, ""]));
}

#[test]
fn a_repeated_query_stays_one_issue_when_its_line_moves() {
    let mut store = Store::new();
    let moved = Event {
        repeat_location: "app/Orders.php:14".into(),
        ..repeated(NOW - 1)
    };
    store.receive(vec![repeated(NOW - 9); 5]);
    store.receive(vec![moved]);
    // Received late, this one still has the former line.
    store.receive(vec![repeated(NOW - 5)]);
    assert_eq!(
        pick_all(&store.issues(State::Todo), ["query_location"]),
        [json!(["app/Orders.php:14"])]
    );
}

#[test]
fn a_failed_request_explains_a_failure_that_says_nothing_else() {
    const TRACE: u64 = 8;
    let cause = |entry: Event, requests: Vec<Event>| {
        let mut store = Store::new();
        // An occurrence of before, whose cause was another one.
        let former = |seconds: u64| {
            let former = Event {
                start_us: entry.start_us - seconds * 1_000_000,
                trace_id: TRACE - 1,
                ..entry.clone()
            };
            vec![former, http(TRACE - 1, "former.test", 599)]
        };
        store.receive(former(60));
        // The same request in another entry of the trace has nothing to do with it.
        let elsewhere = Event {
            entry_id: entry.entry_id + 1,
            ..http(TRACE, "elsewhere.test", 599)
        };
        // Five times: enough for a slow request to be an issue.
        store.receive([vec![entry.clone(); 5], requests, vec![elsewhere]].concat());
        // Received late, it is not the last one.
        store.receive(former(30));
        let names = ["cause_host", "cause_status"];
        pick(&store.issues(State::Todo)[0], names)
    };
    let silent = Event {
        status: 502,
        trace_id: TRACE,
        ..entry(NOW, 7)
    };
    let requests = || {
        vec![
            http(TRACE, "stock.test", 503),
            http(TRACE, "payment.test", 503),
            http(TRACE, "reviews.test", 404),
            http(TRACE, "maps.test:8443", 200),
        ]
    };
    let payment = json!(["payment.test", 503]);
    let none = json!(["", 0]);
    assert_eq!(cause(silent.clone(), requests()), payment);
    assert_eq!(cause(silent.clone(), vec![]), none);
    let success = vec![http(TRACE, "maps.test:8443", 200)];
    assert_eq!(cause(silent, success), none);
    let slow = Event {
        trace_id: TRACE,
        ..slow(NOW)
    };
    assert_eq!(cause(slow, requests()), none);
    let raised = |class: &str| Event {
        trace_id: TRACE,
        ..error(NOW, [class, "no", "app/A.php:1"])
    };
    assert_eq!(cause(raised("TypeError"), requests()), none);
    let logged = raised("Log::error");
    let answered = Event {
        status: 200,
        ..logged.clone()
    };
    assert_eq!(cause(logged, requests()), payment);
    assert_eq!(cause(answered, requests()), none);
    let client = raised("Illuminate\\Http\\Client\\RequestException");
    assert_eq!(cause(job(client), requests()), payment);
}

#[test]
fn each_entry_of_a_trace_has_its_own_cause_which_explains_its_failure_only() {
    let mut store = Store::new();
    let failed = |event| Event {
        status: 502,
        trace_id: 8,
        ..event
    };
    let next = |event: Event| Event {
        entry_id: event.entry_id + 1,
        ..event
    };
    let others = vec![
        http(8, "stock.test", 503),
        next(failed(entry(NOW, 9))),
        next(http(8, "payment.test", 504)),
    ];
    store.receive([vec![failed(repeated(NOW)); 5], others].concat());
    let mut issues = pick_all(&store.issues(State::Todo), ["label", "type", "cause_host"]);
    issues.sort_by_key(Value::to_string);
    assert_eq!(
        issues,
        [
            json!(["GET /7", "failure", "stock.test"]),
            json!(["GET /7", "n_plus_one", ""]),
            json!(["GET /9", "failure", "payment.test"]),
        ]
    );
}

#[test]
fn an_error_after_the_response_is_an_issue_but_not_another_request() {
    let mut store = Store::new();
    let request = Event {
        trace_id: 8,
        ..entry(NOW - 9, 7)
    };
    // Ten seconds of work that nobody waited for.
    let after = Event {
        trace_id: 8,
        key: 7,
        duration_us: 10_000_000,
        status: ERROR_ONLY,
        flags: FAILED | flag::COUNTED,
        ..refusal(NOW - 8)
    };
    store.receive(vec![request, after]);
    assert_eq!(store.todo(), [json!(["exception", "GET /1", 1, false])]);
    assert_eq!(store.issues(State::Todo)[0]["trace_id"], "8");
    let routes = store.list(List::Routes);
    assert_eq!(pick_all(&routes, ["hits", "failures"]), [json!([1, 0])]);
    assert!(store.list(List::SlowRequests).is_empty());
    assert_eq!(store.trace(8).len(), 2);
}

#[test]
fn what_a_job_defers_is_not_another_attempt() {
    let mut store = Store::new();
    let after = Event {
        status: ERROR_ONLY,
        flags: FAILED | flag::COUNTED,
        ..job(refusal(NOW - 8))
    };
    store.receive(vec![job(entry(NOW - 9, 7)), after]);
    assert_eq!(
        store.todo(),
        [json!(["exception", "App\\Jobs\\Send", 1, false])]
    );
    assert_eq!(store.runs(RunKind::Job, Order::Latest).len(), 1);
    assert!(store.runs(RunKind::Job, Order::Errors).is_empty());
}

#[test]
fn issues_are_found_while_the_day_is_being_written() {
    let mut store = Store::new();
    store.insert(vec![refusal(NOW)]);
    let day = store.files.write_day(NOW / DAY).unwrap();
    day.execute_batch("BEGIN IMMEDIATE").unwrap();
    store.track();
    assert_eq!(store.todo().len(), 1);
}

/// Each issue of a trace looks for its cause: reading every detail of the trace each time would take minutes.
#[test]
fn the_cause_of_an_issue_is_looked_for_in_a_thousand_details_at_most() {
    let mut store = Store::new();
    let silent = Event {
        status: 502,
        trace_id: 8,
        ..entry(NOW, 7)
    };
    let mut events = vec![http(8, "seen.test", 503); 999];
    events.extend([http(8, "last.test", 504), http(8, "beyond.test", 505)]);
    // Another entry after each one: each detail makes a block.
    let other = Event {
        entry_id: silent.entry_id + 1,
        ..http(8, "elsewhere.test", 599)
    };
    let mut events = events
        .into_iter()
        .flat_map(|event| [event, other.clone()])
        .collect::<Vec<_>>();
    events.push(silent);
    store.receive(events);
    let issues = store.issues(State::Todo);
    assert_eq!(pick(&issues[0], ["cause_host"]), json!(["last.test"]));
}

/// A detail takes 25 bytes, and a thousand of them one block: an entry can hold a million.
#[test]
fn the_details_of_an_entry_are_read_once_for_all_its_issues() {
    let mut store = Store::new();
    for _ in 0..100 {
        store.receive(vec![http(8, "slow.test", 503); 1024]);
    }
    let silent = |key| Event {
        status: 502,
        trace_id: 8,
        ..entry(NOW, key)
    };
    let failures = (1..=1000).map(|key| Event {
        entry_id: http(8, "", 503).entry_id,
        ..silent(key)
    });
    store.insert(failures.collect());
    let start = Instant::now();
    store.track();
    // Less than a second here, and more than a minute when each issue reads them.
    assert!(start.elapsed() < Duration::from_secs(20));
    let issues = store.issues(State::Todo);
    assert_eq!(issues.len(), 1000);
    assert!(
        issues
            .iter()
            .all(|issue| issue["cause_host"] == "slow.test")
    );
}
