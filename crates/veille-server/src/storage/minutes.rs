//! The sums of each minute, by kind and by key.
use super::sketch::{Sketch, real};
use crate::{
    clock::MINUTE,
    protocol::{Event, FAILED, Kind, flag, key},
};
use rusqlite::{Result, Transaction, params};
use std::{collections::BTreeMap, ops::RangeInclusive};

/// Every event together, in "calls" only.
const ALL: u16 = 0;
/// One row for each queue of jobs: its attempts, and their waits in place of the durations. The protocol gives this
/// number to the lines of the log, which have no sum.
pub const QUEUE: u16 = 7;
/// One kind for each 4xx status: the 404 responses of each route, for example. An unknown address has no route:
/// a robot that tries thousands of them only adds one row a minute.
const CLIENT_ERRORS: RangeInclusive<u16> = 400..=499;

pub const INSERT_LABEL: &str = "INSERT OR IGNORE INTO label VALUES (?1, ?2)";

/// Every kind of sum.
pub fn kinds() -> impl Iterator<Item = u16> {
    (ALL..=QUEUE).chain(CLIENT_ERRORS)
}

/// The key of a name, with the hash that the agent uses for its own.
pub fn name_key(name: &str) -> i64 {
    key(name).cast_signed()
}

/// A scheduled command is already counted by its task, which knows its result even when the system kills it.
/// What follows a response or a job is neither one more request nor one more attempt. A line of the log only comes
/// with an error, so a sum would mean nothing.
pub fn is_counted(event: &Event) -> bool {
    !event.has(flag::COUNTED) && event.kind != Kind::Log
}

#[derive(Default)]
struct Sum<'a> {
    label: &'a str,
    calls: u64,
    errors: u64,
    est_calls: f64,
    est_errors: f64,
    est_us: f64,
    trace_id: u64,
    durations: Vec<u64>,
}

impl Sum<'_> {
    fn count(&mut self, event: &Event, failed: bool) {
        self.calls += 1;
        self.errors += u64::from(failed);
        if event.has(flag::KEPT) {
            self.trace_id = event.trace_id;
        }
    }
}

/// Kind, start and key, in the order of the table.
#[derive(Default)]
pub struct Minutes<'a>(BTreeMap<(u16, u64, i64), Sum<'a>>);

impl<'a> Minutes<'a> {
    pub fn count(&mut self, event: &'a Event) {
        if !is_counted(event) {
            return;
        }
        let start = event.start_us / 1_000_000 / MINUTE * MINUTE;
        let key = event.key.cast_signed();
        let own = self.0.entry((u8::from(event.kind).into(), start, key));
        let own = own.or_default();
        if !event.label.is_empty() {
            own.label = &event.label;
        }
        measure(own, event, event.failed());
        self.0.entry((ALL, start, 0)).or_default().calls += 1;
        if event.kind == Kind::Request && CLIENT_ERRORS.contains(&event.status) {
            // The label and the duration are those of the route.
            let refused = self.0.entry((event.status, start, key));
            refused.or_default().calls += 1;
        }
        if !event.queue.is_empty() {
            let queue = self.0.entry((QUEUE, start, name_key(&event.queue)));
            let queue = queue.or_default();
            queue.label = &event.queue;
            queue.count(event, event.failed());
            if event.waited_us > 0 {
                queue.est_calls += 1.0;
                queue.est_us += real(event.waited_us);
                queue.durations.push(event.waited_us);
            }
        }
    }

    pub fn save(&self, tx: &Transaction) -> Result<()> {
        let mut label = tx.prepare_cached(INSERT_LABEL)?;
        let mut known = tx.prepare_cached(
            "SELECT durations FROM minute WHERE kind = ?1 AND start = ?2 AND key = ?3",
        )?;
        let mut minute = tx.prepare_cached(
            "INSERT INTO minute VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT DO UPDATE SET calls = calls + excluded.calls, errors = errors + excluded.errors,
                 est_calls = est_calls + excluded.est_calls, est_errors = est_errors + excluded.est_errors,
                 est_us = est_us + excluded.est_us,
                 trace_id = iif(excluded.trace_id, excluded.trace_id, trace_id),
                 durations = excluded.durations",
        )?;
        for (&(kind, start, key), sum) in &self.0 {
            if !sum.label.is_empty() {
                label.execute(params![key, sum.label])?;
            }
            let mut durations = Sketch::default();
            let mut rows = known.query(params![kind, start, key])?;
            if let Some(row) = rows.next()? {
                durations.merge(row.get_ref(0)?.as_blob()?);
            }
            sum.durations.iter().for_each(|us| durations.add(*us));
            minute.execute(params![
                kind,
                start,
                key,
                sum.calls,
                sum.errors,
                sum.est_calls,
                sum.est_errors,
                sum.est_us,
                sum.trace_id.cast_signed(),
                durations.pack()
            ])?;
        }
        Ok(())
    }
}

/// Every entry arrives, but a detail only comes with the entries that are kept: at rate p, it counts for
/// 100/p. A query refused by the database and a task in the background have no known duration. Counted in
/// `calls` and `errors`, they are left out of the estimates and the percentiles, which they would pull to zero.
fn measure(sum: &mut Sum, event: &Event, failed: bool) {
    sum.count(event, failed);
    let refused = event.kind == Kind::Query && event.status >= FAILED;
    if refused || event.has(flag::BACKGROUND) {
        return;
    }
    let weight = if event.is_detail() {
        100.0 / f64::from(event.sample_percent)
    } else {
        1.0
    };
    sum.est_calls += weight;
    sum.est_errors += if failed { weight } else { 0.0 };
    sum.est_us += weight * f64::from(event.duration_us);
    sum.durations.push(event.duration_us.into());
}
