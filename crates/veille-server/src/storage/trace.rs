//! Every event of a trace.
use super::{
    details, log,
    window::{Reader, Rows},
};
use crate::{
    clock::DAY,
    protocol::{Event, Kind, level},
};
use anyhow::{Result, anyhow};
use rusqlite::{Connection, OptionalExtension, Row};
use serde::Serialize;
use serde_json::value::RawValue;
use std::{
    collections::{HashMap, HashSet},
    rc::Rc,
};

/// Beyond, the next texts of a trace are empty, to bound the answer. In bytes.
const MAX_TEXTS: usize = 700_000;
const MAX_ROWS: usize = 2001;

/// An event of a trace. A browser cannot hold 64 bits in a number: the identifiers are texts.
#[derive(Clone, Debug, Serialize)]
pub struct TraceEvent {
    pub entry_id: String,
    pub start_us: u64,
    pub kind: &'static str,
    pub key: String,
    pub status: u16,
    pub duration_us: u32,
    pub flags: u8,
    pub query_count: u32,
    pub query_us: u64,
    pub repeat_max: u32,
    pub repeat_key: Option<String>,
    pub http_count: u32,
    pub http_us: u64,
    pub attempt: u16,
    pub waited_us: u64,
    /// The fingerprint, in hexadecimal.
    pub user: Option<String>,
    pub label: String,
    pub exception_class: String,
    pub message: String,
    pub stack: String,
    pub queue: String,
    pub server: String,
    pub release: String,
    /// The issues that this entry reports.
    pub issues: Rows,
    #[serde(skip)]
    pub is_detail: bool,
    #[serde(skip)]
    pub failed: bool,
}

impl From<Event> for TraceEvent {
    fn from(event: Event) -> Self {
        let known = |id: u64| (id != 0).then_some(id);
        Self {
            is_detail: event.is_detail(),
            failed: event.failed(),
            entry_id: event.entry_id.to_string(),
            start_us: event.start_us,
            // The screens show both in the same way.
            kind: match event.kind {
                Kind::Line => Kind::Log.name(),
                kind => kind.name(),
            },
            key: event.key.to_string(),
            status: event.status,
            duration_us: event.duration_us,
            flags: event.flags,
            query_count: event.query_count,
            query_us: event.query_us,
            repeat_max: event.repeat_max,
            repeat_key: known(event.repeat_key).map(|key| key.to_string()),
            http_count: event.http_count,
            http_us: event.http_us,
            attempt: event.attempt,
            waited_us: event.waited_us,
            user: known(event.user).map(|user| format!("{user:016x}")),
            label: event.label,
            exception_class: event.exception_class,
            message: event.message,
            stack: event.stack,
            queue: event.queue,
            server: event.server,
            release: event.release,
            issues: Rows::new(),
        }
    }
}

/// An event without its texts, which are only read for the shown rows.
struct Found {
    /// The file of its day.
    db: Rc<Connection>,
    event: Event,
    named: bool,
    /// Its row, unless it is a detail.
    entry: Option<i64>,
    failure: Option<i64>,
    issues: Rows,
}

impl Found {
    fn detail(db: &Rc<Connection>, event: Event, named: bool) -> Self {
        Self {
            db: db.clone(),
            event,
            named,
            entry: None,
            failure: None,
            issues: Rows::new(),
        }
    }
}

/// The first rows of a trace, however many go by.
#[derive(Default)]
struct First(Vec<Found>);

impl First {
    fn push(&mut self, found: Found) {
        self.0.push(found);
        if self.0.len() >= 2 * MAX_ROWS {
            self.cut();
        }
    }

    /// The entries first, then the log before their errors and its warnings, never to lose them at the limit. Its other
    /// lines come last: the Log screen has them too.
    fn cut(&mut self) {
        self.0.sort_by_key(|Found { event, .. }| {
            let rank = match event.kind {
                Kind::Line if event.status < level::WARNING => 3,
                Kind::Query | Kind::Http => 2,
                Kind::Log | Kind::Line => 1,
                Kind::Request | Kind::Job | Kind::Command | Kind::Task => 0,
            };
            (rank, event.start_us, event.entry_id)
        });
        self.0.truncate(MAX_ROWS);
    }
}

