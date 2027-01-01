//! Keeps the tables, columns and functions of a query, and replaces its values with "?".
//!
//! A query that cannot be read is masked as a whole.
use super::{
    ascii, pattern,
    text::{Text, start},
};
use fancy_regex::{Captures, Regex};
use laravel::db::Driver;
use std::sync::LazyLock;

/// Bytes of SQL that are read. The rest is cut.
pub(super) const MAX_BYTES: usize = 16 << 10;

const MASKED: &str = "[masked SQL]";

const LIST: &str = r"\((?:\s*+[+-]?\?\s*+,?)++\)";

fn ascii_pattern(regex: &str) -> Regex {
    pattern(&ascii(regex))
}

/// Quotes and comments change meaning from one engine to another.
struct Dialect {
    lexer: Regex,
    /// For a query that was cut: its last string or comment may have lost its end.
    cut_lexer: Regex,
}

static POSTGRES: LazyLock<Dialect> = LazyLock::new(|| Dialect::new(Driver::Postgres));
static MYSQL: LazyLock<Dialect> = LazyLock::new(|| Dialect::new(Driver::MySql));
static SQLITE: LazyLock<Dialect> = LazyLock::new(|| Dialect::new(Driver::Sqlite));

/// What must be kept of a query to mask it later: one character too many tells that it is cut.
pub(crate) fn readable_sql(sql: &str) -> &str {
    start(sql, MAX_BYTES + char::MAX_LEN_UTF8).0
}

pub(crate) fn sql(sql: &str, driver: Driver) -> Text {
    let (sql, is_cut) = start(sql, MAX_BYTES);
    let template = template(sql, driver, is_cut).filter(|template| !template.is_empty());
    Text {
        value: template.unwrap_or_else(|| MASKED.to_owned()),
        is_cut,
    }
}

/// `None` when the query cannot be read.
fn template(sql: &str, driver: Driver, is_cut: bool) -> Option<String> {
    let dialect = match driver {
        Driver::Postgres => &POSTGRES,
        Driver::MySql | Driver::MariaDb => &MYSQL,
        Driver::Sqlite => &SQLITE,
    };
    let lexer = if is_cut {
        &dialect.cut_lexer
    } else {
        &dialect.lexer
    };
    let mut template = String::with_capacity(sql.len());
    let mut end = 0;
    for found in lexer.captures_iter(sql) {
        let found = found.ok()?;
        // Nothing is read after what cannot be read.
        if found.name("broken").is_some() {
            return None;
        }
        let token = found.get(0)?;
        template.push_str(sql.get(end..token.start())?);
        end = token.end();
        template.push_str(match found.name("kept") {
            Some(name) => name.as_str(),
            None if found.name("value").is_some() => "?",
            None => " ",
        });
    }
    template.push_str(sql.get(end..)?);
    if driver == Driver::Sqlite {
        template = mask_sqlite_strings(&template)?;
    }
    Some(merge_lists(&template, is_cut)?.trim().to_owned())
}

/// A list, or a block of rows, gives the same template whatever its length.
fn merge_lists(template: &str, is_cut: bool) -> Option<String> {
    static LISTS: LazyLock<Regex> =
        LazyLock::new(|| ascii_pattern(&format!(r"{LIST}(?:\s*+,\s*+{LIST})*+")));
    static SPACES: LazyLock<Regex> = LazyLock::new(|| ascii_pattern(" {2,}"));
    // What is left of a list that was cut: after another list, or the first one.
    static NEXT_CUT_LIST: LazyLock<Regex> =
        LazyLock::new(|| ascii_pattern(r"(?<=\(\?\))\s*+,\s*+(?:\([\s?,+-]*+)?\z"));
    static CUT_LIST: LazyLock<Regex> = LazyLock::new(|| ascii_pattern(r"\([\s?,+-]*+\z"));

    let template = LISTS.try_replacen(template, 0, "(?)").ok()?;
    let template = SPACES.try_replacen(&template, 0, " ").ok()?;
    if !is_cut {
        return Some(template.into_owned());
    }
    let template = NEXT_CUT_LIST.try_replacen(&template, 0, "").ok()?;
    Some(
        CUT_LIST
            .try_replacen(&template, 0, "(?)")
            .ok()?
            .into_owned(),
    )
}

impl Dialect {
    fn new(driver: Driver) -> Self {
        Self {
            lexer: ascii_pattern(&lexer(driver, false)),
            cut_lexer: ascii_pattern(&lexer(driver, true)),
        }
    }
}

