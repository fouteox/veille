//! The issues, drawn from the entries that are already written and kept in the durable file.
//!
//! The reception does not wait for them: an entry is examined a few seconds after its write. The number of the
//! last examined entry is written with the issues, so none is counted twice, even after a sudden stop.
use super::{
    HOURS_KEPT_DAYS,
    files::Files,
    period::Period,
    window::{Reader, Rows, rows, union},
};
use crate::clock::{DAY, MINUTE};
use anyhow::Result;
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;

const SECOND: u64 = 1_000_000;
/// Beyond, the oldest ones go. No application has so many different errors.
const MAX_ISSUES: u64 = 10_000;

/// What the user decided about an issue. The numbers are those of the column `choice`.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, JsonSchema, PartialEq)]
#[serde(rename_all = "kebab-case")]
#[schemars(inline)]
pub enum State {
    #[default]
    Todo = 0,
    Resolved = 1,
    Ignored = 2,
}

/// An issue, and its last occurrences in the period.
#[derive(Debug, Serialize)]
pub struct IssuePage {
    pub issue: Box<RawValue>,
    pub occurrences: Rows,
}

/// The last entry and the last run of the scheduler examined in a file.
type Examined = (u64, u64);

/// The issues that wait for a decision.
const TODO: &str = "FROM issue WHERE raised_us > 0 AND state = 0";

pub fn count_todo(files: &Files) -> Result<u64> {
    let count = format!("SELECT count(*) {TODO}");
    Ok(files
        .read_durable()?
        .query_row(&count, [], |row| row.get(0))?)
}

/// Their identifiers.
pub fn todo(db: &Connection) -> Result<Vec<u64>> {
    let mut todo = db.prepare(&format!("SELECT id {TODO}"))?;
    let todo = todo.query_map([], |row| row.get(0))?;
    Ok(todo.collect::<rusqlite::Result<_>>()?)
}

/// Examines the entries that arrived since the last call. `started`: the start of Veille, or the end of a full disk.
/// `closed`: the end of the last computed hour.
pub fn track(files: &Files, now: u64, started: u64, closed: u64) -> Result<()> {
    let mut db = files.write_durable()?;
    let last_day: u64 = db.query_row("SELECT coalesce(max(day), 0) FROM tracked", [], |row| {
        row.get(0)
    })?;
    for day in files.days()? {
        let known = db
            .prepare_cached("SELECT entry, schedule FROM tracked WHERE day = ?1")?
            .query_row([day], |row| row.try_into())
            .optional()?;
        // The other days, already read, receive nothing more. The last one may have been read in part if Veille
        // stopped, and that of yesterday has just finished.
        if known.is_none() || day >= last_day || day + 1 >= now / DAY {
            track_day(files, &mut db, now, started, day, known.unwrap_or_default())?;
        }
    }
    raise_slow_requests(files, &db, now, closed)?;
    db.execute(
        "DELETE FROM issue WHERE last_us < ?1
         OR id IN (SELECT id FROM issue ORDER BY last_us DESC LIMIT -1 OFFSET ?2)",
        params![
            now.saturating_sub(HOURS_KEPT_DAYS * DAY) * SECOND,
            MAX_ISSUES
        ],
    )?;
    Ok(())
}

fn track_day(
    files: &Files,
    db: &mut Connection,
    now: u64,
    started: u64,
    day: u64,
    known: Examined,
) -> Result<()> {
    files.attach(db, day, "day")?;
    let last: Examined = db.query_row(
        "SELECT (SELECT coalesce(max(id), 0) FROM day.entry), (SELECT coalesce(max(id), 0) FROM day.schedule)",
        [],
        |row| row.try_into(),
    )?;
    if last != known {
        // Neither "IMMEDIATE" nor a read first: the first write only locks the durable file, and the reception
        // keeps that of the day.
        let tx = db.transaction()?;
        tx.execute(
            include_str!("queries/track_issues.sql"),
            params![known.0, last.0, now * SECOND, day],
        )?;
        // An error is an issue from the first time, an N+1 from five in a day.
        tx.execute(
            "UPDATE issue SET raised_us = last_us
             WHERE raised_us < last_us AND (type <= 2 OR type = 4 AND frequent)",
            [],
        )?;
        track_missed_tasks(&tx, known.1, now, started)?;
        tx.execute(
            "INSERT OR REPLACE INTO tracked VALUES (?1, ?2, ?3)",
            params![day, last.0, last.1],
        )?;
        tx.commit()?;
    }
    Ok(db.execute_batch("DETACH day")?)
}

