//! What is sent is masked here first, in the application. `protocol/masking.json` holds what every agent of
//! Veille must mask, whatever its language.
mod host;
mod log;
mod message;
mod sql;
mod stack;
#[cfg(test)]
mod tests;
mod text;

pub(crate) use host::host;
pub(crate) use log::{Field, MAX_FIELDS, MAX_PLAIN, Value, line};
pub(crate) use message::{message, queue, readable_message};
pub(crate) use sql::{readable_sql, sql};
pub(crate) use stack::{Call, caller, is_application, is_laravel, named_function, place, stack};
pub(crate) use text::Text;

use fancy_regex::Regex;

#[expect(
    clippy::expect_used,
    reason = "a constant pattern that the tests compile"
)]
fn pattern(regex: &str) -> Regex {
    Regex::new(regex).expect("a valid pattern")
}

/// The same pattern, whose classes only know ASCII. Every agent must mask the same, and some read bytes.
fn ascii(regex: &str) -> String {
    let classes = [
        (r"\w", "[[:word:]]"),
        (r"\d", "[[:digit:]]"),
        (r"\s", "[[:space:]]"),
        (r"\S", "[^[:space:]]"),
        (
            r"\b",
            "(?:(?<=[[:word:]])(?![[:word:]])|(?<![[:word:]])(?=[[:word:]]))",
        ),
    ];
    let replace = |regex: String, (class, ascii): &(&str, &str)| regex.replace(class, ascii);
    classes.iter().fold(regex.to_owned(), replace)
}
