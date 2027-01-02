//! Against `protocol/masking.json`, which the tests of every agent read.
use super::*;
use laravel::db::Driver;
use serde::Deserialize;
use serde_json::value::RawValue;
use std::{borrow::Cow, collections::HashSet, iter};

#[derive(Deserialize)]
struct Vectors {
    canary: String,
    sql: Vec<Query>,
    sql_values: Vec<SqlValue>,
    long_sql: Vec<LongQuery>,
    long_messages: Vec<LongMessage>,
    messages: Messages,
    queues: Vec<Case>,
    hosts: Vec<Case>,
    lines: Vec<Shortened>,
    log: LogCases,
}

#[derive(Deserialize)]
struct LogCases {
    root: String,
    messages: LogMessages,
    contexts: Vec<LogContext>,
}

#[derive(Deserialize)]
struct LogMessages {
    common: Vec<Case>,
}

#[derive(Deserialize)]
struct LogContext {
    context: Box<RawValue>,
    line: String,
}

#[derive(Deserialize)]
struct Query {
    dialect: String,
    raw: String,
    masked: String,
}

#[derive(Deserialize)]
struct SqlValue {
    dialect: String,
    value: String,
}

#[derive(Deserialize)]
struct LongQuery {
    dialect: String,
    raw: Vec<(String, usize)>,
    masked: String,
    cut: bool,
}

#[derive(Deserialize)]
struct LongMessage {
    raw: Vec<(String, usize)>,
    masked: String,
}

/// A long text, of which the file only says how many times each part comes.
fn repeated(parts: &[(String, usize)]) -> String {
    let parts = parts.iter().map(|(text, times)| text.repeat(*times));
    parts.collect()
}

#[derive(Deserialize)]
struct Messages {
    root: String,
    common: Vec<Case>,
}

#[derive(Deserialize)]
struct Case {
    raw: String,
    masked: String,
}

#[derive(Deserialize)]
struct Shortened {
    hex: String,
    max_bytes: usize,
    line: String,
    cut: bool,
}

fn vectors() -> Vectors {
    serde_json::from_str(include_str!("../../../../protocol/masking.json")).unwrap()
}

/// Laravel for Rust speaks to no other database.
fn driver(dialect: &str) -> Option<Driver> {
    match dialect {
        "pgsql" => Some(Driver::Postgres),
        "mysql" => Some(Driver::MySql),
        "sqlite" => Some(Driver::Sqlite),
        _ => None,
    }
}

#[test]
fn a_query_keeps_its_names_and_loses_its_values() {
    for query in vectors().sql {
        let Some(driver) = driver(&query.dialect) else {
            continue;
        };
        let masked = sql(&query.raw, driver);
        assert_eq!(masked.value, query.masked, "{}", query.raw);
        assert!(!masked.is_cut);
        if driver == Driver::MySql {
            assert_eq!(sql(&query.raw, Driver::MariaDb), masked);
        }
    }
}

#[test]
fn no_form_of_a_value_is_sent() {
    let vectors = vectors();
    for case in vectors.sql_values {
        let Some(driver) = driver(&case.dialect) else {
            continue;
        };
        for start in ["where", "where a = 'x' and"] {
            let raw = format!("select id from orders {start} ref = {}", case.value);
            let masked = sql(&raw, driver).value;
            assert!(!masked.contains(&vectors.canary), "{raw}: {masked}");
            let is_read = masked.starts_with("select id from orders where ");
            assert!(is_read || masked == "[masked SQL]", "{raw}: {masked}");
        }
    }
}

