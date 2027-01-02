//! Every line of the log, for the applications that send them.
//!
//! The lines wait in small open blocks, one for each write. Once there are enough of them, they are gathered in finished
//! blocks, with a filter that spares a search from reading most of them.
mod block;
mod filter;
mod search;

use super::{files, issues::LogLine, period::Period, window::Reader};
use crate::{
    clock::DAY,
    protocol::{Event, Kind, flag, key},
};
use anyhow::Result;
use block::{Block, FULL, Line};
use rusqlite::{Connection, Transaction, TransactionBehavior, params};
use search::Words;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    ops::RangeInclusive,
    time::{Duration, Instant},
};

/// Open blocks gathered even before they fill one: each of them slows the searches down.
const MAX_OPEN: usize = 256;
/// The lines of an answer.
const PAGE: usize = 100;
/// Then the answer tells how far it went, and the next request goes on from there.
pub const SEARCH_TIME: Duration = Duration::from_millis(300);

/// The lines among these events.
pub fn lines(events: &[Event]) -> impl Iterator<Item = Line<'_>> {
    let lines = events.iter().filter(|event| event.kind == Kind::Line);
    lines.map(|event| Line {
        start_us: event.start_us,
        level: event.status,
        cut: event.has(flag::CUT_TEXT),
        trace_id: event.trace_id,
        entry_id: event.entry_id,
        text: &event.label,
    })
}

/// Adds these lines to the file of a day.
pub fn save(tx: &Transaction, lines: &[Line]) -> Result<()> {
    if lines.is_empty() {
        return Ok(());
    }
    let next = "SELECT coalesce((SELECT id + lines FROM line ORDER BY id DESC LIMIT 1), 1)";
    let next = tx.prepare_cached(next)?.query_row([], |row| row.get(0))?;
    let open = "SELECT count(*), coalesce(sum(size), 0) FROM line WHERE filter IS NULL";
    let (count, size): (usize, usize) = tx
        .prepare_cached(open)?
        .query_row([], |row| row.try_into())?;
    let added = lines.iter().map(Line::size).sum::<usize>();
    if count < MAX_OPEN && size + added < FULL {
        return insert(tx, next, lines, false);
    }
    let open = "SELECT id, block FROM line WHERE filter IS NULL ORDER BY id";
    let mut open = tx.prepare_cached(open)?;
    let open = open.query_map([], |row| <(i64, Vec<u8>)>::try_from(row))?;
    let open = open.collect::<rusqlite::Result<Vec<_>>>()?;
    tx.execute("DELETE FROM line WHERE filter IS NULL", [])?;
    let mut id = open.first().map_or(next, |(id, _)| *id);
    // A damaged block takes its lines away, but stops nothing.
    let open = open.iter().filter_map(|(_, block)| Block::read(block));
    let open = open.collect::<Vec<_>>();
    let mut block = Vec::new();
    let mut size = 0;
    for line in open
        .iter()
        .flat_map(Block::lines)
        .chain(lines.iter().copied())
    {
        size += line.size();
        block.push(line);
        if size >= FULL {
            insert(tx, id, &block, true)?;
            id = id.saturating_add_unsigned(block.len() as u64);
            block.clear();
            size = 0;
        }
    }
    if block.is_empty() {
        return Ok(());
    }
    insert(tx, id, &block, false)
}

/// Takes the place of a block with the same number.
fn insert(db: &Connection, id: i64, lines: &[Line], finished: bool) -> Result<()> {
    let filter = finished.then(|| {
        let mut tokens = Vec::new();
        for line in lines {
            tokens.push(filter::trace_token(line.trace_id));
            tokens.extend(filter::tokens(&filter::fold(line.text)));
        }
        filter::write(tokens)
    });
    let starts = || lines.iter().map(|line| line.start_us);
    db.prepare_cached("INSERT OR REPLACE INTO line VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)")?
        .execute(params![
            id,
            lines.len(),
            starts().min(),
            starts().max(),
            lines.iter().map(|line| line.level).max(),
            lines.iter().map(Line::size).sum::<usize>(),
            filter,
            block::write(lines, finished)?
        ])?;
    Ok(())
}