/// Compares each run of the scheduler with the previous one: a task whose time came between both was not
/// launched. A run that arrived late, or from another server, is ignored. That of a clock ahead happens now:
/// kept as it is, it would hide all the next ones.
fn track_missed_tasks(tx: &Transaction, known: u64, now: u64, started: u64) -> Result<()> {
    let mut runs = tx.prepare("SELECT id FROM day.schedule WHERE id > ?1 ORDER BY id")?;
    let runs = runs.query_map([known], |row| row.get::<_, u64>(0))?;
    for run in runs.collect::<rusqlite::Result<Vec<_>>>()? {
        tx.prepare_cached(include_str!("queries/track_missed_tasks.sql"))?
            .execute([run, started, now * SECOND])?;
        tx.execute(
            "INSERT OR REPLACE INTO main.schedule
             SELECT 1, min(run.start_us, ?2), tasks FROM day.schedule AS run WHERE id = ?1
                 AND NOT EXISTS (SELECT 1 FROM main.schedule WHERE start_us >= min(run.start_us, ?2))",
            [run, now * SECOND],
        )?;
    }
    Ok(())
}

/// A route is only slow when more than one request out of twenty exceeds a second, over 24 hours or since it was
/// resolved. Until then, it is examined again.
fn raise_slow_requests(files: &Files, db: &Connection, now: u64, closed: u64) -> Result<()> {
    let from = now.saturating_sub(DAY) / MINUTE * MINUTE;
    let mut waiting = db.prepare(
        "SELECT id, entry_key, max(choice_us / 60000000 * 60, ?1) FROM issue
         WHERE type = 3 AND frequent AND raised_us < last_us AND fifth >= ?1 * 1000000",
    )?;
    let waiting = waiting.query_map([from], |row| row.try_into())?;
    let waiting = waiting.collect::<rusqlite::Result<Vec<(i64, i64, u64)>>>()?;
    if waiting.is_empty() {
        return Ok(());
    }
    let (recent, names) = files.read(&[now / DAY - 1, now / DAY])?;
    // Search each step by its key: going through the day would read every other route.
    let minutes = union(
        &names,
        "SELECT durations FROM step CROSS JOIN $.minute USING (start) WHERE next = start + 60 AND kind = 1 AND key = ?1",
    );
    // A step is a finished hour, or else a minute. The first one is empty.
    let mut slow = recent.prepare(&format!(
        "WITH RECURSIVE step(start, next) AS (
             SELECT ?2, ?2 UNION ALL
             SELECT next, next + iif(next % 3600 = 0 AND next < ?4, 3600, 60) FROM step WHERE next <= ?3
         )
         SELECT coalesce(sketch_percentile(durations, 0.95), 0) > 1000000 FROM (
             {minutes} UNION ALL
             SELECT durations FROM step CROSS JOIN hour USING (start)
             WHERE next = start + 3600 AND kind = 1 AND key = ?1
         )"
    ))?;
    for (id, route, from) in waiting {
        if slow.query_row(params![route, from, now, closed], |row| row.get(0))? {
            db.execute("UPDATE issue SET raised_us = last_us WHERE id = ?1", [id])?;
        }
    }
    Ok(())
}

/// False when this issue does not exist, or no longer.
pub fn choose(files: &Files, now: u64, id: u32, state: State) -> Result<bool> {
    let changed = files.write_durable()?.execute(
        // Only the return of a resolved issue is announced: the user knows the one they reopen or ignore.
        "UPDATE issue SET choice = ?2, choice_us = ?3, announced = ?2 <> 1 WHERE id = ?1",
        params![id, state as u8, now * SECOND],
    )?;
    Ok(changed != 0)
}

impl Reader<'_> {
    pub fn issues(&self, state: State) -> Result<Rows> {
        self.describe(
            &self.files.read_durable()?,
            &format!("state = {}", state as u8),
        )
    }

    /// Nothing when this issue does not exist, or no longer.
    pub fn issue(&self, id: u32, period: Period) -> Result<Option<IssuePage>> {
        let window = self.occurrences(id.into(), period)?;
        let Some(issue) = self.describe(&window.db, &format!("id = {id}"))?.pop() else {
            return Ok(None);
        };
        let occurrences = rows(&window.db, include_str!("queries/occurrences.sql"), [])?;
        Ok(Some(IssuePage { issue, occurrences }))
    }

    fn describe(&self, db: &Connection, which: &str) -> Result<Rows> {
        let sql = include_str!("queries/issues.sql").replace('$', which);
        let oldest = (self.now / DAY).saturating_sub(self.retention_days);
        rows(db, &sql, [oldest])
    }
}
