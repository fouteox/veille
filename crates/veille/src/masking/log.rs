//! A line of the whole log: its message, then its data as `key=value`. The numbers that lead to an order or a user stay.
//! Any other text of the data becomes "?": nothing tells a status from the name of a customer.
use super::{
    message::{
        Hint, IP_V4, IP_V6, LONG_MIXES, MAX_BYTES, PHONE_NUMBERS, Patterns, QUOTES, SECRET_HINTS,
        SECRETS, addresses_and_secrets, answers, has_digit, has_ip_v6, has_long_mix, has_quote,
        has_sign, is_found, joined_secrets, masked,
    },
    pattern,
    text::Text,
};
use fancy_regex::Regex;
use serde::{
    Deserialize, Deserializer,
    de::{MapAccess, SeqAccess, Visitor},
};
use std::{
    borrow::Cow,
    fmt::{self, Formatter},
    sync::LazyLock,
};
use veille_protocol::MAX_MESSAGE;

/// How many values of a line are sent, and how deep they are read.
pub(crate) const MAX_FIELDS: usize = 50;
const MAX_DEPTH: usize = 5;
/// The longest text that may be sent as it is.
pub(crate) const MAX_PLAIN: usize = 64;
/// Stands for the JSON while the text around it is masked. Unicode promises that it is never a character.
const PLACE: &str = "[\u{FDD0}]";

/// A value that comes with a line of the log.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Field {
    pub key: Cow<'static, str>,
    pub value: Value,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Value {
    /// Says nothing of anyone: `true`, for example.
    Known(&'static str),
    /// Masked, unless it is a short number, a date or the number of an order.
    Text(String),
    /// The values of a list or an object.
    Fields(Vec<Field>),
}

impl From<bool> for Value {
    fn from(value: bool) -> Self {
        Self::Known(if value { "true" } else { "false" })
    }
}

impl From<f64> for Value {
    fn from(value: f64) -> Self {
        Self::Text(((value * 1e4).round() / 1e4).to_string())
    }
}

impl<'de> Deserialize<'de> for Value {
    fn deserialize<D: Deserializer<'de>>(json: D) -> Result<Self, D::Error> {
        json.deserialize_any(Json)
    }
}

/// Reads JSON in its order, which the maps of `serde_json` lose.
struct Json;

impl<'de> Visitor<'de> for Json {
    type Value = Value;

    fn expecting(&self, formatter: &mut Formatter) -> fmt::Result {
        formatter.write_str("JSON")
    }

    fn visit_unit<E>(self) -> Result<Value, E> {
        Ok(Value::Known("null"))
    }

    fn visit_bool<E>(self, value: bool) -> Result<Value, E> {
        Ok(value.into())
    }

    fn visit_i64<E>(self, value: i64) -> Result<Value, E> {
        Ok(Value::Text(value.to_string()))
    }

    fn visit_u64<E>(self, value: u64) -> Result<Value, E> {
        Ok(Value::Text(value.to_string()))
    }

    fn visit_f64<E>(self, value: f64) -> Result<Value, E> {
        Ok(value.into())
    }

    fn visit_str<E>(self, value: &str) -> Result<Value, E> {
        Ok(Value::Text(value.to_owned()))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut list: A) -> Result<Value, A::Error> {
        let mut fields = Vec::new();
        while let Some(value) = list.next_element()? {
            let key = fields.len().to_string().into();
            fields.push(Field { key, value });
        }
        Ok(Value::Fields(fields))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut object: A) -> Result<Value, A::Error> {
        let mut fields = Vec::new();
        while let Some((key, value)) = object.next_entry::<String, _>()? {
            let key = key.into();
            fields.push(Field { key, value });
        }
        Ok(Value::Fields(fields))
    }
}

/// What a line keeps besides the short numbers: a date, then the number of an order or of an invoice, such as
/// "ORD-290255" or "INV-2026-000123".
const DATE: &str = r"(?<!\d)20\d{2}-\d{2}-\d{2}(?:[T\t\p{Zs}]\d{2}:\d{2}(?::\d{2}(?:\.\d{1,9})?)?(?:Z|[+-]\d{2}:?\d{2})?)?(?!\d)";
const REFERENCE: &str = r"(?<![\w-])[A-Z]{2,10}-(?:20\d{2}-)?\d{1,8}(?![\w-])";

