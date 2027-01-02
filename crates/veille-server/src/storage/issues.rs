//! The issues, drawn from the entries that are already written and kept in the durable file.
//!
//! The reception does not wait for them: an entry is examined a few seconds after its write. The number of the
//! last examined entry is written with the issues, so none is counted twice, even after a sudden stop.
use super::{
    HOURS_KEPT_DAYS, details,
    files::Files,
    log, outbox,
    period::Period,
    window::{Reader, Rows, first_rows, rows, union},
};
use crate::{
    clock::{DAY, MINUTE},
    protocol::{Event, Kind, MAX_LOG_LINES, flag},
};
use anyhow::Result;
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use std::collections::HashMap;
use tracing::error;

const SECOND: u64 = 1_000_000;
/// Beyond, the oldest ones go. No application has so many different errors.
const MAX_ISSUES: u64 = 10_000;
/// Beyond, the oldest ones go: back to one of them, the application would seem to have a new version.
pub const MAX_DEPLOYMENTS: u64 = 1000;
/// The number of the last issue, if it is gone: see `keep_last_number`.
const LAST_GONE: &str = "(SELECT seq FROM sqlite_sequence \
    WHERE name = 'issue' AND seq > (SELECT coalesce(max(id), 0) FROM issue))";

/// Where an issue stands. The numbers are those of the column `choice`.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, JsonSchema, PartialEq)]
#[serde(rename_all = "kebab-case")]
#[schemars(inline)]
pub enum State {
    #[default]
    Todo = 0,
    Resolved = 1,
    Ignored = 2,
}

/// What the user decides about an issue.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Choice {
    Todo,
    Resolved,
    /// Resolved, but the versions already met still have it. Without any, it is resolved at once.
    NextDeployment,
    Ignored,
}

/// The issues in a state, without their stacks.
#[derive(Debug, Serialize)]
pub struct IssueList {
    pub issues: Rows,
    /// The last ones were left out: the answer would be too long.
    pub more: bool,
}

/// An issue, and its last occurrences in the period.
#[derive(Debug, Serialize)]
pub struct IssuePage {
    pub issue: Box<RawValue>,
    pub occurrences: Rows,
    /// What the application logged before the last occurrence, in this order.
    pub log: Vec<LineBefore>,
}

#[derive(Debug, Serialize)]
pub struct LogLine {
    pub start_us: u64,
    /// Its number, see `protocol::level`.
    pub level: u16,
    pub message: String,
    /// The package cut its text.
    pub cut: bool,
}

impl From<Event> for LogLine {
    fn from(event: Event) -> Self {
        Self {
            start_us: event.start_us,
            level: event.status,
            cut: event.has(flag::CUT_TEXT),
            message: event.label,
        }
    }
}

/// A line that came with an error.
#[derive(Debug, Serialize)]
pub struct LineBefore {
    #[serde(flatten)]
    pub line: LogLine,
    /// The same line with its data, when the application sends its whole log.
    pub whole: Option<LogLine>,
}

/// The last entry, the last run of the scheduler and the last source examined in a file. No source: an older Veille
/// examined it.
type Examined = (u64, u64, Option<u64>);

/// The identifiers of the issues that wait for a decision.
pub fn todo(db: &Connection) -> Result<Vec<u64>> {
    let mut todo = db.prepare("SELECT id FROM issue WHERE raised_us > 0 AND state = 0")?;
    let todo = todo.query_map([], |row| row.get(0))?;
    Ok(todo.collect::<rusqlite::Result<_>>()?)
}

