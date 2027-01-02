//! The limits of a read, and the indexes that keep it short.
use super::{super::window::rows, *};
use rusqlite::Connection;

#[test]
fn a_read_ends_at_its_time_limit() {
    let store = Store::new();
    let reader = Reader {
        time_limit: Duration::from_millis(50),
        ..store.reader()
    };
    let window = reader.open(NOW).unwrap();
    // About a minute of work.
    let long = "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 100000000)
        SELECT max(i) FROM n";
    let read = window.db.query_row(long, [], |row| row.get::<_, u64>(0));
    let code = read.unwrap_err().sqlite_error_code();
    assert_eq!(code, Some(rusqlite::ErrorCode::OperationInterrupted));
}

#[test]
fn an_answer_stops_at_four_megabytes() {
    let store = Store::new();
    let window = store.reader().open(NOW).unwrap();
    let kilobytes = |count: u32| {
        let sql = "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < ?1)
            SELECT json_quote(printf('%1022c', 'x')) FROM n";
        rows(&window.db, sql, [count])
    };
    assert_eq!(kilobytes(4096).unwrap().len(), 4096);
    assert_eq!(kilobytes(4097).unwrap().len(), 4096);
}

/// How SQLite reads the files for this query.
fn plan(db: &Connection, sql: &str) -> String {
    let mut plan = db.prepare(&format!("EXPLAIN QUERY PLAN {sql}")).unwrap();
    let plan = plan.query_map([], |row| row.get::<_, String>("detail"));
    let plan = plan.unwrap().collect::<rusqlite::Result<Vec<_>>>().unwrap();
    plan.join("\n")
}

#[test]
fn no_screen_reads_every_entry_of_a_day() {
    let store = Store::new();
    let entries = store.reader().entries(Period::Day).unwrap();
    for (sql, index) in [
        (include_str!("../queries/slow_requests.sql"), "entry_slow"),
        (include_str!("../queries/n_plus_one.sql"), "entry_repeat"),
        (include_str!("../queries/exceptions.sql"), "entry_failure"),
    ] {
        let plan = plan(&entries.db, sql);
        let index = format!("INDEX {index} (start_us>? AND start_us<?)");
        assert!(plan.contains(&index), "{plan}");
        assert!(!plan.contains("SCAN entry"), "{plan}");
    }
    let db = store.files.read_day(NOW / DAY).unwrap();
    for (sql, index) in [
        (
            "SELECT * FROM entry WHERE trace_id = 1",
            "entry_trace (trace_id=?)",
        ),
        (
            "SELECT * FROM detail WHERE trace_id = 1",
            "detail_entry (trace_id=?)",
        ),
        (
            "SELECT * FROM detail WHERE trace_id = 1 AND entry_id = 1",
            "detail_entry (trace_id=? AND entry_id=?)",
        ),
        (
            "SELECT * FROM entry WHERE kind <> 1 AND kind = 2 AND key = 5 ORDER BY start_us DESC",
            "entry_run (kind=? AND key=?)",
        ),
        ("SELECT * FROM symptom", "entry_failed_command (trace_id=?)"),
    ] {
        let plan = plan(&db, sql);
        assert!(plan.contains(&format!("INDEX {index}")), "{plan}");
        assert!(!plan.contains("ORDER BY"), "{plan}");
    }
}

#[test]
fn the_issues_of_a_trace_are_found_without_reading_its_day_nor_the_others() {
    let store = Store::new();
    let db = store.files.read_day(NOW / DAY).unwrap();
    store.files.attach_durable(&db).unwrap();
    let sql = include_str!("../queries/issues_of_trace.sql").replace("?1", "1");
    let plan = plan(&db, &sql);
    let entries = "SEARCH entry USING INDEX entry_trace (trace_id=?)";
    assert_eq!(plan.matches(entries).count(), 3, "{plan}");
    assert!(plan.contains("SEARCH durable.issue USING INDEX"), "{plan}");
    assert!(!plan.contains("SCAN entry"), "{plan}");
    assert!(!plan.contains("SCAN durable.issue"), "{plan}");
}

/// On a full disk too, the dashboard answers.
#[test]
fn the_texts_of_the_issues_are_not_sorted() {
    let store = Store::new();
    let sql = include_str!("../queries/issues.sql").replace('$', "state = 0");
    let sql = sql.replace("?1", "1").replace("?2", "false");
    let plan = plan(&store.files.read_durable().unwrap(), &sql);
    let sort = plan.find("USE TEMP B-TREE FOR ORDER BY").unwrap();
    let texts = plan.find("SEARCH issue USING INTEGER PRIMARY KEY");
    assert!(texts.is_some_and(|texts| sort < texts), "{plan}");
}

#[test]
fn the_log_of_an_issue_is_found_without_reading_its_day() {
    let store = Store::new();
    let db = store.files.read_durable().unwrap();
    store.files.attach(&db, NOW / DAY, "day").unwrap();
    let sql = include_str!("../queries/last_details.sql").replace("?1", "1");
    let plan = plan(&db, &sql);
    let index = "INDEX detail_entry (trace_id=? AND entry_id=?)";
    assert!(plan.contains(index), "{plan}");
    assert!(!plan.contains("SCAN"), "{plan}");
}

#[test]
fn the_page_of_an_error_does_not_read_the_slow_requests_nor_the_repeated_queries() {
    let mut store = Store::new();
    store.receive(vec![refusal(NOW - 60)]);
    let steps = |store: &Store| {
        let window = store.reader().occurrences(1, Period::Day).unwrap();
        let sql = include_str!("../queries/occurrences.sql");
        let mut occurrences = window.db.prepare(sql).unwrap();
        let found = occurrences.query_map([], |_| Ok(())).unwrap().count();
        assert_eq!(found, 1);
        occurrences.get_status(rusqlite::StatementStatus::VmStep)
    };
    let alone = steps(&store);
    let others = (0..100).flat_map(|_| [slow(NOW - 90), issues::repeated(NOW - 90)]);
    store.insert(others.collect());
    // SQLite still goes over the index of the others, in 8 steps each. Reading them takes 32.
    let more = steps(&store) - alone;
    assert!(more < 200 * 16, "{more}");
}