impl Reader<'_> {
    /// A job can follow its request by several days: search every file. `every_line`: of the log, and not only those
    /// before an error.
    pub fn trace(&self, id: u64, every_line: bool) -> Result<Vec<TraceEvent>> {
        let mut first = First::default();
        let mut days = Vec::new();
        for day in self.files.days()? {
            let mut db = self.files.read_day(day)?;
            self.limit_time(&mut db)?;
            let db = Rc::new(db);
            find(&db, id, &mut first)?;
            days.push((day, db));
        }
        if every_line {
            find_lines(&days, id, &mut first)?;
        }
        first.cut();
        for (_, db) in days {
            self.find_issues(&db, id, &mut first)?;
        }
        let mut size = 0;
        let events = first.0.into_iter().map(|mut found| {
            read_texts(&mut found)?;
            let mut event = TraceEvent {
                issues: found.issues,
                ..TraceEvent::from(found.event)
            };
            // The class of an exception is short, and says the most.
            let texts = [
                &mut event.label,
                &mut event.message,
                &mut event.stack,
                &mut event.queue,
                &mut event.server,
                &mut event.release,
            ];
            size +=
                event.exception_class.len() + texts.iter().map(|text| text.len()).sum::<usize>();
            if size > MAX_TEXTS {
                texts.into_iter().for_each(String::clear);
            }
            Ok(event)
        });
        events.collect()
    }

    /// Adds the issues of the shown entries of this file.
    fn find_issues(&self, db: &Rc<Connection>, id: u64, first: &mut First) -> Result<()> {
        let shown = first.0.iter_mut().filter(|found| Rc::ptr_eq(&found.db, db));
        let mut shown = shown
            .filter_map(|found| Some((found.entry?, &mut found.issues)))
            .collect::<HashMap<_, _>>();
        let id = id.cast_signed();
        let any = "SELECT EXISTS (SELECT 1 FROM symptom WHERE trace_id = ?1)";
        // Most traces have none. Opening the durable file for them would double their time.
        if shown.is_empty() || !db.query_row(any, [id], |row| row.get(0))? {
            return Ok(());
        }
        self.files.attach_durable(db)?;
        let mut issues = db.prepare(include_str!("queries/issues_of_trace.sql"))?;
        let mut rows = issues.query([id])?;
        while let Some(row) = rows.next()? {
            if let Some(issues) = shown.get_mut(&row.get(0)?) {
                issues.push(RawValue::from_string(row.get(1)?)?);
            }
        }
        Ok(())
    }
}

fn find(db: &Rc<Connection>, id: u64, first: &mut First) -> Result<()> {
    let mut entries = db.prepare(
        "SELECT entry.*, queue, server, release
         FROM entry JOIN source ON source.id = entry.source WHERE trace_id = ?1",
    )?;
    let mut rows = entries.query([id.cast_signed()])?;
    while let Some(row) = rows.next()? {
        first.push(Found {
            db: db.clone(),
            event: read_entry(row)?,
            named: true,
            entry: Some(row.get("id")?),
            failure: row.get("failure")?,
            issues: Rows::new(),
        });
    }
    let mut blocks = db.prepare("SELECT entry_id, block FROM detail WHERE trace_id = ?1")?;
    let mut rows = blocks.query([id.cast_signed()])?;
    while let Some(row) = rows.next()? {
        let entry_id = row.get::<_, i64>(0)?.cast_unsigned();
        for (event, named) in details::read(entry_id, row.get_ref(1)?.as_blob()?) {
            first.push(Found::detail(db, event, named));
        }
    }
    Ok(())
}

