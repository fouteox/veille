use super::*;

/// Enough lines for several blocks, with the number of each.
const MANY: u64 = 2_000;

/// Long, so that few lines make several blocks.
fn order(n: u64) -> String {
    format!("Order {} paid with {n:<300x}", 100_000 + n)
}

pub fn found(page: &LogPage) -> Vec<&str> {
    let lines = page.lines.iter();
    lines.map(|found| found.line.message.as_str()).collect()
}

impl Store {
    fn search(&self, search: &Search) -> LogPage {
        self.reader().log(search, Duration::from_mins(1)).unwrap()
    }

    pub fn look_for(&self, words: &str) -> LogPage {
        self.search(&Search {
            q: words.into(),
            ..Search::default()
        })
    }

    /// Every page of a search, each one from where the previous one stopped, with this time for each.
    pub fn pages(&self, mut search: Search, time: Duration) -> Vec<LogPage> {
        let mut pages = Vec::new();
        loop {
            let page = self.reader().log(&search, time).unwrap();
            search.before = page.next;
            pages.push(page);
            if search.before.is_none() {
                return pages;
            }
        }
    }

    /// As many lines of the last hour, in writes of this size, in the trace of their number.
    fn log_many(&mut self, by: usize) {
        let numbers = (1..=MANY).collect::<Vec<_>>();
        for numbers in numbers.chunks(by) {
            let line = |n: &u64| logged(NOW - 3600 + n / 10, *n, level::INFO, &order(*n));
            self.insert(numbers.iter().map(line).collect());
        }
    }

    /// The lines of each block, and whether it is finished.
    fn blocks(&self) -> Vec<(u64, bool)> {
        let db = self.files.read_day(self.now / DAY).unwrap();
        let mut blocks = db
            .prepare("SELECT lines, filter IS NOT NULL FROM line ORDER BY id")
            .unwrap();
        let blocks = blocks.query_map([], |row| row.try_into()).unwrap();
        blocks.collect::<rusqlite::Result<_>>().unwrap()
    }
}

#[test]
fn a_search_finds_the_lines_that_hold_its_words() {
    let mut store = Store::new();
    assert_eq!(
        to_json(store.look_for("")),
        json!({"lines": [], "next": null, "reached_us": null, "any": false})
    );
    store.insert(vec![
        entry(NOW, 7),
        line(NOW, 9, level::INFO, "Before an error"),
    ]);
    assert!(!store.look_for("").any);

    store.insert(vec![
        logged(NOW - 9, 1, level::INFO, "Order 290255 paid"),
        Event {
            flags: DETAIL | flag::CUT_TEXT,
            ..logged(NOW - 7, u64::MAX, level::ERROR, "ORDER 290255 refused")
        },
        logged(NOW - 8, 1, level::WARNING, "Order 1290255 is late"),
    ]);
    let page = store.look_for("order 290255");
    assert_eq!(
        to_json(&page),
        json!({"lines": [
            {"trace_id": u64::MAX.to_string(), "start_us": (NOW - 7) * 1_000_000, "level": 400, "message": "ORDER 290255 refused", "cut": true},
            {"trace_id": "1", "start_us": (NOW - 9) * 1_000_000, "level": 200, "message": "Order 290255 paid", "cut": false},
        ], "next": null, "reached_us": (NOW - 9) * 1_000_000, "any": true})
    );
    // In the order of their time, whatever that of their arrival.
    assert_eq!(
        found(&store.look_for("")),
        [
            "ORDER 290255 refused",
            "Order 1290255 is late",
            "Order 290255 paid"
        ]
    );
    let from = |level| {
        let page = store.search(&Search {
            level,
            ..Search::default()
        });
        page.lines.len()
    };
    let levels = [level::INFO, level::WARNING, level::ERROR, level::CRITICAL];
    assert_eq!(levels.map(from), [3, 2, 1, 0]);
    assert!(store.look_for("absent").any);
    // Each text would add its own sum to every minute.
    let day = store.files.read_day(NOW / DAY).unwrap();
    let sums = "SELECT count(*) FROM minute WHERE kind IN (?1, ?2)";
    let kinds = [Kind::Log, Kind::Line].map(u8::from);
    let sums = day.query_row(sums, kinds, |row| row.get::<_, u64>(0));
    assert_eq!(sums.unwrap(), 0);
}

