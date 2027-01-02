//! A request, job, command or scheduled task, with its queries and outgoing requests.
//!
//! While the application waits, they are only noted. They are masked and encoded later, on another thread.
mod encoder;
mod failure;
mod label;
mod log;
mod names;
mod site;
#[cfg(test)]
mod tests;

pub(crate) use encoder::{Frames, Origin};
pub(crate) use failure::Failure;
pub(crate) use label::Label;
pub(crate) use names::TaskNames;
pub(crate) use site::Site;

use crate::{
    journal::Place,
    masking,
    trace::{Trace, random},
};
use laravel::db::Driver;
use log::{Line, Log};
use std::{
    collections::{HashMap, HashSet},
    panic::Location,
    ptr,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use veille_protocol::{ERROR_ONLY, FAILED, Kind, MAX_DETAILS, SLOW, flag, key};

/// SQL texts held until the end of the entry.
const MAX_SQL_BYTES: usize = 1 << 20;
/// Errors sent on their own for the same execution. A loop must not send thousands.
pub(crate) const MAX_FOLLOW_UPS: usize = 10;
const ADVANCE: &str = "laravel.workflow.advance.v1";
const WORKFLOW: &str = "workflow ";

pub(crate) struct Entry {
    pub kind: Kind,
    pub label: String,
    /// When a task runs, as a cron expression. Empty for any other entry.
    pub schedule: String,
    pub trace: Trace,
    pub queue: String,
    /// From 1 for a job, zero for any other entry.
    pub attempt: u16,
    /// Among `REQUEUED` and `COUNTED`.
    pub flags: u8,
    /// A success teaches nothing and is not worth sending.
    pub only_failure: bool,
    id: u64,
    /// The entry to which the lines of the log belong: this one, or the one that it follows.
    log_id: u64,
    start_us: u64,
    clock: Instant,
    query_count: u32,
    query_time: Duration,
    http_count: u32,
    http_time: Duration,
    queries: Vec<Query>,
    /// Where each query is among them.
    known: HashMap<QueryKey, usize>,
    sql_bytes: usize,
    details: Vec<Detail>,
    log: Log,
    failures: Vec<Reported>,
}

/// An error, with its date in microseconds and the lines of the log that precede it.
struct Reported {
    failure: Failure,
    at: u64,
    log: Log,
}

/// The driver, and the hash of the text.
type QueryKey = (u8, u64);

/// A SQL text as the application wrote it, and how many times an entry ran it.
struct Query {
    key: QueryKey,
    sql: String,
    driver: Driver,
    location: &'static Location<'static>,
    count: u32,
}

struct Detail {
    subject: Subject,
    status: u16,
    start_us: u64,
    duration: Duration,
}

enum Subject {
    /// Its place among the queries of the entry.
    Query(usize),
    Host(String),
}

/// An entry that is over, ready to leave the thread of the application.
pub(crate) struct Finished {
    entry: Entry,
    status: u16,
    duration: Duration,
    /// What precedes the error of this entry.
    log: Log,
}

pub(crate) fn micros(duration: Duration) -> u64 {
    duration.as_micros().try_into().unwrap_or(u64::MAX)
}

pub(crate) fn now_us() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(1, micros)
}

impl Entry {
    pub fn new(kind: Kind, label: String, trace: Trace) -> Self {
        let id = random();
        Self {
            kind,
            label,
            schedule: String::new(),
            trace,
            queue: String::new(),
            attempt: 0,
            flags: 0,
            only_failure: false,
            id,
            log_id: id,
            start_us: now_us(),
            clock: Instant::now(),
            query_count: 0,
            query_time: Duration::ZERO,
            http_count: 0,
            http_time: Duration::ZERO,
            queries: Vec::new(),
            known: HashMap::new(),
            sql_bytes: 0,
            details: Vec::new(),
            log: Log::default(),
            failures: Vec::new(),
        }
    }

    /// Called right after the query. Its text is copied once.
    pub fn query(
        &mut self,
        sql: &str,
        driver: Driver,
        location: &'static Location<'static>,
        status: u16,
        duration: Duration,
    ) {
        self.query_count = self.query_count.saturating_add(1);
        self.query_time += duration;
        let key = (driver as u8, key(sql));
        let index = if let Some(index) = self.known.get(&key) {
            *index
        } else {
            let sql = masking::readable_sql(sql);
            if self.sql_bytes + sql.len() > MAX_SQL_BYTES {
                return;
            }
            self.sql_bytes += sql.len();
            self.queries.push(Query {
                key,
                sql: sql.to_owned(),
                driver,
                location,
                count: 0,
            });
            let index = self.queries.len() - 1;
            self.known.insert(key, index);
            index
        };
        if let Some(query) = self.queries.get_mut(index) {
            query.count = query.count.saturating_add(1);
        }
        self.detail(Subject::Query(index), status, duration);
    }

    /// Called when the response of an outgoing request arrives, or when it will not.
    pub fn http(&mut self, host: String, status: u16, duration: Duration) {
        self.http_count = self.http_count.saturating_add(1);
        self.http_time += duration;
        self.detail(Subject::Host(host), status, duration);
    }

    fn detail(&mut self, subject: Subject, status: u16, duration: Duration) {
        if self.details.len() < MAX_DETAILS {
            self.details.push(Detail {
                subject,
                status,
                start_us: (self.now_us().saturating_sub(micros(duration))).max(1),
                duration,
            });
        }
    }

    /// The clock of the machine may move. That of the entry does not.
    fn now_us(&self) -> u64 {
        self.start_us + micros(self.clock.elapsed())
    }

