//! The answers to small cases computed by hand.
mod alerts;
mod applications;
mod charts;
mod deployments;
mod erase;
mod files;
mod issue_pages;
mod issues;
mod launch;
mod lists;
mod log;
mod missed_tasks;
mod traces;
mod traffic;
mod window;

use super::{
    chart::Curve,
    files::Files,
    hours,
    issues::{Choice, State},
    lists::{List, Order, RunKind},
    log::{LogPage, Search},
    period::Period,
    window::Reader,
    writer::{Part, Writer},
};
use crate::{
    clock::{DAY, HOUR, MINUTE},
    ingest::QueuedBatch,
    protocol::{
        ERROR_ONLY, Envelope, Event, Kind, MAX_LOG_LINES, Schedule, Share, flag, key, level,
        testing::sample_event,
    },
};
use anyhow::Result;
use rusqlite::Connection;
use serde_json::{Value, json};
use std::{iter, sync::Arc, time::Duration};
use tempfile::TempDir;

const KEPT: u8 = flag::KEPT;
const FAILED: u8 = flag::KEPT | flag::EXCEPTION;
const DETAIL: u8 = flag::KEPT | flag::DETAIL;
/// In microseconds.
const SECOND: u64 = 1_000_000;
/// A day at 10:30, UTC.
const NOW: u64 = 20_000 * DAY + 10 * HOUR + 30 * MINUTE;
/// The start of its hour.
const THIS_HOUR: u64 = NOW / HOUR * HOUR;
const RETENTION_DAYS: u64 = 7;

struct Store {
    folder: TempDir,
    files: Files,
    writer: Writer,
    now: u64,
    closed: u64,
    sequence: u64,
}

fn to_json(value: impl serde::Serialize) -> Value {
    serde_json::to_value(value).unwrap()
}

/// The rows of an answer, without the wrapping of `RawValue`.
fn to_rows(value: impl serde::Serialize) -> Vec<Value> {
    serde_json::from_slice(&serde_json::to_vec(&value).unwrap()).unwrap()
}

fn pick<const N: usize>(row: &Value, names: [&str; N]) -> Value {
    names.map(|name| row[name].clone()).to_vec().into()
}

fn pick_all<const N: usize>(rows: &[Value], names: [&str; N]) -> Vec<Value> {
    rows.iter().map(|row| pick(row, names)).collect()
}

impl Store {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let files = Files::open(folder.path().into()).unwrap();
        let writer = Writer::open(&files, NOW).unwrap();
        Self {
            folder,
            files,
            writer,
            now: NOW,
            closed: 0,
            sequence: 0,
        }
    }

    /// Gives the durable file back to an older Veille, which had applied this many migrations.
    fn downgrade(&self, migrations: u32) {
        let old = Connection::open(self.folder.path().join("veille.db")).unwrap();
        let undo = [
            "DROP TABLE application",
            "DROP INDEX issue_waiting; DROP INDEX issue_last; DROP TABLE deployment;
             ALTER TABLE issue DROP COLUMN counted_us; ALTER TABLE issue DROP COLUMN after_deployment;
             ALTER TABLE tracked DROP COLUMN source",
        ];
        for undo in &undo[migrations as usize - 2..] {
            old.execute_batch(undo).unwrap();
        }
        old.pragma_update(None, "user_version", migrations).unwrap();
    }

    fn insert(&mut self, events: Vec<Event>) {
        self.sequence += 1;
        self.send(vec![Envelope {
            sender: 3,
            sequence: self.sequence,
            shares: vec![events.into()],
            ..Envelope::default()
        }]);
    }

    /// Runs of the scheduler, with the next date of each task.
    fn schedule(&mut self, runs: &[(u64, &[(&str, u64)])]) {
        self.sequence += 1;
        self.send(vec![Envelope {
            sender: 3,
            sequence: self.sequence,
            shares: vec![Share {
                schedules: schedules(runs),
                ..Share::default()
            }],
            ..Envelope::default()
        }]);
    }

    fn send(&mut self, batches: Vec<Envelope>) {
        let batches = batches.into_iter().map(QueuedBatch::new).map(Arc::new);
        let batches = batches.collect::<Vec<_>>();
        self.write(self.now, &batches).unwrap();
    }

    /// As the first application, without a name.
    fn write(&mut self, now: u64, batches: &[Arc<QueuedBatch>]) -> Result<()> {
        let part = Part {
            names: vec![Arc::default()],
            is_first: true,
            refused: vec![],
        };
        self.writer.insert(&self.files, now, batches, &part)
    }

    fn refresh(&mut self) {
        self.closed = hours::refresh(&self.files, self.now, RETENTION_DAYS).unwrap();
    }

    fn reader(&self) -> Reader<'_> {
        Reader {
            files: &self.files,
            now: self.now,
            closed: self.closed,
            started: self.files.attentive_since(self.now, 0),
            retention_days: RETENTION_DAYS,
            time_limit: Duration::from_secs(5),
        }
    }

    fn list_of(&self, list: List, period: Period) -> Vec<Value> {
        to_rows(self.reader().list(list, period).unwrap())
    }

    /// Over 24 hours.
    fn list(&self, list: List) -> Vec<Value> {
        self.list_of(list, Period::Day)
    }

    /// Of key 5, over 24 hours.
    fn runs(&self, kind: RunKind, order: Order) -> Vec<Value> {
        to_rows(self.reader().runs(kind, 5, order, Period::Day).unwrap())
    }

    fn chart(&self, curve: Curve, key: Option<u64>, period: Period) -> Value {
        assert!(curve.accepts(key));
        to_json(self.reader().chart(curve, key, period).unwrap())
    }

    /// Start, value and errors of each step.
    fn points(&self, curve: Curve, key: Option<u64>, period: Period) -> Vec<(u64, u64, u64)> {
        let chart = self.chart(curve, key, period);
        let points = chart["points"].as_array().unwrap().iter();
        let number = |value: &Value| value.as_u64().unwrap();
        points
            .map(|p| (number(&p[0]), number(&p[1]), number(&p[2])))
            .collect()
    }

    fn total(&self, curve: Curve, key: Option<u64>, period: Period) -> u64 {
        let points = self.points(curve, key, period);
        points.iter().map(|(_, value, _)| value).sum()
    }

    fn trace(&self, id: u64) -> Vec<Value> {
        to_rows(self.reader().trace(id, true).unwrap())
    }

    fn issues(&self, state: State) -> Vec<Value> {
        to_rows(self.reader().issues(state).unwrap().issues)
    }

    /// The hours kept for this route, and those of each of its 4xx statuses.
    fn hours(&self, key: u64) -> u64 {
        let db = self.files.write_durable().unwrap();
        let count = "SELECT count(*) FROM hour WHERE key = ?1";
        db.query_row(count, [key], |row| row.get(0)).unwrap()
    }
}