fn lexer(driver: Driver, is_cut: bool) -> String {
    const LETTER: &str = r"(?-i:[\w$\x{80}-\x{10FFFF}])";
    // Beyond these characters or this length, it is no longer a name, and it is masked as a value.
    const NAME: &str = r"(?-i:[\w$ .:\x{80}-\x{10FFFF}-]){1,128}+";

    let is_mysql = driver == Driver::MySql;
    let is_postgres = driver == Driver::Postgres;
    let plain = |quote: char| format!("{quote}(?:[^{quote}]++|{quote}{quote})*+{quote}");
    let escaped = |quote: char| format!(r"{quote}(?:[^{quote}\\]++|{quote}{quote}|\\.)*+{quote}");
    let string = if is_mysql { escaped('\'') } else { plain('\'') };
    // A string glued to a word is an apostrophe that was not escaped: nobody knows any more what is a value.
    let end = format!("(?!{LETTER})");
    let dollar_tag = format!(
        r"(?<!{LETTER})\$(?-i:[A-Za-z_\x{{80}}-\x{{10FFFF}}][\w\x{{80}}-\x{{10FFFF}}]*+)?\$"
    );

    let mut values = Vec::new();
    if is_postgres {
        values.push(format!("(?<!{LETTER})E{}{end}", escaped('\'')));
        values.push(format!(r"(?<tag>{dollar_tag}).*?(?-i:\k<tag>)"));
        values.push(r"\$\d++".to_owned());
    }
    values.push(format!("(?:(?<!{LETTER})(?:[BNX]|U&))?{string}{end}"));
    // PostgreSQL reads only names between double quotes.
    let double_end = if is_postgres { "" } else { &end };
    let double = if is_mysql { escaped('"') } else { plain('"') };
    values.push(double + double_end);
    // Beyond the characters or the length of a name.
    values.push(plain('`'));
    if driver == Driver::Sqlite {
        values.push(r"\[[^\]]*+(?:\]|\z)".to_owned());
    }
    // Numbers and named parameters, never the digits of a name.
    values.push(format!(r"(?<!{LETTER})\.?\d[\w.]*+(?:(?<=e)[+-]\d++)?"));
    values.push(r"(?<![:\w]):[a-z_]\w*+".to_owned());
    values.push(r"(?<![\w$.])(?:true|false)(?![\w$.(])".to_owned());

    let mut names = vec![format!("`{NAME}`(?!`)")];
    if !is_mysql {
        names.push(format!(r#""{NAME}"(?!"){double_end}"#));
    }
    if driver == Driver::Sqlite {
        names.push(format!(r"\[{NAME}\]"));
    }

    let mut ignored = vec![r"--[^\r\n]*+"];
    ignored.push(if is_postgres {
        r"(?<nested>/\*(?:[^*/]++|\*(?!/)|/(?!\*)|\g<nested>)*+\*/)"
    } else {
        r"/\*.*?\*/"
    });
    if is_mysql {
        ignored.push(r"\#[^\r\n]*+");
    }
    if is_cut {
        values.push(r#"['"`].*+\z"#.to_owned());
        if is_postgres {
            values.push(format!(r"{dollar_tag}.*+\z"));
            values.push(format!(r"(?<!{LETTER})E'.*+\z"));
        }
        ignored.push(r"/\*.*+\z");
    }
    ignored.extend([r"[^\S ]\s*+", r" \s++"]);

    let broken = if is_postgres {
        format!(r#"['"`\\]|/\*|\*/|{dollar_tag}|(?<!{LETTER})E'"#)
    } else {
        r#"['"`\\]|/\*|\*/"#.to_owned()
    };
    let (names, values, ignored) = (names.join("|"), values.join("|"), ignored.join("|"));
    format!("(?is)(?<kept>{names})|(?<value>{values})|(?:{ignored})|(?<broken>{broken})")
}

/// `SQLite` reads an unknown name between double quotes as a string. Without the schema, nothing tells
/// `select "name" from t` from `select "value" from t`. So only the places where Laravel never writes a name
/// are masked: after an operator, among several arguments, without FROM.
fn mask_sqlite_strings(template: &str) -> Option<String> {
    // The names around a dot are read whole: a quote that closes one would seem to open a string.
    static STRING: LazyLock<Regex> = LazyLock::new(|| {
        ascii_pattern(r#"(?<names>(?:"[^"]*+"\s*+\.\s*+)++(?:"[^"]*+")?|\.\s*+"[^"]*+")|"[^"]*+""#)
    });
    static WITHOUT_FROM: LazyLock<Regex> =
        LazyLock::new(|| ascii_pattern(r"(?is)^\s*+select\b(?!.*\bfrom\b)"));
    static PLACES: LazyLock<Regex> = LazyLock::new(|| {
        let places = [
            r#"(?:[=<>|+*/%-]|\b(?:like|glob|match|regexp|escape|is|not|between|then|else))\s*+"[^"]*+"(?!\s*+\.)"#,
            r#"\bin\s*+\(\s*+"[^()]*+\)"#,
            r"\b(?!(?:in|key|unique|index|on|over|exists|as)\b)[a-z_]\w*+\([^(),]*+,[^()]*+\)",
            r#"(?:\.\s*+)?"[^"]*+"(?=\s*+\|\|)"#,
            r"\bvalues\b.*?(?=\breturning\b|\bon\s++conflict\b|\z)",
            // Any other name is read whole: nothing may start inside it.
            r#"(?<name>"[^"]*+")"#,
        ];
        ascii_pattern(&format!("(?is){}", places.join("|")))
    });

    let mask = |part: &str| {
        let masked = STRING.try_replacen(part, 0, |found: &Captures<str>| {
            found
                .name("names")
                .map_or("?", |names| names.as_str())
                .to_owned()
        });
        masked.map_or_else(|_| "?".to_owned(), Into::into)
    };
    if WITHOUT_FROM.is_match(template).ok()? {
        return Some(mask(template));
    }
    let masked = PLACES.try_replacen(template, 0, |found: &Captures<str>| {
        let place = found.get(0).map_or("", |place| place.as_str());
        if found.name("name").is_some() {
            return place.to_owned();
        }
        mask(place)
    });
    masked.ok().map(Into::into)
}
