//! What deserves an alert. Each message is written with the state it announces, in a single transaction: an
//! alert is neither forgotten, nor repeated after a restart.
use super::{
    applications::FIRST,
    files::Files,
    recent::{Recent, Silence},
};
use crate::{
    clock::{DAY, HOUR, MINUTE},
    protocol::{Kind, MASKED_MESSAGE, NO_ANSWER},
};
use anyhow::Result;
use rusqlite::{Connection, OptionalExtension, Row, Transaction, TransactionBehavior, params};
use std::{fmt::Write, mem};

/// Between two messages about issues, or two starts of the same alert. A failed deployment creates dozens of issues in a
/// row. In seconds.
const PAUSE: u64 = 5 * MINUTE;
/// Issues detailed in a message, which counts the others.
const ISSUES_SHOWN: usize = 5;
/// Beyond, the tracking of the issues no longer counts.
const USERS_COUNTED: u64 = 100;
/// Characters kept from each text. Five issues then fit in the 2,000 characters of Discord, which would refuse the
/// whole message.
const TEXT_SHOWN: usize = 85;
/// Types that many errors share, in Go and in Rust above all, those of `vague_errors` in the protocol: the message
/// says more.
pub const VAGUE_ERRORS: [&str; 15] = [
    "*errors.errorString",
    "*errors.joinError",
    "*fmt.wrapErrors",
    "*queue.PanicError",
    "*schedule.PanicError",
    "*web.PanicError",
    "Log::alert",
    "Log::critical",
    "Log::emergency",
    "Log::error",
    "anyhow::Error",
    "core::io::error::Error",
    "laravel::error::Message",
    "laravel::errors::panic::Panic",
    "std::io::error::Error",
];
/// Below, a single error would make an alarming rate. A small application that is down is announced by its
/// issues.
const MIN_ERRORS: u64 = 10;
/// The alert starts at one error out of ten and ends below one out of twenty, not to go back and forth.
const RATE_START: u64 = 10;
const RATE_END: u64 = 20;
/// A scheduler launched every minute is never that late, even after a deployment. In seconds.
const SCHEDULER_LATE: u64 = 5 * MINUTE;

/// The kinds of entries under watch, and their name in an alert.
const WATCHED: [(Kind, &str); 3] = [
    (Kind::Request, "HTTP requests"),
    (Kind::Job, "jobs"),
    (Kind::Task, "scheduled tasks"),
];

/// The screen that every alert leads to, or to one of its lines.
const ISSUES: &str = "/issues";
/// The alert of a disk that is almost full.
const ROOM: &str = "room";
/// How long the disk must have had room before this alert ends. In seconds.
const ROOM_HELD: u64 = 5 * MINUTE;
const CHECK_AGENT: &str = "nothing reaches Veille any more. In that second case, check the connection \
    of the application (see the documentation of its package).";
const END_TO_COME: &str = "Another message will tell when it is over.";

/// Whose alerts these are.
#[derive(Default)]
pub struct Subject {
    pub id: u32,
    pub application: String,
    /// Veille follows other applications: the subject of each message gives the name of this one.
    pub among_others: bool,
    /// Where its readers open the dashboard, without a final slash, when Veille knows it.
    pub dashboard: Option<String>,
}

impl Subject {
    /// A screen of the dashboard, about this application.
    fn link(&self, path: &str) -> Option<String> {
        let dashboard = self.dashboard.as_deref()?;
        let separator = if path.contains('?') { '&' } else { '?' };
        Some(match self.id {
            FIRST => format!("{dashboard}{path}"),
            id => format!("{dashboard}{path}{separator}app={id}"),
        })
    }
}

struct Text {
    subject: String,
    body: String,
}

/// True when a message waits for its delivery.
pub fn write_alerts(
    files: &Files,
    now: u64,
    started: u64,
    channels: &[&str],
    about: &Subject,
) -> Result<bool> {
    let mut db = files.write_durable()?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let has_room = files.ensure_room(now);
    let mut about_disk = None;
    // All the files are on the same disk: one application tells it.
    if about.id == FIRST {
        about_disk = room(&tx, has_room, now)?;
    }
    let started = files.attentive_since(now, started);
    let recent = Recent::open(files, now, started)?;
    let mut news = issues(&tx, now, about)?;
    let mut others = Vec::from_iter(scheduler(&tx, now, started)?);
    for (kind, many) in WATCHED {
        others.extend(error_rate(&tx, &recent, kind, many)?);
        others.extend(silence(&tx, &recent, kind, many)?);
    }
    if let Some(issues) = about.link(ISSUES) {
        for text in about_disk.iter_mut().chain(&mut others) {
            write!(text.body, "\n{issues}")?;
        }
    }
    if about.among_others {
        let name = match &*about.application {
            "" => "unnamed application".into(),
            name => shorten(name.into(), TEXT_SHOWN),
        };
        for text in news.iter_mut().chain(&mut others) {
            text.subject = format!("[{name}] {}", text.subject);
        }
    }
    let texts = Vec::from_iter(about_disk.into_iter().chain(news).chain(others));
    for Text { subject, body } in &texts {
        for channel in channels {
            tx.execute(
                "INSERT INTO alert_message VALUES (NULL, ?1, ?2, ?3, ?4)",
                params![channel, now, subject, body],
            )?;
        }
    }
    tx.commit()?;
    Ok(!texts.is_empty())
}