fn schedules(runs: &[(u64, &[(&str, u64)])]) -> Vec<Schedule> {
    let runs = runs.iter().map(|(at, tasks)| Schedule {
        start_us: at * 1_000_000,
        tasks: tasks
            .iter()
            .map(|(task, next)| ((*task).into(), (*next).try_into().unwrap()))
            .collect(),
    });
    runs.collect()
}

/// A successful entry of 1 ms, started at this second.
fn entry(at: u64, key: u64) -> Event {
    Event {
        start_us: at * 1_000_000,
        key,
        label: format!("GET /{key}"),
        ..sample_event(200, 1000)
    }
}

fn job(event: Event) -> Event {
    Event {
        kind: Kind::Job,
        key: 5,
        label: "App\\Jobs\\Send".into(),
        ..event
    }
}

fn query(at: u64, key: u64) -> Event {
    Event {
        kind: Kind::Query,
        flags: DETAIL,
        label: format!("select {key}"),
        ..entry(at, key)
    }
}

/// A query refused by the database has no duration.
fn refused_query(at: u64, key: u64) -> Event {
    Event {
        status: 500,
        duration_us: 0,
        ..query(at, key)
    }
}

/// An outgoing request of the entry of this trace.
fn http(trace_id: u64, host: &str, status: u16) -> Event {
    Event {
        kind: Kind::Http,
        status,
        trace_id,
        label: host.into(),
        ..query(NOW, key(host))
    }
}

/// A line of the log of the entry of this trace.
fn line(at: u64, trace_id: u64, status: u16, text: &str) -> Event {
    Event {
        kind: Kind::Log,
        status,
        duration_us: 0,
        trace_id,
        label: text.into(),
        ..query(at, key(text))
    }
}

/// The same line, for an application that sends all of them.
fn logged(at: u64, trace_id: u64, status: u16, text: &str) -> Event {
    Event {
        kind: Kind::Line,
        ..line(at, trace_id, status, text)
    }
}

/// Its trace has the number of its second.
fn error(at: u64, [class, message, stack]: [&str; 3]) -> Event {
    Event {
        status: 500,
        flags: FAILED,
        trace_id: at,
        exception_class: class.into(),
        message: message.into(),
        stack: stack.into(),
        ..entry(at, 1)
    }
}

fn refusal(at: u64) -> Event {
    error(at, ["Refused", "no", "app/A.php:1"])
}

/// From this version of the application, empty when unknown.
fn released(release: &str, event: Event) -> Event {
    from_source(event, ["", "web-1", release])
}

fn slow(at: u64) -> Event {
    Event {
        duration_us: 2_000_000,
        ..entry(at, 7)
    }
}

fn from_source(event: Event, [queue, server, release]: [&str; 3]) -> Event {
    Event {
        queue: queue.into(),
        server: server.into(),
        release: release.into(),
        ..event
    }
}

#[track_caller]
fn near(found: &Value, expected: f64) {
    let found = found.as_f64().unwrap();
    assert!(
        (found - expected).abs() <= expected * 0.011,
        "{found} {expected}"
    );
}