/// The file of a day written by an older Veille has no table for them, and never gets it.
fn has_lines(db: &Connection) -> Result<bool> {
    Ok(db.table_exists(None, "line")?
        && db.query_row("SELECT EXISTS (SELECT 1 FROM line)", [], |row| row.get(0))?)
}

/// Nothing for a damaged block: it takes its lines away, but hides no other one.
fn read_block(db: &Connection, id: i64) -> Result<Option<Block>> {
    let mut block = db.prepare_cached("SELECT block FROM line WHERE id = ?1")?;
    Ok(block.query_row([id], |row| Ok(Block::read(row.get_ref(0)?.as_blob()?)))?)
}

/// The lines of a trace in the file of a day, as details of its entries. `times`: only the blocks that hold some of them
/// are read.
pub fn of_trace(
    db: &Connection,
    id: u64,
    times: RangeInclusive<u64>,
    mut each: impl FnMut(Event),
) -> Result<()> {
    if !has_lines(db)? {
        return Ok(());
    }
    let token = [filter::trace_token(id)];
    let mut blocks =
        db.prepare("SELECT id, filter FROM line WHERE last_us >= ?1 AND first_us <= ?2")?;
    let mut blocks = blocks.query([times.start(), times.end()])?;
    while let Some(row) = blocks.next()? {
        let filter = row.get_ref(1)?.as_blob_or_null()?;
        if filter.is_some_and(|filter| !filter::may_hold(filter, &token)) {
            continue;
        }
        let block = read_block(db, row.get(0)?)?;
        let lines = block.iter().flat_map(Block::lines);
        for line in lines.filter(|line| line.trace_id == id) {
            each(Event {
                status: line.level,
                trace_id: id,
                entry_id: line.entry_id,
                start_us: line.start_us,
                kind: Kind::Line,
                key: key(line.text),
                flags: flag::KEPT | flag::DETAIL | if line.cut { flag::CUT_TEXT } else { 0 },
                label: line.text.to_owned(),
                ..Event::default()
            });
        }
    }
    Ok(())
}

/// Erases the lines of these entries, by trace, in the file of a day.
pub fn erase(db: &mut Connection, entries: &HashSet<(u64, u64)>) -> Result<()> {
    if !has_lines(db)? {
        return Ok(());
    }
    let traces = entries.iter().map(|(trace, _)| *trace);
    let traces = traces.collect::<HashSet<_>>().into_iter();
    let traces = traces
        .map(|trace| [filter::trace_token(trace)])
        .collect::<Vec<_>>();
    // The long part, without stopping the reception, which never changes a finished block.
    let last = erase_after(db, 0, "filter IS NOT NULL", entries, &traces)?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    erase_after(&tx, last, "true", entries, &traces)?;
    Ok(tx.commit()?)
}

/// Does it in these blocks, from the one after `last`. Gives the last one.
fn erase_after(
    db: &Connection,
    mut last: i64,
    which: &str,
    entries: &HashSet<(u64, u64)>,
    traces: &[[u64; 1]],
) -> Result<i64> {
    let mut wanted = Vec::new();
    let sql = format!("SELECT id, filter FROM line WHERE id > ?1 AND {which} ORDER BY id");
    let mut blocks = db.prepare(&sql)?;
    let mut blocks = blocks.query([last])?;
    while let Some(row) = blocks.next()? {
        last = row.get(0)?;
        let filter = row.get_ref(1)?.as_blob_or_null()?;
        let may_hold = |filter| traces.iter().any(|trace| filter::may_hold(filter, trace));
        if filter.is_none_or(may_hold) {
            wanted.push((last, filter.is_some()));
        }
    }
    for (id, finished) in wanted {
        let Some(block) = read_block(db, id)? else {
            continue;
        };
        let (erased, kept): (Vec<_>, Vec<_>) = block
            .lines()
            .partition(|line| entries.contains(&(line.trace_id, line.entry_id)));
        if erased.is_empty() {
            continue;
        }
        files::to_clean(db)?;
        if kept.is_empty() {
            db.execute("DELETE FROM line WHERE id = ?1", [id])?;
        } else {
            insert(db, id, &kept, finished)?;
        }
    }
    Ok(last)
}

/// Where a search goes on: in this day of reception, before this line.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(try_from = "String", into = "String")]
pub struct Place {
    day: u64,
    line: i64,
}