/// Drops the messages about issues that wait for their delivery: one of these issues is erased, and nothing tells which
/// messages name it. The other issues are told again, without it.
pub fn forget_issues(tx: &Transaction) -> Result<()> {
    let waiting = "FROM alert_message WHERE subject LIKE '%your attention'";
    let oldest = format!("SELECT min(created_at) {waiting}");
    if let Some(oldest) = tx.query_row(&oldest, [], |row| row.get::<_, Option<u64>>(0))? {
        tx.execute(&format!("DELETE {waiting}"), [])?;
        // All those that it could tell, even if some of them were told before: no alert may be lost.
        tx.execute(
            "UPDATE issue SET announced = 0 WHERE raised_us > ?1",
            [oldest.saturating_sub(DAY) * 1_000_000],
        )?;
    }
    Ok(())
}

/// An old issue, from before the first channel, will wait for its next occurrence.
const NEWS: &str = "type IN (1, 2, 5) AND state = 0 AND announced = 0 AND raised_us > ?1";

fn issues(tx: &Transaction, now: u64, about: &Subject) -> Result<Option<Text>> {
    if since(tx, "issues")?.is_some_and(|last| last.abs_diff(now) < PAUSE) {
        return Ok(None);
    }
    let yesterday = now.saturating_sub(DAY) * 1_000_000;
    let mut query = tx.prepare(&format!(
        "SELECT *, state <> choice AS is_back, first_us / 1000000 AS first_seen,
             json_array_length(users) AS user_count
         FROM issue WHERE {NEWS} ORDER BY raised_us DESC, id"
    ))?;
    let mut rows = query.query([yesterday])?;
    let mut count = 0;
    let mut body = String::new();
    while let Some(row) = rows.next()? {
        count += 1;
        if count <= ISSUES_SHOWN {
            body += &describe(tx, row, about)?;
            body += "\n\n";
        }
    }
    if count == 0 {
        return Ok(None);
    }
    if count > ISSUES_SHOWN {
        writeln!(body, "And {} more.\n", count - ISSUES_SHOWN)?;
    }
    match about.link(ISSUES) {
        None => body += "Everything is on the Issues screen of the dashboard.",
        Some(screen) if count > ISSUES_SHOWN => {
            write!(body, "Everything is on the Issues screen: {screen}")?;
        }
        // Each issue has its own link.
        Some(_) => body.truncate(body.trim_end().len()),
    }
    let announce = format!("UPDATE issue SET announced = 1 WHERE {NEWS}");
    tx.execute(&announce, [yesterday])?;
    begin(tx, "issues", now)?;
    let subject = match count {
        1 => "an issue needs your attention".into(),
        _ => format!("{count} issues need your attention"),
    };
    Ok(Some(Text { subject, body }))
}

