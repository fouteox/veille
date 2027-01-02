//! A free text may hold anything. What can be recognized as data is masked, which leaves out a name written
//! without quotes: the `VEILLE_MASK_MESSAGES` setting exists for that.
use super::{
    ascii, pattern,
    text::{Text, start},
};
use fancy_regex::{Captures, Regex};
use std::{borrow::Cow, sync::LazyLock};
use veille_protocol::{MASKED_MESSAGE, MAX_MESSAGE};

/// Bytes of a message that are read, far more than what is sent.
pub(super) const MAX_BYTES: usize = 8192;

/// What Laravel copies in its messages, without quotes that would tell it.
pub(super) static COPIES: LazyLock<Patterns> = LazyLock::new(|| {
    let copies = [
        // The response of another service.
        (
            r"(?s)(\bthe HTTP request to \S+ returned [^:]*+):\s.*+",
            "$1",
            (|text| text.contains("the HTTP request to ")) as Hint,
        ),
        // The same, when it cannot be decoded.
        (r"(?s)(\(its body starts:).*+", "$1", |text| {
            text.contains("(its body starts:")
        }),
        // All that a command printed.
        (
            r"(?s)(?<!\s)\s++(?:Error output|Output):\n.*+",
            "",
            |text| text.contains("utput:\n"),
        ),
    ];
    Patterns::new(copies.map(|(regex, by, hint)| (regex.to_owned(), by, hint)))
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

/// The database of a table, before its name: some applications create one for each customer.
static TABLE_DATABASE: LazyLock<Regex> = LazyLock::new(|| {
    pattern(r#"\b(Table '|relation ")[\w-]++(?=\.[\w-]++(?:' doesn't|" does not) exist)"#)
});

/// What Rust and the databases quote in a fixed sentence, and which is the whole error: a type, a field, a table or a
/// column. It is only kept when it has the shape of a name. A value that a query forgot to quote, and that the database
/// took for a column, has it too.
static NAMES: LazyLock<Regex> = LazyLock::new(|| {
    // Where a query names a column, in the words of MySQL and of MariaDB.
    const CLAUSE: &str = "(?:[a-z]++ (?:list|clause|statement|function)|SELECT|FROM|ON|WHERE|(?:GROUP|ORDER|PARTITION) BY|HAVING|INSERT INTO|VALUES|UPDATE|SET|RETURNING)";
    pattern(&[
        r#"\b(?:(?:column|table|relation) "(?:\?\.)?\w++" (?:of relation "\w++" )?(?:does not exist|violates not-null constraint)|column reference "\w++" is ambiguous"#,
        &format!(r"|Unknown column '(?:\w++\.)?\w++' in '{CLAUSE}'(?![\pL\pN]|\s*+=)|Column '(?:\w++\.)?\w++' (?:cannot be null|in {CLAUSE} is ambiguous)"),
        r"|Table '(?:\?\.)?[\w-]++' doesn't exist|(?:Data too long|Data truncated|Out of range value) for column '\w++' at row |Field '\w++' doesn't have a default value",
        r"|called `(?:Option|Result)::\w++\(\)` on an? `(?:None|Ok|Err)` value|(?:missing|duplicate) field `\w++`(?![\pL\pN]|\]?\s*+[=:;]))",
    ].concat())
});

/// Stand for the quotes of these names while the others are masked. Unicode promises that they are never characters.
const KEPT_QUOTES: [(&str, &str); 3] = [("\"", "\u{FDD1}"), ("'", "\u{FDD2}"), ("`", "\u{FDD3}")];

/// Protects the names of the code from the masking of what is between quotes. `None` when a text is too long to search.
fn with_kept_names(text: &str) -> Option<String> {
    let words = ["olumn ", "able ", "relation ", "ield ", "called `"];
    if !has_quote(text) || !words.iter().any(|word| text.contains(word)) {
        return Some(text.to_owned());
    }
    let text = TABLE_DATABASE.try_replacen(text, 0, "$1?").ok()?;
    let hide = |sentence: &Captures<str>| {
        KEPT_QUOTES
            .iter()
            .fold(sentence[0].to_owned(), |text, (quote, hidden)| {
                text.replace(quote, hidden)
            })
    };
    NAMES.try_replacen(&text, 0, hide).ok().map(Into::into)
}

/// Key words that announce a secret, in English and in French.
pub(super) const SECRETS: &str = r"pass(?:word|wd|phrase)?|mot[ _-]?de[ _-]?passe|(?-i:(?<!\pL)mdp|Mdp|MDP)|pwd|secret(?:[ _-]?key)?|token|jeton|(?:api|access|private)[ _-]?key|clé|credential";

/// In each of them, and much faster to find.
pub(super) const SECRET_HINTS: &str =
    "pass|mdp|pwd|secret|token|jeton|(?:api|access|private)[ _-]?key|clé|credential";

/// An apostrophe inside a word does not open a quote, but scripts without upper and lower case may put no space before
/// it. Without an end, everything that follows is masked.
pub(super) const QUOTES: &str = r#"(?<quote>["`])(?:\\.|[^\\])*?(?:\k<quote>(?![\pL\pN])|\\?\z)|(?<![\p{Lu}\p{Ll}\pN])'(?:\\.|[^\\])*?(?:'(?![\pL\pN])|\\?\z)|[«“„‘].*?(?:[»”“’](?![\pL\pN])|\z)|「[^」]*(?:」|\z)|『[^』]*(?:』|\z)"#;

/// Mixes of letters and digits. After a backslash, or before one, a capital letter tells the name of a class: a token may
/// touch the "\\n" of a text that was escaped.
pub(super) const LONG_MIXES: &str =
    r"(?<![\w-])(?-i:(?<!\\)|(?![A-Z]))(?=[\w-]*\d)(?=[\w-]*[a-z])[\w-]{16,}+(?-i:(?!\\++[A-Z]))";

/// Known by its "::" or its eight groups. A time or a path of Rust is not one.
pub(super) const IP_V6: &str = r"(?i)(?<![a-z\d_:])(?=[a-f:]*+\d)(?=[\da-f:]*?::|(?:[\da-f]{1,4}:){7})[\da-f:]++(?:(?:\.\d{1,3}){3})?(?:%\w++)?";
pub(super) const IP_V4: &str = r"(?<![A-Za-z\d_])\d{1,3}(?:\.\d{1,3}){3}(?![A-Za-z\d_])";
pub(super) const PHONE_NUMBERS: &str = r"\d(?:[\t\p{Zs}./-]?\d){6,}";

/// What a text must hold for a pattern to find anything in it. Most texts hold little, and trying every pattern on each
/// of them would take twenty times longer.
pub(super) type Hint = fn(&str) -> bool;

pub(super) fn has_digit(text: &str) -> bool {
    text.contains(char::is_numeric)
}

pub(super) fn has_quote(text: &str) -> bool {
    text.contains(['"', '\'', '`', '«', '“', '„', '‘', '「', '『'])
}

/// What follows the name of a value.
pub(super) fn has_sign(text: &str) -> bool {
    text.contains(['=', ':'])
}

fn announces_secret(text: &str) -> bool {
    static WORDS: LazyLock<Regex> = LazyLock::new(|| {
        pattern(&format!(
            "(?i){SECRET_HINTS}|authorization|cookie|bearer|basic"
        ))
    });
    is_found(&WORDS, text)
}

/// A word with a digit, as long as the shortest token.
pub(super) fn has_long_mix(text: &str) -> bool {
    let is_long_mix = |word: &str| word.len() >= 16 && has_digit(word);
    text.split_ascii_whitespace().any(is_long_mix)
}

pub(super) fn has_ip_v6(text: &str) -> bool {
    text.contains("::") || text.matches(':').count() >= 7
}

/// What the services that Laravel writes to, signs in with or asks for an answer say of a refusal.
pub(super) fn answers() -> (String, &'static str, Hint) {
    (
        r"(?s)(\bwith HTTP \d{3}(?: and `[^`]*+`)?|\bAI provider `[^`]*+` (?:rate limited the request|is overloaded|has insufficient credits|returned an error)|\bthe model refused the request|\bstructured output failed validation): .*+".to_owned(),
        "$1",
        |text| {
            let words = ["with HTTP ", "AI provider `", "the model refused", "structured output"];
            words.iter().any(|words| text.contains(words))
        },
    )
}

/// What the errors and the lines of the log hide in the same way, once the quotes are gone.
pub(super) fn addresses_and_secrets() -> impl Iterator<Item = (String, &'static str, Hint)> {
    // The name of a value that PHP prints, after its bracket.
    const PRINTED_KEY: &str = r"[^\[\]\r\n]*+\]\s*+=>";
    [
        // An address with an account, then the path and the parameters of any other.
        (
            r"(?i)(?<![a-z\d+.-])([a-z\d+.-]++://)\S*@\S*".to_owned(),
            "$1[masked]",
            (|text| text.contains("://") && text.contains('@')) as Hint,
        ),
        (
            r"(?i)(?<![a-z\d+.-])([a-z\d+.-]++://[^\s/?#]++)[/?#]\S*".to_owned(),
            "$1/?",
            |text| text.contains("://"),
        ),
        ("%40".to_owned(), "@", |text| text.contains('%')),
        // Where a word starts, or right after another email: starting anywhere would read a long word again and again.
        (
            r"(?:(?<![^\s<>()\[\],;:=@])|\G)[^\s<>()\[\],;:=@]++@[\pL\pN.-]+\.\pL{2,}".to_owned(),
            "[email]",
            |text| text.contains('@'),
        ),
        // An account and its password without a scheme, as some drivers write them. Without a limit, a text made of many
        // of them would be read again and again.
        (
            r"(?<=[\pL\pN_.-]):(?![/:])(?:[^\s@]{0,256}+@){1,8}(?=[\w(\[/])".to_owned(),
            ":?@",
            |text| text.contains('@'),
        ),
        // A header goes to the end of its line.
        (
            r"(?i)((?:authorization|cookie)s?\s*+(?:=>|[:=]))[^\r\n]++".to_owned(),
            "$1 ?",
            |text| has_sign(text) && announces_secret(text),
        ),
        // A value that PHP prints goes to the next key.
        (
            format!(
                r"(\]\s*+=>)(?!\r?\n)(?:[^\[\r\n]++|\[(?!{PRINTED_KEY})|\r?\n\s*+(?!\[{PRINTED_KEY}|[()][\t\p{{Zs}}]*+(?:\r?\n|\z)))++"
            ),
            "$1 ?",
            |text| text.contains("=>"),
        ),
        // A secret in an XML element, whose end may be cut. A generic type is not one.
        (
            format!(
                r"(?is)(<[\w:.-]*(?:{SECRETS})[^<>]*+>)(?:(?:[^<]++|<(?!/))++(?=</)|[^\s:;,.()>].*+)"
            ),
            "$1?",
            |text| text.contains('<'),
        ),
        (
            format!(
                r"(?i)((?:{SECRETS})s?(?:[_-][\w-]{{0,64}}+)?\s*+(?:=>|[:=]))\s*+(?:(?:bearer|basic|digest)\s++)?\S++"
            ),
            "$1 ?",
            |text| has_sign(text) && announces_secret(text),
        ),
        (
            r"(?i)(?<![a-z\d_])(bearer|basic)\s++\S{8,}".to_owned(),
            "$1 ?",
            announces_secret,
        ),
        // JSON Web Tokens, then base64, whose end looks like the next pattern. A folder with an ordinary name is a path.
        (ascii(r"\beyJ[\w-]+\.[\w.-]+"), "[token]", |text| {
            text.contains("eyJ")
        }),
        (
            ascii(
                r"(?<![\w+/])(?![A-Za-z\d+/]*?/[A-Z]?[a-z]{3,}/)(?=(?:[A-Za-z+/]*\d){2})(?=[A-Z\d+/]*[a-z])(?=[a-z\d+/]*[A-Z])[A-Za-z\d+/]{32,}+={0,2}",
            ),
            "[token]",
            has_long_mix,
        ),
    ]
    .into_iter()
}

/// `passwordConfirmation` and `password2`, but not `TokenMismatchException` nor `TokenGuard::user`. Last, as in
/// `PasswordReset: token: a` the other patterns must find the name of the value. The names of the code are read in ASCII:
/// 64 times every letter of Unicode takes eight megabytes.
pub(super) fn joined_secrets() -> (String, &'static str, Hint) {
    (
        format!(
            r"(?i)((?:{SECRETS})s?(?-i:(?=[A-Z\d?]))(?![A-Za-z0-9_]{{0,64}}(?:::|(?:Exception|Error)\b))[\w?-]{{0,64}}+\s*+(?:=>|[:=]))\s*+\S++"
        ),
        "$1 ?",
        |text| has_sign(text) && announces_secret(text),
    )
}

pub(super) static DATA: LazyLock<Patterns> = LazyLock::new(|| {
    let first = [answers(), (format!("(?s){QUOTES}"), "?", has_quote as Hint)];
    let last = [
        (
            r"(?<=[\pL\pN_\]])(\s*+=)(?![=>])\s*+[^\s,;&)]++".to_owned(),
            "$1?",
            (|text| text.contains('=')) as Hint,
        ),
        (format!("(?i){LONG_MIXES}"), "[token]", has_long_mix),
        (IP_V6.to_owned(), "?", has_ip_v6),
        // Then long numbers.
        (format!(r"{IP_V4}|{PHONE_NUMBERS}|\d{{5,}}"), "?", has_digit),
        joined_secrets(),
    ];
    Patterns::new(first.into_iter().chain(addresses_and_secrets()).chain(last))
});

/// What replaces a pattern. What its group "keep" holds stays.
struct Rule {
    regex: Regex,
    by: &'static str,
    hint: Hint,
}

impl Rule {
    /// `None` when a text is too long to search.
    fn replace<'a>(&self, text: &'a str) -> Option<Cow<'a, str>> {
        let replace = |found: &Captures<str>| {
            let mut replaced = String::new();
            match found.name("keep") {
                Some(keep) => replaced.push_str(keep.as_str()),
                None => found.expand(self.by, &mut replaced),
            }
            replaced
        };
        self.regex.try_replacen(text, 0, replace).ok()
    }
}

/// Each one reads what the previous ones left.
pub(super) struct Patterns(Vec<Rule>);

impl Patterns {
    pub fn new(patterns: impl IntoIterator<Item = (String, &'static str, Hint)>) -> Self {
        let rule = |(regex, by, hint): (String, _, _)| Rule {
            regex: pattern(&regex),
            by,
            hint,
        };
        Self(patterns.into_iter().map(rule).collect())
    }

    /// `None` when a text is too long to search.
    fn replace(&self, text: &str) -> Option<String> {
        self.0.iter().try_fold(text.to_owned(), |text, rule| {
            if (rule.hint)(&text) {
                rule.replace(&text).map(Into::into)
            } else {
                Some(text)
            }
        })
    }

    /// The pattern whose hint misses what it would replace. Each one reads what the ones before it left.
    #[cfg(test)]
    pub fn missed(&self, text: &str) -> Option<&str> {
        let mut text = text.to_owned();
        let misses = |rule: &&Rule| {
            let replaced = rule.replace(&text).unwrap().into_owned();
            let is_missed = replaced != text && !(rule.hint)(&text);
            text = replaced;
            is_missed
        };
        self.0.iter().find(misses).map(|rule| rule.regex.as_str())
    }
}

/// Also when a text is too long to search.
pub(super) fn is_found(pattern: &Regex, text: &str) -> bool {
    pattern.is_match(text).unwrap_or(true)
}

/// What must be kept of a message to mask it later: one character too many tells that it is cut.
pub(crate) fn readable_message(raw: &str) -> &str {
    start(raw, MAX_BYTES + char::MAX_LEN_UTF8).0
}

/// Without the last word, which the cut may have left unrecognizable: half of an email looks like a name.
fn without_cut_word(text: &str) -> &str {
    text.rfind([' ', '\t', '\r', '\n'])
        .map_or(MASKED_MESSAGE, |space| text.split_at(space).0)
}

/// Without what Laravel copies, the query that failed, nor the values that the message of the database quotes, but with
/// the names of the code. `None` when a text is too long to search.
fn without_copies(read: &str, is_cut: bool) -> Option<String> {
    // First, as the copy of another message may hold a query too.
    let text = COPIES.replace(read)?;
    let query = if text.contains("(Connection: ") || text.contains("(SQL: ") {
        FAILED_QUERY.find(&text).ok()?
    } else {
        None
    };
    let kept = with_kept_names(query.map_or(Some(&*text), |query| text.get(..query.start()))?)?;
    let masked = match query {
        Some(_) => DATABASE_QUOTES.try_replacen(&kept, 0, "?"),
        None if is_cut && text == read => CUT_QUOTES.try_replacen(&kept, 0, "?"),
        None => return Some(kept),
    };
    masked.ok().map(Into::into)
}

/// The message of an error, on one line.
///
/// `root` is the folder of the application, removed from the paths.
pub(crate) fn message(raw: &str, root: &str) -> Text {
    masked(raw, root, &DATA)
}

pub(super) fn masked(raw: &str, root: &str, data: &Patterns) -> Text {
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
    let text = text.and_then(|text| data.replace(&text));
    let text = text.map_or(MASKED_MESSAGE.into(), |text| {
        KEPT_QUOTES
            .iter()
            .fold(text, |text, (quote, hidden)| text.replace(hidden, quote))
    });
    let line = Text::line(&text, MAX_MESSAGE);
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