    /// The last error belongs to this entry, and the others are sent on their own. In a loop, the errors of one line
    /// are the same error: only the last one is kept. This gives back the one that this error replaces, if any.
    pub fn report(&mut self, error: laravel::Error, message: String) -> Option<Failure> {
        let at = self.now_us();
        self.failures
            .retain(|known| matches!(known.failure, Failure::Error(..)));
        let failures = &mut self.failures;
        let last = failures.len().checked_sub(1);
        let replaced = failures
            .iter()
            .position(|known| known.failure.is_repeated_by(&error, &message))
            .or(last.filter(|last| *last >= MAX_FOLLOW_UPS))
            .map(|index| failures.remove(index).failure);
        failures.push(Reported {
            failure: Failure::Error(error, message),
            at,
            log: self.log.clone(),
        });
        replaced
    }

    /// An error logged on its own. Only the first is kept, so that a loop costs nothing, and a reported error
    /// replaces it: it is often the same one, with its real origin.
    pub fn log_error(&mut self, message: String, site: Site) {
        if self.failures.is_empty() {
            let failure = Failure::Log { message, site };
            self.failures.push(Reported {
                failure,
                at: self.now_us(),
                log: self.log.clone(),
            });
        }
    }

    /// Any line of the log, once its own error is known: it does not precede itself. This gives back where and when it
    /// was written, by which Veille knows it again in the whole log. Without a message, only its data says something,
    /// and only the whole log has it.
    pub fn log(&mut self, level: u16, message: String) -> (Place, u64) {
        let start_us = self.now_us();
        if !message.trim_ascii().is_empty() {
            self.log.push(Line {
                level,
                message,
                start_us,
            });
        }
        ((self.trace.id, self.log_id), start_us)
    }

    pub fn has_failed(&self) -> bool {
        !self.failures.is_empty()
    }

    /// Gives the job that advances a workflow, the same for all of them, the name of this workflow.
    pub fn advance(&mut self, workflow: &str) {
        if self.kind == Kind::Job && self.label == ADVANCE {
            self.label = format!("{WORKFLOW}{workflow}");
        }
    }

    fn workflow(&self) -> Option<&str> {
        let is_workflow = self.kind == Kind::Job && self.label.starts_with(WORKFLOW);
        is_workflow.then_some(&self.label)
    }

    /// `None` when it is not worth sending.
    pub fn finish(mut self, status: u16) -> Option<Finished> {
        let duration = self.clock.elapsed();
        let has_failed = status >= FAILED || self.has_failed();
        if self.only_failure && !has_failed {
            return None;
        }
        if has_failed || duration > SLOW {
            self.trace = self.trace.always_kept();
        }
        let all = std::mem::take(&mut self.log);
        let log = match self.failures.last_mut() {
            Some(last) => std::mem::take(&mut last.log),
            None if has_failed => all,
            None => Log::default(),
        };
        Some(Finished {
            entry: self,
            status,
            duration,
            log,
        })
    }

    /// What still runs once this entry is finished: same trace, same name, already counted. Only its errors are
    /// worth sending.
    pub fn follow_up(&self) -> Self {
        Self {
            schedule: self.schedule.clone(),
            queue: self.queue.clone(),
            attempt: self.attempt,
            flags: flag::COUNTED,
            only_failure: true,
            log: self.log.clone(),
            log_id: self.log_id,
            ..Self::new(self.kind, self.label.clone(), self.trace)
        }
    }
}

impl Finished {
    pub fn is_task(&self) -> bool {
        self.entry.kind == Kind::Task
    }

    pub fn name_task(&mut self, names: &TaskNames) {
        self.entry.label = names.of(std::mem::take(&mut self.entry.label), &self.entry.schedule);
    }

    /// About what it holds in memory.
    pub fn weight(&self) -> usize {
        const ENTRY: usize = 1024;
        let failures = self.entry.failures.iter();
        // The errors share the lines that precede several of them.
        let mut lines = HashSet::new();
        let lines = self
            .logs()
            .flat_map(Log::lines)
            .filter(|line| lines.insert(ptr::from_ref(*line)));
        ENTRY
            + self.entry.sql_bytes
            + self.entry.details.capacity() * size_of::<Detail>()
            + lines.map(Line::weight).sum::<usize>()
            + failures.map(|known| known.failure.weight()).sum::<usize>()
    }

    /// To count them when they are lost.
    pub fn event_count(&self) -> u32 {
        let details = if self.entry.trace.kept {
            self.entry.details.len()
        } else {
            0
        };
        let failures = self.entry.failures.len().max(1);
        let logs = self.logs().map(|log| log.lines().len());
        u32::try_from(details + failures + logs.sum::<usize>()).unwrap_or(u32::MAX)
    }

    /// The lines sent with each error.
    fn logs(&self) -> impl Iterator<Item = &Log> {
        let earlier = self.entry.failures.iter().map(|known| &known.log);
        earlier.chain([&self.log])
    }

    /// The errors reported before the last one, each in its own entry.
    fn split(mut self) -> (Self, Vec<Self>) {
        let last = self.entry.failures.pop();
        let earlier = std::mem::take(&mut self.entry.failures);
        let earlier = earlier.into_iter().map(|mut known| Self {
            status: ERROR_ONLY,
            duration: Duration::ZERO,
            log: std::mem::take(&mut known.log),
            entry: Entry {
                start_us: known.at,
                failures: vec![known],
                ..self.entry.follow_up()
            },
        });
        let earlier = earlier.collect();
        self.entry.failures.extend(last);
        (self, earlier)
    }
}
