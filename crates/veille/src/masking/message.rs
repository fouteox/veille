//! A free text may hold anything. What can be recognized as data is masked, which leaves out a name written
//! without quotes: the `VEILLE_MASK_MESSAGES` setting exists for that.
use super::{
    ascii, pattern,
    text::{Text, start},
};
use fancy_regex::Regex;
use std::sync::LazyLock;
use veille_protocol::{MASKED_MESSAGE, MAX_MESSAGE};

/// Bytes of a message that are read, far more than what is sent.
const MAX_BYTES: usize = 8192;
const MAX_CUT_WORD: usize = 256;

/// What Laravel copies in its messages, without quotes that would tell it.
static COPIES: LazyLock<Patterns> = LazyLock::new(|| {
    Patterns::new(&[
        // The response of another service.
        (
            r"(?s)(\bthe HTTP request to \S+ returned [^:]*+):\s.*+",
            "$1",
        ),
        // The same, when it cannot be decoded.
        (r"(?s)(\(its body starts:).*+", "$1"),
        // All that a command printed.
        (r"(?s)(?<!\s)\s++(?:Error output|Output):\n.*+", ""),
    ])
});

/// A query after the message of the database, with the name of its connection.
static FAILED_QUERY: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"(?s)(?<!\s)\s*+\((?:Connection|SQL): .*+"));