/// Key words that announce a private number.
const NUMBER_WORDS: &str = concat!(
    r"(?:t?otp|pin)(?:[ _-]?code)?|last[ _-]?(?:4|four)(?:[ _-]digits)?|cvv2?|cvc2?|csc|iban|account[ _-]?number|ssn|tel|t[ée]l[ée]phone|(?:cell)?phone|msisdn|whatsapp|mobile|portable|fax|card|carte|cb|passcode",
    r"|(?:verif(?:ication|y)|validation|activation|recovery|backup|sms|confirmation|security|login|access|auth|reset|one[ _-]?time|two[ _-]?factor|2fa|mfa)[ _-]?code|code[ _]de[ _](?:v[ée]rification|validation|s[ée]curit[ée]|confirmation|connexion)",
    r"|birth(?:day|[ _-]?date)?|dob|lat(?:itude)?|lng|lon(?:gitude)?|zip(?:code)?|postal(?:code)?|postcode",
);

/// Where a key word starts: also at the end of "userPhone", even encoded. The "2" is for "2fa", and this is faster to know
/// first.
const WORD: &str =
    r"(?=[\pL2])(?:(?<!\pL)|(?<=%5B))(?:(?<!\d)(?-i:[a-z][a-z\d]*+(?:[A-Z][a-z\d]*+)*?(?=[A-Z])))?";

/// Ends the name of a private number. That of a record stays: "`card_id`".
const NUMBER_END: &str = r"(?:s|numbers?)?(?!\pL|[ _-]?ids?(?!\pL))";

/// The name of a private number, even a short one.
static PRIVATE_NUMBERS: LazyLock<String> =
    LazyLock::new(|| format!("(?:{WORD}(?:{NUMBER_WORDS}){NUMBER_END})"));

/// Without looking around, which is much faster than the patterns that these words start.
fn has_key_word(text: &str) -> bool {
    static WORDS: LazyLock<Regex> = LazyLock::new(|| {
        pattern(&format!(
            r"(?i){SECRET_HINTS}|(?:{NUMBER_WORDS})(?:s|numbers?)?(?:\PL|\z)|code\s(?:is|est)\s\d"
        ))
    });
    is_found(&WORDS, text)
}

/// What a form adds to the name of a field: "`user[phone]`", "`otp[]`", "phones.0", even encoded.
const INDEX: &str = r"(?:\]|%5D|\[\w{0,64}\]|%5B\w{0,64}%5D|\.\d{1,3}(?=\s*+[:=]))*+";

/// A list or an object, up to its end: in JSON, or as a language prints it, sometimes after its type, as in "`Some(1)`",
/// "`map[a:1]`" and "`[]int{1}`".
const GROUP: &str = r#"(?<group>(?:array\s*|&?(?:\[[\w.]*\](?=[\w\[*{])|[\w.:*]){0,64}(?:\s?\{\}(?=[\[{(])|\s(?=\{))?)[\[{(](?:[^\[\](){}"']++|"(?:\\.|[^"\\])*+"|'(?:\\.|[^'\\])*+'|["']|\g<group>|[\[{(])*+(?:[\])}]|\z))"#;

/// The name that a developer gives to a value. Any other one may be a value: an address, a long number, a token.
static KEY: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"(?i)\A(?!.*(?:[0-9]{9}|::)|(?=(?:[^0-9]*+[0-9]){4}).{16})(?:[a-z_][a-z0-9_.:-]{0,63}|[0-9]{1,8})\z",
    )
});

/// What only the name of a value tells.
const SESSIONS: &str = "authorization|cookie|session|signature|csrf";

static SECRET_KEY: LazyLock<Regex> = LazyLock::new(|| {
    // How many tokens a language model or a limit counts, which says nothing of a token.
    const TOKEN_COUNT: &str = r"(?:.*_)?tokens?_(?:count|limit|usage)\z|(?:(?:total|max|min|input|output|prompt|completion|cached|reasoning|remaining)_)+tokens\z|tokens_used\z";
    let private_numbers = &*PRIVATE_NUMBERS;
    pattern(&format!(
        r"(?i)\A(?!{TOKEN_COUNT}).*(?:{SECRETS}|{SESSIONS}|{private_numbers})"
    ))
});

/// Alone in a text, what a line keeps of it.
static PLAIN: LazyLock<Regex> = LazyLock::new(|| {
    pattern(&format!(
        r"\A(?:-?\d{{1,8}}(?:\.\d{{1,4}})?|{DATE}|{REFERENCE})\z"
    ))
});

/// Longer than what a line keeps, even in several groups, or an IP address.
fn has_long_number(text: &str) -> bool {
    let is_outside = |char: char| {
        !char.is_numeric() && !matches!(char, '.' | '/' | '-') && !char.is_whitespace()
    };
    text.split(is_outside).any(|number| {
        number.len() >= 7
            && (number.matches(char::is_numeric).count() >= 7 || number.matches('.').count() >= 3)
    })
}