/// Examines the entries that arrived since the last call. `started`: the start of Veille, or the end of a full disk.
/// `closed`: the end of the last computed hour.
pub fn track(files: &Files, now_us: u64, started: u64, closed: u64) -> Result<()> {
    let now = now_us / SECOND;
    let mut db = files.write_durable()?;
    let last_day: u64 = db.query_row("SELECT coalesce(max(day), 0) FROM tracked", [], |row| {
        row.get(0)
    })?;
    for day in files.days()? {
        let known: Option<Examined> = db
            .prepare_cached("SELECT entry, schedule, source FROM tracked WHERE day = ?1")?
            .query_row([day], |row| row.try_into())
            .optional()?;
        // The other days, already read, receive nothing more. The last one may have been read in part if Veille
        // stopped, and that of yesterday has just finished.
        if known.is_none_or(|known| known.2.is_none()) || day >= last_day || day + 1 >= now / DAY {
            track_day(
                files,
                &mut db,
                now_us,
                started,
                day,
                known.unwrap_or_default(),
            )?;
        }
    }
    raise_slow_requests(files, &db, now, closed)?;
    outbox::expire(&db, now)?;
    let oldest = now.saturating_sub(HOURS_KEPT_DAYS * DAY) * SECOND;
    // Together: an issue that arrived in between would go without its number.
    let tx = db.transaction()?;
    keep_last_number(&tx)?;
    tx.execute(
        "DELETE FROM issue WHERE last_us < ?1
         OR id IN (SELECT id FROM issue ORDER BY last_us DESC LIMIT -1 OFFSET ?2)",
        params![oldest, MAX_ISSUES],
    )?;
    // The run alone is not enough: some packages announce nothing before a task is due, which can take a year.
    tx.execute(
        "DELETE FROM schedule WHERE start_us < ?1
         AND NOT EXISTS (SELECT 1 FROM json_each(tasks) WHERE value ->> 1 >= ?1 / 1000000)",
        [oldest],
    )?;
    Ok(tx.commit()?)
}

/// Before any removal. SQLite would give the number of the last issue again once it is gone: an old link, or a screen
/// left open, would then reach another issue. AUTOINCREMENT keeps its numbers in the same table, but it would use one
/// each time a known issue happens again.
fn keep_last_number(db: &Connection) -> Result<()> {
    Ok(db.execute_batch(
        "INSERT INTO sqlite_sequence
             SELECT 'issue', 0 WHERE NOT EXISTS (SELECT 1 FROM sqlite_sequence WHERE name = 'issue');
         UPDATE sqlite_sequence SET seq = last FROM (SELECT max(id) AS last FROM issue)
             WHERE name = 'issue' AND seq < last",
    )?)
}

fn track_day(
    files: &Files,
    db: &mut Connection,
    now_us: u64,
    started: u64,
    day: u64,
    known: Examined,
) -> Result<()> {
    files.attach(db, day, "day")?;
    let last: Examined = db.query_row(
        "SELECT (SELECT coalesce(max(id), 0) FROM day.entry), (SELECT coalesce(max(id), 0) FROM day.schedule),
             (SELECT coalesce(max(id), 0) FROM day.source)",
        [],
        |row| row.try_into(),
    )?;
    if last != known {
        // Neither "IMMEDIATE" nor a read first: the first write only locks the durable file, and the reception
        // keeps that of the day.
        let tx = db.transaction()?;
        if last.2 != known.2 {
            // After an update from Veille 0.4, a version that only its issues told takes its place when a day has it.
            let is_update = known.0 > 0 && known.2.is_none();
            // Each source is only read once: whoever invents versions does not slow this down. The new entries come
            // first, or SQLite would index those of the whole day.
            tx.execute(
                "WITH start AS MATERIALIZED (
                     SELECT source AS id, min(start_us) AS first_us FROM day.entry WHERE id > ?2 GROUP BY source
                 ), met AS (
                     SELECT release, min(?1, coalesce(min(first_us), ?1)) AS first_us, min(id) AS first
                     FROM day.source LEFT JOIN start USING (id)
                     WHERE id > ?3 AND release <> '' GROUP BY release ORDER BY max(id) DESC LIMIT ?4
                 )
                 INSERT OR REPLACE INTO deployment (release, first_us)
                 SELECT release, met.first_us FROM met LEFT JOIN deployment AS known USING (release)
                 WHERE known.id IS NULL OR ?5 AND known.first_us = 0 ORDER BY first",
                params![now_us, known.0, known.2.unwrap_or(0), MAX_DEPLOYMENTS, is_update],
            )?;
            tx.execute(
                "DELETE FROM deployment WHERE id <= (SELECT id FROM deployment ORDER BY id DESC LIMIT 1 OFFSET ?1)",
                [MAX_DEPLOYMENTS],
            )?;
        }
        tx.execute(
            &include_str!("queries/track_issues.sql").replace('$', LAST_GONE),
            params![known.0, last.0, now_us, day],
        )?;
        // An error is an issue from the first time, an N+1 from five in a day.
        tx.execute(
            "UPDATE issue SET raised_us = counted_us
             WHERE raised_us < counted_us AND (type <= 2 OR type = 4 AND frequent)",
            [],
        )?;
        track_missed_tasks(&tx, known.1, now_us, started)?;
        tx.execute(
            "INSERT OR REPLACE INTO tracked VALUES (?1, ?2, ?3, ?4)",
            params![day, last.0, last.1, last.2],
        )?;
        tx.commit()?;
    }
    Ok(db.execute_batch("DETACH day")?)
}