#[test]
fn a_search_stays_in_its_period() {
    let mut store = Store::new();
    store.now = NOW - 2 * DAY;
    store.insert(vec![logged(NOW - 2 * DAY, 1, level::INFO, "two days ago")]);
    store.now = NOW;
    store.insert(vec![
        // Received late.
        logged(NOW - 5 * HOUR, 1, level::INFO, "five hours ago"),
        logged(NOW, 1, level::INFO, "now"),
    ]);
    let during = |period| {
        let page = store.search(&Search {
            period,
            ..Search::default()
        });
        found(&page).len()
    };
    assert_eq!(
        [Period::Hour, Period::Day, Period::Week].map(during),
        [1, 2, 3]
    );
    // Older than the period, a line still tells that the application sends its log.
    store.now = NOW + 3 * DAY;
    let page = store.look_for("");
    assert_eq!((page.lines.len(), page.any), (0, true));
}

#[test]
fn small_writes_are_gathered_in_finished_blocks_without_losing_a_line() {
    // So few lines in each write that the number of blocks decides, then their size.
    for by in [2, 700] {
        let mut store = Store::new();
        store.log_many(by);
        let blocks = store.blocks();
        assert_eq!(blocks.iter().map(|(lines, _)| lines).sum::<u64>(), MANY);
        let finished = blocks.iter().filter(|(_, finished)| *finished).count();
        let open = blocks.len() - finished;
        // All of them hold 600 KB, and a finished one 256.
        assert_eq!(finished, 2);
        assert!(open <= 256, "{open}");
        // A small write leaves the previous ones as they are: to gather them each time would cost far more.
        assert_eq!(open > 1, by == 2, "{open}");

        for n in [1, MANY / 2, MANY] {
            let page = store.look_for(&format!("ORDER {}", 100_000 + n));
            assert_eq!(found(&page), [order(n)]);
            assert_eq!(store.trace(n).len(), 1);
        }
        assert!(store.look_for("paid absent").lines.is_empty());
    }
}

#[test]
fn a_search_goes_on_from_where_it_stopped() {
    let mut store = Store::new();
    store.log_many(200);
    store.now += DAY;
    store.insert(vec![logged(store.now - 1, 1, level::INFO, "Order 1 paid")]);
    let search = |q: &str| Search {
        q: q.into(),
        period: Period::Week,
        ..Search::default()
    };
    // Page after page, or block after block when the time is short.
    for time in [Duration::from_mins(1), Duration::ZERO] {
        let pages = store.pages(search("paid"), time);
        assert!(pages.iter().all(|page| page.lines.len() <= 100));
        let mut traces = pages
            .iter()
            .flat_map(|page| &page.lines)
            .map(|found| found.trace_id.parse::<u64>().unwrap())
            .collect::<Vec<_>>();
        traces.sort_unstable();
        assert_eq!(traces, iter::once(1).chain(1..=MANY).collect::<Vec<_>>());
    }
    let pages = store.pages(search("100001"), Duration::ZERO);
    assert!(pages.len() > 2);
    assert_eq!(pages.iter().flat_map(found).count(), 1);
    let reached = pages.iter().map(|page| page.reached_us.unwrap());
    assert!(reached.is_sorted_by(|later, earlier| later >= earlier));
}

#[test]
fn a_search_goes_on_while_its_lines_are_gathered() {
    let mut store = Store::new();
    let line = |n| logged(NOW, 1, level::INFO, &format!("early {n}"));
    store.insert((0..150).map(line).collect());
    let mut search = Search {
        q: "early".into(),
        ..Search::default()
    };
    search.before = store.search(&search).next;
    store.log_many(700);
    assert_eq!(store.search(&search).lines.len(), 50);
}