/// A line is read to follow an order or a user: numbers up to eight digits stay.
pub(super) static LINE: LazyLock<Patterns> = LazyLock::new(|| {
    let private_numbers = &*PRIVATE_NUMBERS;
    let secret = format!(r"(?:{SECRETS})s?(?!\pL)");
    let first = [
        answers(),
        // Several secrets under one name.
        (
            format!(
                r#"(?is)((?:{secret}|{private_numbers})(?:[_-](?!ids?\b)[\w-]{{0,64}}+)?{INDEX}[\\"'`]{{0,2}}\]?\s*+(?:=>|[:=;])\s*+(?:a:\d++:)?){GROUP}"#
            ),
            "$1?",
            (|text| {
                text.contains(['=', ':', ';'])
                    && text.contains(['{', '[', '('])
                    && has_key_word(text)
            }) as Hint,
        ),
        // The name of a secret is about to disappear with its quotes, and its number would stay.
        (
            format!(
                r#"(?i)((["'`])[\w.\t\p{{Zs}}-]{{0,64}}?(?:{SECRETS}|{private_numbers})[\w.\t\p{{Zs}}-]{{0,64}}\2\]?\s*+(?:=>|[:=;])\s*+(?:int\(|i:|s:\d+:)?["']?)\d[\d.]*+"#
            ),
            "$1?",
            |text| has_digit(text) && has_quote(text) && has_key_word(text),
        ),
        (
            format!(r#"(?s)(?<keep>(?:"\d{{1,8}}"|'\d{{1,8}}'|`\d{{1,8}}`)(?![\pL\pN]))|{QUOTES}"#),
            "?",
            has_quote,
        ),
    ];
    let last = [
        (
            format!(r"(?i)(?<keep>(?-i:{REFERENCE}))|{LONG_MIXES}"),
            "[token]",
            has_long_mix as Hint,
        ),
        (
            format!(
                r#"(?i)((?:{WORD}(?:(?:{NUMBER_WORDS}){NUMBER_END}|{secret})|\bcode(?=\s(?:is|est)\s\d{{4}}))(?:[_-][\w-]{{0,64}}+)?{INDEX}(?:["'`]?\s*+(?:=>|[:=#])|\s++(?:is|est|was|number|num[ée]ro|no|n°|ending|in)(?!\pL)){{0,3}}\s*+["'`]?(?:(?:Some|Ok)?\(|&?\[){{0,3}})[+-]?\d(?:[\t\p{{Zs}}./()-]{{0,3}}\d)*+"#
            ),
            "$1?",
            |text| has_digit(text) && has_key_word(text),
        ),
        // "OTP for user 5: 482913", then an element of XML, then the end of a card.
        (
            format!(
                r"(?i)((?:{private_numbers}|(?<!\pL)(?:{SECRETS})(?!\pL))\s++(?:for|to|of|sent|generated|pour|de|envoyé)\s[^:=\r\n]{{0,80}}?[\d?\])]\s?[:=]\s*+)\d{{3,8}}(?!\d)"
            ),
            "$1?",
            |text| has_digit(text) && has_sign(text) && has_key_word(text),
        ),
        (
            format!(r"(?i)(<[\w:.-]{{0,64}}?{private_numbers}[^<>]*+>\s*+)[^<\s][^<]*+"),
            "$1?",
            |text| text.contains('<'),
        ),
        (
            r"((?:(?<![*•])[*•]{2,}+|(?<!\pL)[xX]{4,}+)[\t\p{Zs}-]?)\d{4}(?!\d)".to_owned(),
            "$1?",
            |text| has_digit(text) && text.contains(['*', '•', 'x', 'X']),
        ),
        (
            r"(?<=[\pL\pN_\]?])(\s*+=)(?![=>])(?!\s*+(?:-?\d{1,8}(?:\.\d{1,4})?|true|false|null)(?:[\s,;&)]|\.?(?:\s|\z)))\s*+[^\s,;&)]++".to_owned(),
            "$1?",
            |text| text.contains('='),
        ),
        (IP_V6.to_owned(), "?", has_ip_v6),
        // As in an error, except for what is short, and joined to no other number: the end of a phone number is short
        // too.
        (
            format!(
                r"(?<keep>{DATE}|{REFERENCE}|(?<![\d+])\d{{1,8}}(?:\.\d{{1,4}})?(?!\d|[\t\p{{Zs}}./-]\d))|{IP_V4}|{PHONE_NUMBERS}"
            ),
            "?",
            has_long_number,
        ),
        joined_secrets(),
    ];
    Patterns::new(first.into_iter().chain(addresses_and_secrets()).chain(last))
});

/// A line, whose message is what [`super::readable_message`] left of it.
pub(crate) fn line(raw: &str, fields: &[Field], root: &str) -> Text {
    let message = message(raw, root);
    if fields.is_empty() {
        return message;
    }
    let line = format!("{} {}", message.value, pairs(fields));
    cut(line.trim_start(), message.is_cut)
}

fn cut(line: &str, is_cut: bool) -> Text {
    let line = Text::line(line, MAX_MESSAGE);
    Text {
        is_cut: line.is_cut || is_cut,
        ..line
    }
}

/// JSON is read as data: quotes would hide its names.
fn message(raw: &str, root: &str) -> Text {
    let Some(start) = json_start(raw) else {
        return masked(raw, root, &LINE);
    };
    // A long message may be cut anywhere in its JSON, or in the word that ends it.
    let is_cut = raw.len() > MAX_BYTES;
    let (before, json) = raw.split_at(start);
    let (shown, after) = if is_cut {
        ("{?}".to_owned(), "")
    } else if let Some((fields, after)) = read_json(json) {
        (format!("{{{}}}", pairs(&fields)), after)
    } else {
        return masked(raw, root, &LINE);
    };
    // In one piece: what comes before may announce a secret, or open a quote, that ends after.
    let around = masked(&format!("{before}{PLACE}{after}"), root, &LINE);
    let line = around.value.replace(PLACE, &shown);
    cut(line.trim(), is_cut || around.is_cut)
}

/// Where a message may hold JSON.
fn json_start(raw: &str) -> Option<usize> {
    let starts = |(index, opening): (usize, char)| {
        let next = raw.get(index + 1..)?.trim_ascii_start();
        let is_json = match opening {
            '{' => next.starts_with('"'),
            _ => next.starts_with(['[', '{', '"']),
        };
        is_json.then_some(index)
    };
    let mut openings = raw
        .char_indices()
        .filter(|(_, char)| matches!(char, '{' | '['));
    openings.find_map(starts)
}

/// The values of a list or an object, and what follows it.
fn read_json(raw: &str) -> Option<(Vec<Field>, &str)> {
    let (json, after) = raw.split_at(raw.rfind(['}', ']'])? + 1);
    match serde_json::from_str(json).ok()? {
        Value::Fields(fields) => Some((fields, after)),
        _ => None,
    }
}

fn pairs(fields: &[Field]) -> String {
    let mut pairs = Vec::new();
    collect(fields, "", MAX_DEPTH, &mut pairs);
    pairs.join(" ")
}

fn collect(fields: &[Field], parent: &str, depth: usize, pairs: &mut Vec<String>) {
    for Field { key, value } in fields {
        if pairs.len() >= MAX_FIELDS {
            return;
        }
        let name = if is_name(key) { key } else { "?" };
        let shown = match value {
            _ if is_secret(key) || is_secret_inside(&format!("{parent}{key}")) => "?",
            Value::Fields(fields) if fields.is_empty() => "[]",
            Value::Fields(fields) if depth > 1 => {
                collect(fields, &format!("{parent}{name}."), depth - 1, pairs);
                continue;
            }
            Value::Known(value) => value,
            Value::Text(value) if has_digit(value) && is_match(&PLAIN, value) => value,
            _ => "?",
        };
        pairs.push(format!("{parent}{name}={shown}"));
    }
}

fn is_name(key: &str) -> bool {
    // Most of them, much faster to recognize.
    static ORDINARY: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?i)\A[a-z_][a-z_.-]{0,63}\z"));
    is_match(&ORDINARY, key) || is_match(&KEY, key)
}

/// Also the name that cannot be read. "resetToken" has two words, as "`reset_token`".
fn is_secret(key: &str) -> bool {
    static WORDS: LazyLock<Regex> = LazyLock::new(|| pattern("([a-z0-9])([A-Z])"));
    // Most names have none, and this is much faster to know.
    static HINT: LazyLock<Regex> =
        LazyLock::new(|| pattern(&format!("(?i){SECRET_HINTS}|{SESSIONS}|{NUMBER_WORDS}")));
    let key = WORDS.replace_all(key, "${1}_$2");
    is_found(&HINT, &key) && is_found(&SECRET_KEY, &key)
}

/// "verification.code" and "verification.0.code" are secrets, not "code". How many tokens "`usage.input_tokens`" counts
/// says nothing.
fn is_secret_inside(path: &str) -> bool {
    static STEPS: LazyLock<Regex> = LazyLock::new(|| pattern(r"\.(?:[0-9]+\.)*"));
    path.contains('.')
        && !path.to_ascii_lowercase().contains("token")
        && is_secret(&STEPS.replace_all(path, "_"))
}

fn is_match(pattern: &Regex, text: &str) -> bool {
    pattern.is_match(text).unwrap_or(false)
}