/// Compares each run of the scheduler with the previous one: a task whose time came between both was not
/// launched. A run that arrived late, or from another server, is ignored. That of a clock ahead happens now:
/// kept as it is, it would hide all the next ones.
fn track_missed_tasks(tx: &Transaction, known: u64, now_us: u64, started: u64) -> Result<()> {
    let mut runs = tx.prepare("SELECT id FROM day.schedule WHERE id > ?1 ORDER BY id")?;
    let runs = runs.query_map([known], |row| row.get::<_, u64>(0))?;
    let missed = include_str!("queries/track_missed_tasks.sql").replace('$', LAST_GONE);
    for run in runs.collect::<rusqlite::Result<Vec<_>>>()? {
        tx.prepare_cached(&missed)?
            .execute([run, started, now_us])?;
        tx.execute(
            "INSERT OR REPLACE INTO main.schedule
             SELECT 1, min(run.start_us, ?2), tasks FROM day.schedule AS run WHERE id = ?1
                 AND NOT EXISTS (SELECT 1 FROM main.schedule WHERE start_us >= min(run.start_us, ?2))",
            [run, now_us],
        )?;
    }
    Ok(())
}

/// A route is only slow when more than one request out of twenty exceeds a second, over 24 hours, or since it was
/// resolved and the deployment that this was waiting for. Until then, it is examined again.
fn raise_slow_requests(files: &Files, db: &Connection, now: u64, closed: u64) -> Result<()> {
    let from = now.saturating_sub(DAY) / MINUTE * MINUTE;
    let mut waiting = db.prepare(
        // "fifth" comes first when the requests that count have no version.
        "SELECT id, entry_key, max(?1, choice_us / 60000000 * 60, coalesce(min(fifth, (
             SELECT min(first_us) FROM deployment WHERE deployment.id > after_deployment
         )) / 60000000 * 60, 0)) FROM issue
         WHERE type = 3 AND frequent AND raised_us < counted_us AND fifth >= ?1 * 1000000",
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
            db.execute(
                "UPDATE issue SET raised_us = counted_us WHERE id = ?1",
                [id],
            )?;
        }
    }
    Ok(())
}

/// False when this issue does not exist, or no longer.
pub fn choose(files: &Files, now_us: u64, id: u32, choice: Choice) -> Result<bool> {
    let (state, waits) = match choice {
        Choice::Todo => (State::Todo, false),
        Choice::Resolved => (State::Resolved, false),
        Choice::NextDeployment => (State::Resolved, true),
        Choice::Ignored => (State::Ignored, false),
    };
    let changed = files.write_durable()?.execute(
        // Only the return of a resolved issue is announced: the user knows the one they reopen or ignore.
        "UPDATE issue SET choice = ?2, choice_us = ?3, announced = ?2 <> 1,
             after_deployment = iif(?4, (SELECT max(id) FROM deployment), NULL)
         WHERE id = ?1",
        params![id, state as u8, now_us, waits],
    )?;
    Ok(changed != 0)
}