#[test]
fn a_block_that_lacks_what_is_wanted_is_not_read() {
    let mut store = Store::new();
    store.log_many(700);
    let day = store.files.write_day(NOW / DAY).unwrap();
    // To read it would be an error.
    day.execute("UPDATE line SET block = 9 WHERE filter IS NOT NULL", [])
        .unwrap();
    assert!(store.look_for("absent").lines.is_empty());
    assert!(store.trace(MANY + 1).is_empty());
}

#[test]
fn a_place_is_read_from_an_address() {
    let read = |place: &str| serde_json::from_value::<Search>(json!({"before": place}));
    let place = read("20000-12").unwrap().before.unwrap();
    assert_eq!(to_json(place), "20000-12");
    for wrong in ["", "12", "a-1", "1-a", "-1-1"] {
        assert!(read(wrong).is_err(), "{wrong}");
    }
}

#[test]
fn a_damaged_block_only_hides_its_own_lines() {
    let mut store = Store::new();
    store.insert(vec![logged(NOW, 1, level::INFO, "first")]);
    store.insert(vec![logged(NOW, 1, level::INFO, "second")]);
    let day = store.files.write_day(NOW / DAY).unwrap();
    day.execute("UPDATE line SET block = x'00' WHERE id = 1", [])
        .unwrap();
    assert_eq!(found(&store.look_for("")), ["second"]);
    assert_eq!(store.trace(1).len(), 1);
    store.log_many(700);
    assert_eq!(found(&store.look_for("second")), ["second"]);
}

/// The file of today may come from an older Veille, and those of the days before always stay as they are.
#[test]
fn the_files_of_an_older_version_are_read_without_their_lines() {
    let mut store = Store::new();
    let forget = |store: &Store| {
        let day = store.files.write_day(store.now / DAY).unwrap();
        day.execute_batch("DROP TABLE line").unwrap();
        day.pragma_update(None, "user_version", 2).unwrap();
    };
    store.insert(vec![entry(NOW, 7)]);
    forget(&store);
    store.now += DAY;
    store.writer = Writer::open(&store.files, store.now).unwrap();
    forget(&store);
    assert!(!store.look_for("").any);
    assert_eq!(store.trace(9).len(), 1);

    store.writer = Writer::open(&store.files, store.now).unwrap();
    store.insert(vec![logged(store.now, 9, level::INFO, "after the update")]);
    assert_eq!(found(&store.look_for("")), ["after the update"]);
    assert_eq!(
        pick_all(&store.trace(9), ["kind", "label"]),
        [
            json!(["request", "GET /7"]),
            json!(["log", "after the update"])
        ]
    );
}

#[test]
fn a_trace_shows_every_line_of_its_log_once() {
    let mut store = Store::new();
    let sent = |event| Event {
        trace_id: 9,
        ..event
    };
    store.insert(vec![
        sent(refusal(NOW)),
        line(NOW - 1, 9, level::INFO, "Order ? received"),
        sent(query(NOW, 9)),
        Event {
            flags: DETAIL | flag::CUT_TEXT,
            ..logged(NOW - 1, 9, level::INFO, "Order 290255 received")
        },
        logged(NOW - 2, 9, level::ERROR, "No stock"),
        logged(NOW, 8, level::INFO, "Another trace"),
    ]);
    let trace = store.trace(9);
    assert_eq!(
        pick_all(&trace, ["kind", "flags", "status", "label"]),
        [
            json!(["request", FAILED, 500, "GET /1"]),
            json!(["log", DETAIL, 400, "No stock"]),
            json!(["log", DETAIL | flag::CUT_TEXT, 200, "Order 290255 received"]),
            json!(["query", DETAIL, 200, "select 9"]),
        ]
    );
    // The dashboard puts a line under its entry, and gives the same text to those of the same key.
    let known = ["entry_id", "key"];
    let second = key("Order 290255 received").to_string();
    assert_eq!(pick(&trace[2], known), json!(["7", second]));
    // Without any entry, whatever the day.
    store.now += 3 * DAY;
    assert_eq!(
        pick_all(&store.trace(8), ["kind", "label"]),
        [json!(["log", "Another trace"])]
    );
}

