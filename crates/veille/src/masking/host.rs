use super::{ascii, pattern};
use fancy_regex::Regex;
use std::sync::LazyLock;

/// Between two dots, a number or a token names an account. An IP address or the region of a provider
/// ("eu-west-3") stays readable.
static ACCOUNT: LazyLock<Regex> = LazyLock::new(|| {
    pattern(&ascii(
        r"(?<![^.])(?=[^.:]*\d{5}|(?=[^.:]{16})(?:[^.:\d]*\d){4})[^.:]++",
    ))
});

/// The host of an outgoing request, which is all that is sent of its address.
pub(crate) fn host(host: &str) -> String {
    let masked = ACCOUNT.try_replacen(host, 0, "*");
    masked.map_or_else(|_| "*".to_owned(), Into::into)
}