/// From the first quote to the last one, as a database does not escape those that a value holds: `MySQL` writes a value
/// between apostrophes, and `PostgreSQL` at the end, after a colon.
static DATABASE_QUOTES: LazyLock<Regex> = LazyLock::new(|| {
    pattern(r#"(?s)(?<![\p{Lu}\p{Ll}\pN])'.*'(?![\pL\pN])|(?<=:\s)["«»“„].*["«»”“]"#)
});

/// For a message whose end is not read: it may be that of a database.
static CUT_QUOTES: LazyLock<Regex> = LazyLock::new(|| pattern(r#"(?s)(?<=:\s)["«»“„].*"#));

/// In this order: each pattern reads what the previous ones left.
static DATA: LazyLock<Patterns> = LazyLock::new(|| {
    // Key words that announce a secret, in English and in French.
    const SECRETS: &str = "pass(?:word|wd|phrase)?|mot de passe|pwd|secret(?:[ _-]?key)?|token|jeton|(?:api|access|private)[ _-]?key|clé|credential";
    Patterns::new(&[
        // Quotes. An apostrophe inside a word does not open one, but scripts without upper and lower case may put no
        // space before it. Without an end, everything that follows is masked.
        (
            r#"(?s)(["`])(?:\\.|[^\\])*?(?:\1(?![\pL\pN])|\\?\z)|(?<![\p{Lu}\p{Ll}\pN])'(?:\\.|[^\\])*?(?:'(?![\pL\pN])|\\?\z)|[«“„‘].*?(?:[»”“’](?![\pL\pN])|\z)|「[^」]*(?:」|\z)|『[^』]*(?:』|\z)"#,
            "?",
        ),
        // An address with an account, then the path and the parameters of any other.
        (r"(?i)(?<![a-z\d+.-])([a-z\d+.-]++://)\S*@\S*", "$1[masked]"),
        (
            r"(?i)(?<![a-z\d+.-])([a-z\d+.-]++://[^\s/?#]++)[/?#]\S*",
            "$1/?",
        ),
        ("%40", "@"),
        // Where a word starts, or right after another email: starting anywhere would read a long word again and again.
        (
            r"(?:(?<![^\s<>()\[\],;:=@])|\G)[^\s<>()\[\],;:=@]++@[\pL\pN.-]+\.\pL{2,}",
            "[email]",
        ),
        // An account and its password without a scheme, as some drivers write them. Without a limit, a text made of many
        // of them would be read again and again.
        (
            r"(?<=[\pL\pN_.-]):(?![/:])(?:[^\s@]{0,256}+@){1,8}(?=[\w(\[])",
            ":?@",
        ),
        // A header goes to the end of its line.
        (
            r"(?i)((?:authorization|cookie)s?\s*+(?:=>|[:=]))[^\r\n]++",
            "$1 ?",
        ),
        // A secret in an XML element, whose end may be cut. A generic type is not one.
        (
            &format!(
                r"(?is)(<[\w:.-]*(?:{SECRETS})[^<>]*+>)(?:(?:[^<]++|<(?!/))++(?=</)|[^\s:;,.()>].*+)"
            ),
            "$1?",
        ),
        (
            &format!(
                r"(?i)((?:{SECRETS})s?(?:[_-][\w-]{{0,64}}+)?\s*+(?:=>|[:=]))\s*+(?:(?:bearer|basic|digest)\s++)?\S++"
            ),
            "$1 ?",
        ),
        (r"(?i)(?<![a-z\d_])(bearer|basic)\s++\S{8,}", "$1 ?"),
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
            r"(?i)(?<![a-z\d_:])(?=[a-f:]*+\d)(?=[\da-f:]*?::|(?:[\da-f]{1,4}:){7})[\da-f:]++(?:(?:\.\d{1,3}){3})?(?:%\w++)?",
            "?",
        ),
        // IPv4, phone numbers and long numbers.
        (
            r"(?<![A-Za-z\d_])\d{1,3}(?:\.\d{1,3}){3}(?![A-Za-z\d_])|\d(?:[\t\p{Zs}./-]?\d){6,}|\d{5,}",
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

/// What must be kept of a message to mask it later: one character too many tells that it is cut.
pub(crate) fn readable_message(raw: &str) -> &str {
    start(raw, MAX_BYTES + char::MAX_LEN_UTF8).0
}

/// Without the last word, which the cut may have left unrecognizable: half of an email looks like a name. A text without
/// spaces only loses its last bytes.
fn without_cut_word(text: &str) -> &str {
    let end = text.floor_char_boundary(text.len() - MAX_CUT_WORD);
    let space = text.split_at(end).1.rfind([' ', '\t', '\r', '\n']);
    text.split_at(end + space.map_or(0, |space| space + 1)).0
}

/// Without what Laravel copies, the query that failed, nor the values that the message of the database quotes. `None`
/// when a text is too long to search.
fn without_copies(read: &str, is_cut: bool) -> Option<String> {
    // First, as the copy of another message may hold a query too.
    let text = COPIES.replace(read)?;
    let query = FAILED_QUERY.find(&text).ok()?;
    let masked = match query {
        Some(query) => DATABASE_QUOTES.try_replacen(text.get(..query.start())?, 0, "?"),
        None if is_cut && text == read => CUT_QUOTES.try_replacen(&text, 0, "?"),
        None => return Some(text),
    };
    masked.ok().map(Into::into)
}

/// The message of an error, on one line.
///
/// `root` is the folder of the application, removed from the paths.
pub(crate) fn message(raw: &str, root: &str) -> Text {
    let (text, is_unread) = start(raw, MAX_BYTES);
    let text = if is_unread {
        without_cut_word(text)
    } else {
        text
    };
    let text = without_copies(text, is_unread);
    let text = text.map(|text| match root {
        "" => text,
        root => text.replace(&format!("{root}/"), ""),
    });
    let text = text.and_then(|text| DATA.replace(&text));
    let line = Text::line(text.as_deref().unwrap_or(MASKED_MESSAGE), MAX_MESSAGE);
    Text {
        value: line.value.trim().to_owned(),
        is_cut: line.is_cut || is_unread,
    }
}

/// The name of a queue, which may come from a customer. With Amazon SQS, it ends an address.
pub(crate) fn queue(name: &str) -> String {
    if name.is_empty() {
        // Only jobs have one.
        return String::new();
    }
    let name = name.rsplit('/').next().unwrap_or(name);
    DATA.replace(name)
        .unwrap_or_else(|| MASKED_MESSAGE.to_owned())
}