#[test]
fn a_job_that_took_days_keeps_its_first_lines() {
    let mut store = Store::new();
    store.insert(vec![logged(NOW, 9, level::INFO, "Import started")]);
    store.now += 4 * DAY;
    store.insert(vec![Event {
        trace_id: 9,
        ..entry(NOW, 1)
    }]);
    assert_eq!(
        pick_all(&store.trace(9), ["label"]),
        [json!(["GET /1"]), json!(["Import started"])]
    );
}

#[test]
fn a_trace_dated_tomorrow_by_its_machine_keeps_its_lines() {
    let mut store = Store::new();
    store.insert(vec![
        Event {
            trace_id: 9,
            ..entry(NOW + DAY, 1)
        },
        logged(NOW + DAY, 9, level::INFO, "Ahead"),
    ]);
    assert_eq!(store.trace(9).len(), 2);
}

#[test]
fn a_line_that_was_lost_is_found_before_an_error() {
    let mut store = Store::new();
    let of = |entry_id, event| Event {
        trace_id: 9,
        entry_id,
        ..event
    };
    let repeated = Event {
        flags: FAILED | flag::COUNTED,
        ..entry(NOW + 9, 2)
    };
    store.insert(vec![
        of(1, entry(NOW, 1)),
        of(1, line(NOW, 9, level::INFO, "order ?")),
        of(
            1,
            line(NOW + 1, 9, level::INFO, "lost before the error of 1"),
        ),
        // What follows an entry repeats its lines.
        of(2, repeated),
        of(2, line(NOW, 9, level::INFO, "order ?")),
        of(
            2,
            line(NOW + 1, 9, level::INFO, "lost before the error of 1"),
        ),
        of(1, logged(NOW, 9, level::INFO, "order 290255")),
        of(3, refusal(NOW)),
        of(
            3,
            line(NOW + 2, 9, level::INFO, "lost before the error of 3"),
        ),
    ]);
    // A job that runs three days later, and never ends.
    store.now += 3 * DAY;
    store.insert(vec![of(
        4,
        logged(NOW + 3 * DAY, 9, level::INFO, "line of 4"),
    )]);
    let texts = |every_line| {
        let events = store.reader().trace(9, every_line).unwrap().into_iter();
        let logs = events.filter(|event| event.kind == "log");
        logs.map(|event| event.label).collect::<Vec<_>>()
    };
    assert_eq!(
        texts(true),
        [
            "order 290255",
            "lost before the error of 1",
            "lost before the error of 3",
            "line of 4"
        ]
    );
    // An assistant only reads what explains an error.
    assert_eq!(texts(false).len(), 5);
    assert!(!texts(false).iter().any(|text| text.starts_with("line")));
}

#[test]
fn a_talkative_trace_keeps_its_entries_its_warnings_its_queries_and_what_precedes_an_error() {
    let mut store = Store::new();
    let lines = (0..3000).map(|n| {
        logged(
            NOW,
            9,
            if n == 2999 {
                level::WARNING
            } else {
                level::DEBUG
            },
            &format!("line {n}"),
        )
    });
    let before_error = [
        logged(NOW + 1, 9, level::INFO, "order 290255"),
        line(NOW + 1, 9, level::INFO, "order ?"),
    ];
    let after = [entry(NOW + 60, 7), query(NOW + 60, 9)];
    store.insert(lines.chain(before_error).chain(after).collect());
    let events = store.trace(9);
    assert_eq!(events.len(), 2001);
    assert_eq!(
        pick_all(&events[..4], ["label"]),
        [
            json!(["GET /7"]),
            json!(["line 2999"]),
            json!(["order 290255"]),
            json!(["select 9"])
        ]
    );
}
