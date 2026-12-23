//! Against `protocol/masking.json`, which the tests of every agent read.
use super::*;
use laravel::db::Driver;
use serde::Deserialize;
use std::{collections::HashMap, iter};

#[derive(Deserialize)]
struct Vectors {
    canary: String,
    sql: Vec<Query>,
    sql_values: Vec<Value>,
    long_sql: Vec<LongQuery>,
    messages: Messages,
    queues: Vec<Case>,
    hosts: Vec<Case>,
    lines: Vec<Shortened>,
}

#[derive(Deserialize)]
struct Query {
    dialect: String,
    raw: String,
    masked: String,
}

#[derive(Deserialize)]
struct Value {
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
    let known = [
        ("pgsql", Driver::Postgres),
        ("mysql", Driver::MySql),
        ("sqlite", Driver::Sqlite),
    ];
    HashMap::from(known).get(dialect).copied()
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
fn a_cut_shows_no_value() {
    let canary = vectors().canary;
    for open in ["'", "\"", "/*", "--"] {
        for size in sql::MAX_BYTES - 60..sql::MAX_BYTES + 5 {
            let spaces = " ".repeat(size - 60);
            let raw = format!("select id from t where a = ? {spaces} and b = {open}{canary}");
            let masked = sql(&(raw + &"x".repeat(100)), Driver::MySql);
            assert!(!masked.value.contains(&canary));
        }
    }
}

#[test]
fn a_long_query_is_cut_without_showing_a_value() {
    for query in vectors().long_sql {
        let parts = query.raw.iter().map(|(text, times)| text.repeat(*times));
        let masked = sql(&parts.collect::<String>(), driver(&query.dialect).unwrap());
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
fn what_laravel_copies_in_a_message_is_masked() {
    for (raw, masked) in [
        (
            "the HTTP request to https://api.test/customers returned 422 Unprocessable Entity: John Smith",
            "the HTTP request to https://api.test/? returned 422 Unprocessable Entity",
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
            "relation ? does not exist",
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