#[test]
fn an_apostrophe_that_was_not_escaped_hides_the_query() {
    for driver in [Driver::Postgres, Driver::MySql, Driver::Sqlite] {
        for raw in [
            "select * from t where a = 'rue de l'Abbé Smith d'Arc'",
            "insert into t values ('d'Arc l'Abbé Smith', 'b')",
        ] {
            assert_eq!(sql(raw, driver).value, "[masked SQL]");
        }
    }
    for (raw, driver) in [
        ("select E'rue d'Smith l'Abbe'", Driver::Postgres),
        (r#"select "a "Smith" b""#, Driver::MySql),
        (r#"select * from t where a = "a "Smith" b""#, Driver::Sqlite),
    ] {
        assert_eq!(sql(raw, driver).value, "[masked SQL]");
    }
}

#[test]
fn a_cut_shows_no_value() {
    let canary = vectors().canary;
    for (driver, open) in [
        (Driver::MySql, "'"),
        (Driver::MySql, "\""),
        (Driver::MySql, "/*"),
        (Driver::MySql, "--"),
        (Driver::MySql, "'\\' "),
        (Driver::MySql, "\"\\\" "),
        (Driver::Postgres, "E'\\' "),
        (Driver::Postgres, "$$"),
        (Driver::Postgres, "/*/**/"),
        (Driver::Sqlite, "[d'a] and c = '"),
        (Driver::Sqlite, "["),
    ] {
        for size in sql::MAX_BYTES - 60..sql::MAX_BYTES + 5 {
            let spaces = " ".repeat(size - 60);
            let raw = format!("select id from t where a = ? {spaces} and b = {open}{canary}");
            let masked = sql(&(raw + &"x".repeat(100)), driver);
            assert!(!masked.value.contains(&canary));
        }
    }
}

#[test]
fn a_long_query_is_cut_without_showing_a_value() {
    for query in vectors().long_sql {
        let masked = sql(&repeated(&query.raw), driver(&query.dialect).unwrap());
        assert_eq!((masked.value, masked.is_cut), (query.masked, query.cut));
    }
}

#[test]
fn a_message_loses_what_looks_like_data() {
    let Messages { root, common } = vectors().messages;
    for case in common {
        assert_eq!(message(&case.raw, &root).value, case.masked, "{}", case.raw);
    }
}

#[test]
fn the_end_of_a_long_message_shows_no_value() {
    for case in vectors().long_messages {
        let masked = message(&repeated(&case.raw), "");
        assert_eq!((masked.value, masked.is_cut), (case.masked, true));
    }
}

#[test]
fn a_value_next_to_another_is_masked() {
    for (raw, masked) in [
        (
            "To ann@example.com|bob@example.com/eve@example.com",
            "To [email][email][email]",
        ),
        ("dial f:Smith@f:James@f:Bob@", "dial f:?@f:Bob@"),
    ] {
        assert_eq!(message(raw, "").value, masked);
    }
}

#[test]
fn a_value_that_a_cut_leaves_open_is_masked() {
    let error = "invalid input syntax for type integer: ";
    let raw = format!("{error}\"James\" Smith {}\"", "a ".repeat(5000));
    assert_eq!(message(&raw, "").value, format!("{error}?"));
    // The end of a copy is not read either, but nothing is left of it.
    let request = "of \"Acme\": the HTTP request to https://api.test returned 500 Error";
    let raw = format!("{request}: {}", "a ".repeat(5000));
    assert_eq!(message(&raw, "").value, request.replace("\"Acme\"", "?"));
}

#[test]
fn a_type_named_after_a_secret_is_not_an_element() {
    let raw = "Json<LoginToken>::decode failed, not an Option<Token>";
    assert_eq!(message(raw, "").value, raw);
}

#[test]
fn what_laravel_copies_in_a_message_is_masked() {
    for (raw, masked) in [
        (
            "the HTTP request to https://api.test/customers returned 422 Unprocessable Entity: John Smith",
            "the HTTP request to https://api.test/? returned 422 Unprocessable Entity",
        ),
        (
            "the response of https://api.test (200) can't be decoded (its body starts: Smith): x",
            "the response of https://api.test (200) can't be decoded (its body starts:",
        ),
        (
            "called `Option::unwrap()` on a `None` value, for `Smith`",
            "called `Option::unwrap()` on a `None` value, for ?",
        ),
        (
            "called `Result::unwrap()` on an `Err` value: \"Smith\"",
            "called `Result::unwrap()` on an `Err` value: ?",
        ),
        (
            "missing field `price` of `Smith`, unknown field `James`",
            "missing field `price` of ?, unknown field ?",
        ),
        (
            "called `Result::unwrap_err()` on an `Ok` value: Smith, called `Ada` on a `None` value",
            "called `Result::unwrap_err()` on an `Ok` value: Smith, called ? on a ? value",
        ),
        (
            "duplicate field `price`, missing field `Ada Smith`",
            "duplicate field `price`, missing field ?",
        ),
        (
            "the command `bash import.sh bob` failed with exit code 2\n\nOutput:\nJohn\n\nError output:\nSmith",
            "the command ? failed with exit code 2",
        ),
        (
            "the command `a` was killed by a signal\n\nError output:\nSmith",
            "the command ? was killed by a signal",
        ),
        (
            "relation \"users\" does not exist (Connection: pgsql, Driver: PostgreSQL, SQL: select Smith)",
            "relation \"users\" does not exist",
        ),
        // The other service may have copied an error of its own database.
        (
            "sync of 'Acme' failed: the HTTP request to https://api.test returned 500 Error: can't save 'x' for Smith (Connection: pgsql, SQL: insert)",
            "sync of ? failed: the HTTP request to https://api.test returned 500 Error",
        ),
        // A database does not escape the quotes of a value.
        (
            "Duplicate entry 'James' Smith' for key 'users.name' (Connection: mysql, Driver: MySQL, SQL: insert)",
            "Duplicate entry ?",
        ),
        (
            "can't read near 'Smith (Connection: mysql, Driver: MySQL, SQL: insert)",
            "can't read near ?",
        ),
        (
            "invalid input syntax for type integer: \"James\" Smith\" (Connection: pgsql, Driver: PostgreSQL, SQL: insert)",
            "invalid input syntax for type integer: ?",
        ),
        (
            "ungültige Eingabesyntax für Typ integer: »James« Smith« (Connection: pgsql, Driver: PostgreSQL, SQL: insert)",
            "ungültige Eingabesyntax für Typ integer: ?",
        ),
        (
            "insert on table \"orders\" violates foreign key constraint \"fk\" (Connection: pgsql, Driver: PostgreSQL, SQL: insert)",
            "insert on table ? violates foreign key constraint ?",
        ),
        (
            "invalid input syntax for type json: \"Smith (Connection: pgsql, Driver: PostgreSQL, SQL: insert)",
            "invalid input syntax for type json: ?",
        ),
        (
            "9://h.test/Smith and 9://Smith:James@h.test",
            "9://h.test/? and 9://[masked]",
        ),
    ] {
        assert_eq!(message(raw, "").value, masked);
    }
}

#[test]
fn what_a_service_answers_is_masked() {
    for (raw, masked) in [
        (
            "Resend rejected the email with HTTP 422: no account for Smith",
            "Resend rejected the email with HTTP 422",
        ),
        (
            "GitHub refused the token exchange with HTTP 400 and `invalid_grant`: Smith left",
            "GitHub refused the token exchange with HTTP 400 and ?",
        ),
        (
            "AI provider `openai` rate limited the request: Smith asked too much",
            "AI provider ? rate limited the request",
        ),
        (
            "AI provider `openai` is overloaded: Smith",
            "AI provider ? is overloaded",
        ),
        (
            "AI provider `openai` has insufficient credits: account of Smith",
            "AI provider ? has insufficient credits",
        ),
        (
            "AI provider `openai` returned an error: Smith is ill",
            "AI provider ? returned an error",
        ),
        (
            "the model refused the request: I can't tell where Smith lives",
            "the model refused the request",
        ),
        (
            "structured output failed validation: Smith is not a number",
            "structured output failed validation",
        ),
    ] {
        assert_eq!(message(raw, "").value, masked);
    }
}

#[test]
fn a_message_is_read_then_sent_within_limits() {
    let long = message(&"word ".repeat(300), "");
    assert_eq!((long.value.len(), long.is_cut), (1024, true));
    // What is read ends in the middle of a character.
    let unread = message(
        &iter::repeat_n('é', 5000).chain([' ']).collect::<String>(),
        "",
    );
    assert!(unread.is_cut);
}

#[test]
fn a_queue_and_a_host_lose_the_accounts_they_name() {
    let vectors = vectors();
    for case in vectors.queues {
        assert_eq!(queue(&case.raw), case.masked);
    }
    for case in vectors.hosts {
        assert_eq!(host(&case.raw), case.masked);
    }
}

#[test]
fn a_line_has_no_control_character_and_no_half_character() {
    for case in vectors().lines {
        let digits = case.hex.as_bytes().chunks(2).map(str::from_utf8);
        let bytes = digits.map(|pair| u8::from_str_radix(pair.unwrap(), 16).unwrap());
        // A text in Rust is always valid.
        let Ok(raw) = String::from_utf8(bytes.collect()) else {
            continue;
        };
        let line = Text::line(&raw, case.max_bytes);
        assert_eq!((line.value, line.is_cut), (case.line, case.cut));
    }
}

#[test]
fn a_line_keeps_the_numbers_that_lead_to_an_order_or_a_user() {
    let LogCases { root, messages, .. } = vectors().log;
    for case in messages.common {
        assert_eq!(
            line(&case.raw, &[], &root).value,
            case.masked,
            "{}",
            case.raw
        );
    }
}

#[test]
fn data_gives_its_names_its_numbers_and_nothing_of_its_texts() {
    for case in vectors().log.contexts {
        let raw = case.context.get();
        let masked = line(&format!("Order {raw}"), &[], "");
        assert_eq!(masked.value, format!("Order {{{}}}", case.line), "{raw}");
    }
}

#[test]
fn a_line_hides_at_least_what_an_error_hides_except_short_numbers() {
    let words = |text: &str| -> HashSet<String> {
        let words = text.split(|char: char| !char.is_alphabetic());
        words.map(str::to_owned).collect()
    };
    for case in vectors().messages.common {
        let shown = words(&line(&case.raw, &[], "").value);
        let known = words(&message(&case.raw, "").value);
        assert!(shown.is_subset(&known), "{}: {shown:?}", case.raw);
    }
}

fn number(key: impl Into<Cow<'static, str>>) -> Field {
    Field {
        key: key.into(),
        value: Value::Text("1".to_owned()),
    }
}

#[test]
fn the_data_of_a_line_has_bounds() {
    let many: Vec<_> = (0..1000).map(|index| number(format!("k{index}"))).collect();
    let masked = line("", &many, "").value;
    assert_eq!(masked.split(' ').count(), MAX_FIELDS);
    assert!(masked.ends_with("k49=1"));
    let deep = (0..10).fold(number("id"), |field, _| Field {
        key: "in".into(),
        value: Value::Fields(vec![field]),
    });
    assert_eq!(line("", &[deep], "").value, "in.in.in.in.in=?");
}

#[test]
fn a_line_is_cut_with_its_data() {
    let long: Vec<_> = (0..40)
        .map(|index| number(format!("{}{index}", "k".repeat(60))))
        .collect();
    let masked = line("Order paid", &long, "");
    assert!(masked.value.starts_with("Order paid kkk"));
    assert_eq!((masked.value.len(), masked.is_cut), (1024, true));
    assert!(line(&format!("{{\"id\":1}}{}", " ".repeat(9000)), &[], "").is_cut);
}

#[test]
fn a_field_that_a_value_follows_is_masked_with_it() {
    for raw in ["missing field `pin`: 482913", "missing field `pin` = Smith"] {
        let line = log::line(raw, &[], "").value;
        assert!(
            line.starts_with("missing field ?") && line.ends_with('?'),
            "{line}"
        );
    }
}

#[test]
fn json_that_may_be_cut_is_hidden_with_what_follows() {
    let body = "x".repeat(message::MAX_BYTES);
    let raw = format!(r#"Sent {{"session":91234567,"body":"{body}"}} to ada@example.test"#);
    let line = log::line(readable_message(&raw), &[], "");
    assert_eq!((&*line.value, line.is_cut), ("Sent {?}", true));
}

#[test]
fn a_text_that_is_not_json_is_read_as_text() {
    for (raw, masked) in [
        (r#"Sent {"id":7,"name":"Smith""#, "Sent {?:7,?:?"),
        (r#"Sent {"id" 7} ]"#, "Sent {? 7} ]"),
        (r#"Sent {"a":[1,{"id":7}}"#, "Sent {?:[1,{?:7}}"),
        (r#"Sent {"id":7]"#, "Sent {?:7]"),
    ] {
        assert_eq!(line(raw, &[], "").value, masked);
    }
    let nested = format!("Sent {}{}", "[".repeat(4000), "]".repeat(4000));
    assert!(line(&nested, &[], "").value.len() <= 1024);
}

#[test]
fn no_hint_misses_what_its_pattern_replaces() {
    let Vectors {
        messages,
        queues,
        log,
        ..
    } = vectors();
    let cases = [messages.common, queues, log.messages.common];
    let texts: Vec<_> = cases.iter().flatten().map(|case| &*case.raw).collect();
    // What a pattern leaves may also be next to another text.
    let pairs = texts.windows(2).map(<[&str]>::concat);
    for text in pairs.chain(texts.iter().map(|&text| text.to_owned())) {
        for patterns in [&message::COPIES, &message::DATA, &log::LINE] {
            assert_eq!(patterns.missed(&text), None, "{text}");
        }
    }
}