impl Reader<'_> {
    pub fn issues(&self, state: State) -> Result<IssueList> {
        let state = format!("state = {}", state as u8);
        let mut db = self.files.read_durable()?;
        self.limit_time(&mut db)?;
        let (issues, more) = self.describe(&db, &state, false)?;
        Ok(IssueList { issues, more })
    }

    /// Nothing when this issue does not exist, or no longer.
    pub fn issue(&self, id: u32, period: Period) -> Result<Option<IssuePage>> {
        // Before the period opens its files: together, they would hold much more memory.
        let log = self.last_log(id)?;
        let window = self.occurrences(id.into(), period)?;
        let (mut found, _) = self.describe(&window.db, &format!("id = {id}"), true)?;
        let Some(issue) = found.pop() else {
            return Ok(None);
        };
        let occurrences = rows(&window.db, include_str!("queries/occurrences.sql"), [])?;
        Ok(Some(IssuePage {
            issue,
            occurrences,
            log,
        }))
    }

    /// The lines that came with the last trace of an error, whatever the period: like its stack, the issue shows them
    /// as long as their day is kept.
    fn last_log(&self, id: u32) -> Result<Vec<LineBefore>> {
        let mut db = self.files.read_durable()?;
        self.limit_time(&mut db)?;
        let day = "SELECT trace_day FROM issue WHERE id = ?1 AND type <= 2";
        let day = db.query_row(day, [id], |row| row.get(0)).optional()?;
        let Some(day) = day.filter(|day| self.files.has(*day)) else {
            return Ok(Vec::new());
        };
        self.files.attach(&db, day, "day")?;
        let mut blocks = db.prepare(include_str!("queries/last_details.sql"))?;
        let mut blocks = blocks.query([id])?;
        let mut label = db.prepare("SELECT text FROM day.label WHERE key = ?1")?;
        let mut log = Vec::<LineBefore>::new();
        let mut entry = (0, 0);
        while let Some(row) = blocks.next()? {
            entry = (row.get(0)?, row.get(1)?);
            for (mut event, _) in details::read(0, row.get_ref(2)?.as_blob()?) {
                if event.kind == Kind::Log && log.len() < MAX_LOG_LINES {
                    let text = label.query_row([event.key.cast_signed()], |row| row.get(0));
                    event.label = text.optional()?.unwrap_or_default();
                    log.push(LineBefore {
                        line: event.into(),
                        whole: None,
                    });
                }
            }
        }
        log.sort_by_key(|before| before.line.start_us);
        // The issue is worth more than these data, which can be many, or damaged.
        if let Err(error) = self.find_data(&mut log, day, entry) {
            error!("the data of the lines before an error: {error:#}");
        }
        Ok(log)
    }

    /// Finds these lines of an entry, in the order of time, in the whole log.
    fn find_data(
        &self,
        log: &mut [LineBefore],
        day: u64,
        (trace_id, entry_id): (i64, i64),
    ) -> Result<()> {
        let (Some(first), Some(last)) = (log.first(), log.last()) else {
            return Ok(());
        };
        let times = first.line.start_us..=last.line.start_us;
        let starts = log.iter().map(|before| (before.line.start_us, Vec::new()));
        let mut found = starts.collect::<HashMap<_, Vec<LogLine>>>();
        // A line is in the file of the day when it arrived. A job can fail days later, and the lines leave after the
        // error: midnight can come in between.
        let days = (times.start() / SECOND / DAY).min(day)..=day + 1;
        for day in self
            .files
            .days()?
            .into_iter()
            .filter(|day| days.contains(day))
        {
            let mut db = self.files.read_day(day)?;
            self.limit_time(&mut db)?;
            log::of_trace(&db, trace_id.cast_unsigned(), times.clone(), |event| {
                if event.entry_id == entry_id.cast_unsigned()
                    && let Some(lines) = found.get_mut(&event.start_us)
                    // A second one is enough to show none.
                    && lines.len() < 2
                {
                    lines.push(event.into());
                }
            })?;
        }
        // The same line has the same time. Written together by several threads, nothing tells which one is which.
        for same in log.chunk_by_mut(|one, next| one.line.start_us == next.line.start_us) {
            if let [before] = same
                && let Some(lines) = found.get_mut(&before.line.start_us)
                && lines.len() == 1
            {
                before.whole = lines.pop();
            }
        }
        Ok(())
    }

    fn describe(&self, db: &Connection, which: &str, stack: bool) -> Result<(Rows, bool)> {
        let sql = include_str!("queries/issues.sql").replace('$', which);
        let oldest = (self.now / DAY).saturating_sub(self.retention_days);
        first_rows(db, &sql, params![oldest, stack])
    }
}