impl TryFrom<String> for Place {
    type Error = &'static str;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        let place = text.split_once('-').and_then(|(day, line)| {
            let (day, line) = (day.parse().ok()?, line.parse().ok()?);
            Some(Self { day, line })
        });
        place.ok_or("a place is a day and the number of a line")
    }
}

impl From<Place> for String {
    fn from(Place { day, line }: Place) -> Self {
        format!("{day}-{line}")
    }
}

/// What to look for.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Search {
    pub period: Period,
    /// Words that a line must all hold.
    pub q: String,
    /// The lowest level.
    pub level: u16,
    pub before: Option<Place>,
}

#[derive(Debug, Serialize)]
pub struct Found {
    /// A browser cannot hold 64 bits in a number: a text.
    pub trace_id: String,
    #[serde(flatten)]
    pub line: LogLine,
}

/// The last lines received first.
#[derive(Debug, Default, Serialize)]
pub struct LogPage {
    pub lines: Vec<Found>,
    /// Where to go on. Nothing once the whole period was read.
    pub next: Option<Place>,
    /// The time of the oldest line that was looked at, in Unix microseconds.
    pub reached_us: Option<u64>,
    /// Whether the application ever sent its log, among the days that are kept.
    pub any: bool,
}

impl LogPage {
    fn in_order(mut self) -> Self {
        self.lines
            .sort_by_key(|found| std::cmp::Reverse(found.line.start_us));
        self
    }

    /// Adds the last of these lines, until the page is full. Gives the number of the last one added.
    fn take(&mut self, lines: Vec<(i64, Line)>) -> Option<i64> {
        let mut last = None;
        for (number, line) in lines.into_iter().rev().take(PAGE - self.lines.len()) {
            last = Some(number);
            self.lines.push(Found {
                trace_id: line.trace_id.to_string(),
                line: LogLine {
                    start_us: line.start_us,
                    level: line.level,
                    message: line.text.to_owned(),
                    cut: line.cut,
                },
            });
        }
        last
    }
}

impl Reader<'_> {
    /// The last lines received first, then in the order of their time. `time`: what it may take, beyond one block.
    pub fn log(&self, search: &Search, time: Duration) -> Result<LogPage> {
        let start = search.period.start(self.now);
        let start_us = start * 1_000_000;
        let words = Words::new(&search.q);
        let until = Instant::now() + time;
        let mut found = LogPage::default();
        for day in self.files.days()?.into_iter().rev() {
            let mut db = self.files.read_day(day)?;
            if !has_lines(&db)? {
                continue;
            }
            found.any = true;
            if day < start / DAY {
                break;
            }
            let before = match search.before {
                Some(place) if place.day < day => continue,
                Some(place) if place.day == day => place.line,
                _ => i64::MAX,
            };
            self.limit_time(&mut db)?;
            let mut blocks = db.prepare(
                "SELECT id, first_us, filter FROM line WHERE id < ?1 AND last_us >= ?2 AND level >= ?3
                 ORDER BY id DESC",
            )?;
            let mut blocks = blocks.query(params![before, start_us, search.level])?;
            while let Some(row) = blocks.next()? {
                if found.lines.len() == PAGE || (found.next.is_some() && Instant::now() > until) {
                    return Ok(found.in_order());
                }
                let mut line = row.get(0)?;
                let filter = row.get_ref(2)?.as_blob_or_null()?;
                let block = if filter.is_none_or(|filter| words.may_be_in(filter)) {
                    read_block(&db, line)?
                } else {
                    None
                };
                if let Some(block) = block {
                    let lines = words.lines(&block).into_iter();
                    let lines = lines
                        .map(|(place, found)| (line.saturating_add_unsigned(place as u64), found));
                    let wanted = lines.filter(|(number, line)| {
                        *number < before && line.start_us >= start_us && line.level >= search.level
                    });
                    line = found.take(wanted.collect()).unwrap_or(line);
                }
                found.next = Some(Place { day, line });
                found.reached_us = Some(row.get(1)?);
            }
        }
        // Everything was read, unless the page was filled in the middle of the last block.
        if found.lines.len() < PAGE {
            found.next = None;
        }
        Ok(found.in_order())
    }
}