/// Every line of the log, when the application sends them. Those that came with an error only replace the ones that were
/// lost: the same line has the same time.
fn find_lines(days: &[(u64, Rc<Connection>)], id: u64, first: &mut First) -> Result<()> {
    // Without any entry, they can be of any day. Otherwise none comes before the first one starts, but the clock of its
    // machine may be ahead.
    let starts = first.0.iter().map(|found| found.event.start_us);
    let start = starts
        .min()
        .map_or(0, |start_us| start_us / 1_000_000 / DAY);
    let mut lines = First::default();
    for (day, db) in days {
        if day + 1 >= start {
            log::of_trace(db, id, 0..=i64::MAX.cast_unsigned(), |event| {
                lines.push(Found::detail(db, event, false));
            })?;
        }
    }
    if !lines.0.is_empty() {
        let logs = first.0.iter().map(|found| &found.event);
        let logs = logs.filter(|event| event.kind == Kind::Log);
        let mut lost = logs.map(|event| event.start_us).collect::<HashSet<_>>();
        for Found { event, .. } in &mut lines.0 {
            if lost.remove(&event.start_us) {
                // It takes the place of the other one, which the limit never cuts.
                event.kind = Kind::Log;
            }
        }
        // What follows an entry repeats its last lines: one is enough.
        first
            .0
            .retain(|Found { event, .. }| event.kind != Kind::Log || lost.remove(&event.start_us));
        first.0.append(&mut lines.0);
    }
    Ok(())
}

fn read_entry(row: &Row) -> Result<Event> {
    let id = |column| anyhow::Ok(row.get::<_, i64>(column)?.cast_unsigned());
    Ok(Event {
        entry_id: id("entry_id")?,
        start_us: row.get("start_us")?,
        kind: Kind::try_from(row.get::<_, u8>("kind")?).map_err(|error| anyhow!(error))?,
        key: id("key")?,
        status: row.get("status")?,
        duration_us: row.get("duration_us")?,
        flags: row.get("flags")?,
        query_count: row.get("query_count")?,
        query_us: id("query_us")?,
        repeat_max: row.get("repeat_max")?,
        repeat_key: id("repeat_key")?,
        http_count: row.get("http_count")?,
        http_us: id("http_us")?,
        attempt: row.get("attempt")?,
        waited_us: id("waited_us")?,
        user: id("user")?,
        queue: row.get("queue")?,
        server: row.get("server")?,
        release: row.get("release")?,
        ..Event::default()
    })
}

fn read_texts(found: &mut Found) -> Result<()> {
    let (db, event) = (&found.db, &mut found.event);
    if found.named {
        event.label = db
            .prepare_cached("SELECT text FROM label WHERE key = ?1")?
            .query_row([event.key.cast_signed()], |row| row.get(0))
            // Erased with an issue that had the same line.
            .optional()?
            .unwrap_or_default();
    }
    if let Some(id) = found.failure {
        (event.exception_class, event.message, event.stack) = db
            .prepare_cached("SELECT class, message, stack FROM failure WHERE id = ?1")?
            .query_row([id], |row| row.try_into())
            // Erased with its entry, since this one was read.
            .optional()?
            .unwrap_or_default();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_huge_trace_never_holds_more_than_what_it_shows() {
        let db = Rc::new(Connection::open_in_memory().unwrap());
        let mut first = First::default();
        for n in (0..100_000).rev() {
            let event = Event {
                start_us: n,
                // One entry and one line every thousand queries.
                kind: match n % 1000 {
                    0 => Kind::Request,
                    500 => Kind::Log,
                    _ => Kind::Query,
                },
                ..Event::default()
            };
            first.push(Found::detail(&db, event, false));
            assert!(first.0.len() < 2 * MAX_ROWS);
        }
        first.cut();
        let starts = first.0.iter().map(|found| found.event.start_us);
        let entries = (0..100).map(|n| n * 1000);
        let lines = (0..100).map(|n| n * 1000 + 500);
        let queries = (0..).filter(|n| n % 500 != 0);
        assert!(starts.eq(entries.chain(lines).chain(queries).take(MAX_ROWS)));
    }

    #[test]
    fn an_error_erased_while_its_trace_is_read_has_no_text() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE TABLE failure (id, class, message, stack)")
            .unwrap();
        let mut found = Found::detail(&Rc::new(db), Event::default(), false);
        found.failure = Some(1);
        read_texts(&mut found).unwrap();
        assert_eq!(found.event.message, "");
    }
}