fn describe(tx: &Transaction, row: &Row, about: &Subject) -> Result<String> {
    // On seven days, as from the list: a message is not always read the same day.
    let link = about.link(&format!("{ISSUES}/{}?period=7d", row.get::<_, u32>("id")?));
    // A message holds five links and that of the list: they take their room from its fifteen texts.
    let taken = link
        .as_ref()
        .map_or(0, |link| (link.len() * 6).div_ceil(15));
    let shown = TEXT_SHOWN.saturating_sub(taken);
    let text = |column| anyhow::Ok(shorten(row.get(column)?, shown));
    let (class, mut message): (String, _) = (row.get("class")?, text("message")?);
    let is_vague = VAGUE_ERRORS.contains(&&*class);
    let class = if is_vague && !["", MASKED_MESSAGE].contains(&&*message) {
        mem::take(&mut message)
    } else {
        shorten(class, shown)
    };
    let missed = row
        .get::<_, Option<u64>>("scheduled_at")?
        .zip(row.get::<_, Option<u64>>("next_run_at")?);
    let title = if missed.is_some() {
        "Task not launched".into()
    } else if !class.is_empty() {
        class
    } else if row.get::<_, u8>("entry_kind")? == u8::from(Kind::Request) {
        // Only an HTTP request has a real status.
        let status: u16 = row.get("status")?;
        format!("Response {status} without a reported error")
    } else {
        "Failure without a reported error".into()
    };
    let back = if row.get("is_back")? {
        "Back again: "
    } else {
        ""
    };
    let mut lines = vec![format!("{back}{title}"), text("label")?];
    let (host, status): (_, u16) = (text("cause_host")?, row.get("cause_status")?);
    if let Some((scheduled, next)) = missed {
        let [scheduled, next] = [moment(tx, scheduled)?, moment(tx, next)?];
        lines.push(format!(
            "It was due on {scheduled}. Its next run is on {next}."
        ));
    } else if !message.is_empty() {
        lines.push(message);
    } else if status == NO_ANSWER {
        lines.push(format!("{host} did not answer"));
    } else if status != 0 {
        lines.push(format!("{host} answered {status}"));
    }
    let seen = if missed.is_some() { "Missed" } else { "Seen" };
    let first = moment(tx, row.get("first_seen")?)?;
    let seen = match row.get::<_, u64>("hits")? {
        1 => format!("{seen} once, on {first}"),
        hits => format!("{seen} {hits} times since {first}"),
    };
    let users = match row.get::<_, u64>("user_count")? {
        0 => String::new(),
        1 => ", 1 user affected".into(),
        many if many > USERS_COUNTED => format!(", more than {USERS_COUNTED} users affected"),
        many => format!(", {many} users affected"),
    };
    lines.push(seen + &users);
    lines.extend(link);
    Ok(lines.join("\n"))
}

fn error_rate(tx: &Transaction, recent: &Recent, kind: Kind, many: &str) -> Result<Option<Text>> {
    let name = format!("errors {}", kind.name());
    let (calls, errors) = recent.outcomes(kind)?;
    let from = moment(tx, recent.rate_from())?;
    let figures = format!("{errors} errors out of {calls} {many} since {from}.");
    match since(tx, &name)? {
        None if errors >= MIN_ERRORS && errors * RATE_START >= calls => {
            if !start(tx, &name, recent.now, recent.now)? {
                return Ok(None);
            }
            Ok(Some(Text {
                subject: format!("too many errors in the {many}"),
                body: format!("{figures}\n{END_TO_COME}"),
            }))
        }
        // Strictly below: without any call, nothing proves that the error is gone.
        Some(start) if errors * RATE_END < calls => {
            end(tx, &name)?;
            Ok(Some(Text {
                subject: format!("the {many} are back to normal"),
                body: format!(
                    "{figures}\nThe alert lasted {}.",
                    length(recent.now.saturating_sub(start))
                ),
            }))
        }
        _ => Ok(None),
    }
}

/// Without enough room on its disk, Veille writes no more events. The date is that of the last check that found it full:
/// a disk that comes and goes around this limit is told once.
fn room(tx: &Transaction, has_room: Result<()>, now: u64) -> Result<Option<Text>> {
    let full = since(tx, ROOM)?;
    if let Err(error) = has_room {
        begin(tx, ROOM, now)?;
        return Ok(full.is_none().then(|| Text {
            subject: "the disk is almost full".into(),
            body: format!(
                "{error:#}. It writes no more events until some room is made.\n{END_TO_COME}"
            ),
        }));
    }
    if full.is_none_or(|last| last.abs_diff(now) < ROOM_HELD) {
        return Ok(None);
    }
    end(tx, ROOM)?;
    Ok(Some(Text {
        subject: "the disk has room again".into(),
        body: "Veille writes the events that it receives.".into(),
    }))
}

fn silence(tx: &Transaction, recent: &Recent, kind: Kind, many: &str) -> Result<Option<Text>> {
    let stopped = match kind {
        Kind::Request => "The application is down",
        Kind::Job => "The workers are stopped",
        // The scheduler announces its own runs.
        _ => return Ok(None),
    };
    let name = format!("silence {}", kind.name());
    let last = recent.last(kind)?;
    if let Some(start) = since(tx, &name)? {
        if last <= start {
            return Ok(None);
        }
        end(tx, &name)?;
        return Ok(Some(Text {
            subject: format!("the {many} are coming in again"),
            body: format!("The silence lasted {}.", length(last - start)),
        }));
    }
    let Some(Silence { since, expected }) = recent.silence(kind, last)? else {
        return Ok(None);
    };
    if !start(tx, &name, since, recent.now)? {
        return Ok(None);
    }
    Ok(Some(Text {
        subject: format!("no more {many}"),
        body: format!(
            "Nothing since {}, while about {expected:.0} {many} usually come in during that time.\n\
             {stopped}, or {CHECK_AGENT}\n{END_TO_COME}",
            moment(tx, since)?
        ),
    }))
}

