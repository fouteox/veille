//! Every line of the log, for the applications that send them.
//!
//! The lines wait in small open blocks, one for each write. Once there are enough of them, they are gathered in finished
//! blocks, with a filter that spares a search from reading most of them.
mod block;
mod filter;
mod search;

use super::{issues::LogLine, period::Period, window::Reader};
use crate::{
    clock::DAY,
    protocol::{Event, Kind, flag, key},
};
use anyhow::Result;
use block::{Block, FULL, Line};
use rusqlite::{Connection, Transaction, params};
use search::Words;
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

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

fn insert(tx: &Transaction, id: i64, lines: &[Line], finished: bool) -> Result<()> {
    let filter = finished.then(|| {
        let texts = lines.iter().map(|line| line.text.to_lowercase());
        let mut tokens = lines
            .iter()
            .map(|line| filter::trace_token(line.trace_id))
            .collect::<Vec<_>>();
        texts.for_each(|text| tokens.extend(filter::tokens(&text)));
        filter::write(tokens)
    });
    let starts = || lines.iter().map(|line| line.start_us);
    tx.prepare_cached("INSERT INTO line VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)")?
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

/// The file of a day written by an older Veille has no line, and it is never changed.
fn has_lines(db: &Connection) -> Result<bool> {
    let table =
        "SELECT EXISTS (SELECT 1 FROM sqlite_schema WHERE type = 'table' AND name = 'line')";
    Ok(db.query_row(table, [], |row| row.get(0))?
        && db.query_row("SELECT EXISTS (SELECT 1 FROM line)", [], |row| row.get(0))?)
}

/// Nothing for a damaged block: it takes its lines away, but hides no other one.
fn read_block(db: &Connection, id: i64) -> Result<Option<Block>> {
    let mut block = db.prepare_cached("SELECT block FROM line WHERE id = ?1")?;
    Ok(block.query_row([id], |row| Ok(Block::read(row.get_ref(0)?.as_blob()?)))?)
}

/// The lines of a trace in the file of a day, as details of its entries.
pub fn of_trace(db: &Connection, id: u64, mut each: impl FnMut(Event)) -> Result<()> {
    if !has_lines(db)? {
        return Ok(());
    }
    let token = [filter::trace_token(id)];
    let mut blocks = db.prepare("SELECT id, filter FROM line")?;
    let mut blocks = blocks.query([])?;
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

    /// Adds the last lines of a block that these words, this level and this start allow, until the page is full.
    /// `first`: the number of its first line. Gives the number of the last line that was taken.
    fn take(
        &mut self,
        block: &Block,
        first: i64,
        words: &Words,
        wanted: impl Fn(i64, &Line) -> bool,
    ) -> i64 {
        let numbered = (first..).zip(block.lines());
        let mut picked = Vec::new();
        match words.lines(block) {
            None => picked.extend(numbered),
            Some(numbers) => {
                let mut numbers = numbers
                    .into_iter()
                    .map(|number| first.saturating_add_unsigned(number as u64))
                    .peekable();
                picked.extend(numbered.filter(|(number, _)| numbers.next_if_eq(number).is_some()));
            }
        }
        picked.retain(|(number, line)| wanted(*number, line));
        let mut last = first;
        for (number, line) in picked.into_iter().rev().take(PAGE - self.lines.len()) {
            last = number;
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
                    let wanted = |number, line: &Line| {
                        number < before && line.start_us >= start_us && line.level >= search.level
                    };
                    line = found.take(&block, line, &words, wanted);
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
