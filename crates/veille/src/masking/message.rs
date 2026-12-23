//! A free text may hold anything. What can be recognized as data is masked, which leaves out a name written
//! without quotes: the `VEILLE_MASK_MESSAGES` setting exists for that.
use super::{
    ascii, pattern,
    text::{Text, start},
};
use fancy_regex::Regex;
use std::sync::LazyLock;
use veille_protocol::MAX_MESSAGE;

/// Bytes of a message that are read, far more than what is sent.
const MAX_BYTES: usize = 8192;

pub(crate) const MASKED: &str = "[masked]";

/// What Laravel copies in its messages, without quotes that would tell it.
static COPIES: LazyLock<Patterns> = LazyLock::new(|| {
    Patterns::new(&[
        // The response of another service.
        (
            r"(?s)(\bthe HTTP request to \S+ returned [^:]*+):\s.*+",
            "$1",
        ),
        // All that a command printed.
        (r"(?s)\s++(?:Error output|Output):\n.*+", ""),
        // The query, with the name of its connection.
        (r"(?s)\s*+\((?:Connection|SQL): .*+", ""),
    ])
});

/// In this order: each pattern reads what the previous ones left.
static DATA: LazyLock<Patterns> = LazyLock::new(|| {
    // Key words that announce a secret, in English and in French.
    const SECRETS: &str =
        "pass(?:word|wd|phrase)?|mot de passe|pwd|secret|token|jeton|api[ _-]?key|clé|credential";
    Patterns::new(&[
        // Quotes. An apostrophe inside a word does not open one. Without an end, everything that follows is masked.
        (
            r#"(?s)(["`])(?:\\.|[^\\])*?(?:\1(?![\pL\pN])|\z)|(?<![\pL\pN])'(?:\\.|[^\\])*?(?:'(?![\pL\pN])|\z)|[«“„‘].*?(?:[»”“’](?![\pL\pN])|\z)"#,
            "?",
        ),
        // An address with an account, then the path and the parameters of any other.
        (r"(?i)\b([a-z][a-z\d+.-]*+://)\S*@\S*", "$1[masked]"),
        (r"(?i)\b([a-z][a-z\d+.-]*+://[^\s/?#]++)[/?#]\S*", "$1/?"),
        ("%40", "@"),
        (r"[^\s<>()\[\],;:=@]++@[\pL\pN.-]+\.\pL{2,}", "[email]"),
        // A header goes to the end of its line.
        (
            r"(?i)((?:authorization|cookie)s?\s*+(?:=>|[:=]))[^\r\n]++",
            "$1 ?",
        ),
        (
            &format!(
                r"(?i)((?:{SECRETS})s?\s*+(?:=>|[:=]))\s*+(?:(?:bearer|basic|digest)\s++)?\S++"
            ),
            "$1 ?",
        ),
        (r"(?i)\b(bearer|basic)\s++\S{8,}", "$1 ?"),
        // JSON Web Tokens, then base64, whose end looks like the next pattern. A folder with an ordinary name is a path.
        (&ascii(r"\beyJ[\w-]+\.[\w.-]+"), "[token]"),
        (
            &ascii(
                r"(?<![\w+/])(?![A-Za-z\d+/]*?/[A-Z]?[a-z]{3,}/)(?=(?:[A-Za-z+/]*\d){2})(?=[A-Z\d+/]*[a-z])(?=[a-z\d+/]*[A-Z])[A-Za-z\d+/]{32,}+={0,2}",
            ),
            "[token]",
        ),
        (r"(?<=[\pL\pN_\]])(\s*+=)(?![=>])\s*+[^\s,;&)]++", "$1?"),
        // Long mixes of letters and digits.
        (
            r"(?i)(?<![\w\\-])(?=[\w-]*\d)(?=[\w-]*[a-z])[\w-]{16,}+(?!\\)",
            "[token]",
        ),
        // IPv6, known by its "::" or its eight groups. A time or a path of Rust is not one.
        (
            r"(?i)(?<![\w:])(?=[a-f:]*+\d)(?=[\da-f:]*?::|(?:[\da-f]{1,4}:){7})[\da-f:]++(?:(?:\.\d{1,3}){3})?(?:%\w++)?",
            "?",
        ),
        // IPv4, phone numbers and long numbers.
        (
            r"\b\d{1,3}(?:\.\d{1,3}){3}\b|\d(?:[\t\p{Zs}./-]?\d){6,}|\d{5,}",
            "?",
        ),
    ])
});

struct Patterns(Vec<(Regex, &'static str)>);

impl Patterns {
    fn new(patterns: &[(&str, &'static str)]) -> Self {
        let patterns = patterns.iter();
        Self(patterns.map(|(regex, by)| (pattern(regex), *by)).collect())
    }

    /// `None` when a text is too long to search.
    fn replace(&self, text: &str) -> Option<String> {
        self.0
            .iter()
            .try_fold(text.to_owned(), |text, (regex, by)| {
                regex.try_replacen(&text, 0, *by).ok().map(Into::into)
            })
    }
}

/// The message of an error, on one line.
///
/// `root` is the folder of the application, removed from the paths.
pub(crate) fn message(raw: &str, root: &str) -> Text {
    let (text, is_unread) = start(raw, MAX_BYTES);
    let text = COPIES.replace(text).map(|text| match root {
        "" => text,
        root => text.replace(&format!("{root}/"), ""),
    });
    let text = text.and_then(|text| DATA.replace(&text));
    let line = Text::line(text.as_deref().unwrap_or(MASKED), MAX_MESSAGE);
    Text {
        value: line.value.trim().to_owned(),
        is_cut: line.is_cut || is_unread,
    }
}

/// The name of a queue, which may come from a customer. With Amazon SQS, it ends an address.
pub(crate) fn queue(name: &str) -> String {
    let name = name.rsplit('/').next().unwrap_or(name);
    DATA.replace(name).unwrap_or_else(|| MASKED.to_owned())
}