/// At each run of the scheduler, Laravel announces the next date of each task. When one of these dates goes by
/// without a new run, the scheduler is stopped.
fn scheduler(tx: &Transaction, now: u64, started: u64) -> Result<Option<Text>> {
    let last = tx.query_row(
        "SELECT start_us / 1000000, coalesce((SELECT min(value ->> 1) FROM json_each(tasks)), 0) FROM schedule",
        [],
        |row| row.try_into(),
    );
    let Some((last, due)): Option<(u64, u64)> = last.optional()? else {
        return Ok(None);
    };
    if let Some(start) = since(tx, "scheduler")? {
        if last <= start {
            return Ok(None);
        }
        end(tx, "scheduler")?;
        return Ok(Some(Text {
            subject: "the scheduler is running again".into(),
            body: format!(
                "It was stopped for {}. A task that missed its time and does not run again within the hour is \
                 reported apart.",
                length(last - start)
            ),
        }));
    }
    // Before its start, or on a full disk, Veille was the silent one.
    if due == 0 || due.max(started) + SCHEDULER_LATE > now {
        return Ok(None);
    }
    if !start(tx, "scheduler", last, now)? {
        return Ok(None);
    }
    let mut tasks = tx.prepare(
        "SELECT DISTINCT value ->> 0 FROM schedule, json_each(tasks) WHERE value ->> 1 <= ?1
         ORDER BY value ->> 1",
    )?;
    let tasks = tasks.query_map([now], |row| {
        row.get(0).map(|name| shorten(name, TEXT_SHOWN))
    })?;
    let tasks = tasks.collect::<rusqlite::Result<Vec<_>>>()?;
    let mut waiting = tasks.get(..ISSUES_SHOWN).unwrap_or(&tasks).join("\n");
    if tasks.len() > ISSUES_SHOWN {
        write!(waiting, "\nAnd {} more.", tasks.len() - ISSUES_SHOWN)?;
    }
    Ok(Some(Text {
        subject: "the scheduler is stopped".into(),
        body: format!(
            "Its last run was on {}. These tasks should have been launched since:\n{waiting}\n\n\
             The scheduler is no longer launched, or {CHECK_AGENT}\n{END_TO_COME}",
            moment(tx, last)?
        ),
    }))
}

fn since(tx: &Transaction, name: &str) -> Result<Option<u64>> {
    let mut query = tx.prepare_cached("SELECT since FROM ongoing_alert WHERE name = ?1")?;
    Ok(query.query_row([name], |row| row.get(0)).optional()?)
}

fn begin(tx: &Transaction, name: &str, at: u64) -> Result<()> {
    tx.execute(
        "INSERT OR REPLACE INTO ongoing_alert VALUES (?1, ?2)",
        params![name, at],
    )?;
    Ok(())
}

/// Begins this alert, unless it already did a short time ago: false, and it will be told later if it lasts.
fn start(tx: &Transaction, name: &str, at: u64, now: u64) -> Result<bool> {
    let told = format!("start of {name}");
    if since(tx, &told)?.is_some_and(|last| last.abs_diff(now) < PAUSE) {
        return Ok(false);
    }
    begin(tx, &told, now)?;
    begin(tx, name, at)?;
    Ok(true)
}

fn end(tx: &Transaction, name: &str) -> Result<()> {
    tx.execute("DELETE FROM ongoing_alert WHERE name = ?1", [name])?;
    Ok(())
}

fn shorten(text: String, shown: usize) -> String {
    if text.chars().count() <= shown {
        return text;
    }
    let kept = text.chars().take(shown.saturating_sub(1));
    kept.chain(['…']).collect()
}

/// "2026-12-22 10:05 UTC": a message does not know the time zone of its reader.
fn moment(db: &Connection, at: u64) -> Result<String> {
    let format = "SELECT strftime('%F %H:%M UTC', ?1, 'unixepoch')";
    Ok(db.query_row(format, [at], |row| row.get(0))?)
}

fn length(seconds: u64) -> String {
    match (seconds / HOUR, seconds % HOUR / MINUTE) {
        (0, minutes) => format!("{minutes} min"),
        (hours, minutes) => format!("{hours} h {minutes:02} min"),
    }
}
