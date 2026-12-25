//! The curves of the dashboard.
use super::{period::Period, window::Reader};
use crate::clock::HOUR;
use anyhow::Result;
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum Curve {
    Routes,
    Jobs,
    RunsJob,
    RunsCommand,
    RunsTask,
    Queries,
    OutgoingRequests,
    SlowRequests,
    NPlusOne,
    Exceptions,
    /// The occurrences of one issue.
    Issues,
}

enum Source {
    /// The sums of these kinds, kept for 90 days.
    Sums(&'static str),
    /// This view of the entries, as long as their days are kept.
    Entries(&'static str),
}

impl Curve {
    fn source(self) -> Source {
        match self {
            Self::Routes => Source::Sums("1"),
            Self::Jobs => Source::Sums("2, 3, 6"),
            Self::RunsJob => Source::Sums("2"),
            Self::RunsCommand => Source::Sums("3"),
            Self::RunsTask => Source::Sums("6"),
            Self::Queries => Source::Sums("4"),
            Self::OutgoingRequests => Source::Sums("5"),
            Self::SlowRequests => Source::Entries("slow_request"),
            Self::NPlusOne => Source::Entries("repeated_query"),
            Self::Exceptions => Source::Entries("exception"),
            Self::Issues => Source::Entries("occurrence"),
        }
    }

    /// Only the sums and the occurrences of an issue are sorted by key. A job and a task can share a key, so it
    /// goes with one kind.
    pub fn accepts(self, key: Option<u64>) -> bool {
        match self {
            Self::Routes | Self::Queries | Self::OutgoingRequests => true,
            Self::RunsJob | Self::RunsCommand | Self::RunsTask | Self::Issues => key.is_some(),
            Self::Jobs | Self::SlowRequests | Self::NPlusOne | Self::Exceptions => key.is_none(),
        }
    }
}

/// Dates and lengths in seconds.
#[derive(Debug, Serialize)]
pub struct Chart {
    /// The name of the only requested route, query or job.
    label: Option<String>,
    start: u64,
    step: u64,
    now: u64,
    /// Nothing is kept before this date, which does not mean that nothing happened.
    retained_since: u64,
    /// The same limit for the events and the losses, kept less time than the hours.
    events_since: u64,
    points: Vec<Point>,
}

/// Start of the step, value, errors and 95th percentile. A step without anything has no point.
#[derive(Debug, Serialize)]
struct Point(u64, u64, u64, Option<u64>);

impl Reader<'_> {
    pub fn chart(&self, curve: Curve, key: Option<u64>, period: Period) -> Result<Chart> {
        let (oldest, events_since) = self.beginnings()?;
        let mut retained_since = events_since;
        let mut label = None;
        let (window, source) = match curve.source() {
            Source::Sums(kinds) => {
                // A step shorter than an hour is read in the minutes: the hour would fall into its first step.
                let closed = if period.step() < HOUR { 0 } else { self.closed };
                retained_since = oldest;
                let (value, errors, durations, group) = match (curve, key) {
                    // The 95th percentile of all queries or all hosts means nothing, and triples the read. Each table
                    // is sorted by kind and start: added up there, its many rows need no other sort.
                    (Curve::Queries | Curve::OutgoingRequests, None) => {
                        ("sum(est_us)", "0", "NULL", "GROUP BY kind, start")
                    }
                    (Curve::Queries | Curve::OutgoingRequests, _) => {
                        ("est_us", "0", "durations", "")
                    }
                    _ => ("calls", "errors", "durations", ""),
                };
                let key = key.map(u64::cast_signed);
                let only = key.map_or_else(String::new, |key| format!("AND key = {key}"));
                let window = self.sums(
                    period,
                    closed,
                    &format!(
                        "start AS at, {value} AS value, {errors} AS errors, {durations} AS durations"
                    ),
                    &format!("AND kind IN ({kinds}) {only} {group}"),
                )?;
                if let Some(key) = key {
                    let name = "SELECT text FROM label WHERE key = ?1 LIMIT 1";
                    let name = window.db.query_row(name, [key], |row| row.get(0));
                    label = name.optional()?;
                }
                (window, "recent".to_owned())
            }
            Source::Entries(view) => {
                let window = match key {
                    Some(issue) => self.occurrences(issue, period)?,
                    None => self.entries(period)?,
                };
                let source = format!(
                    "(SELECT start_us / 1000000 AS at, 1 AS value, 0 AS errors, NULL AS durations FROM {view})"
                );
                (window, source)
            }
        };
        let (start, step) = (period.start(self.now), period.step());
        let mut query = window.db.prepare(&format!(
            "SELECT at / {step} * {step}, CAST(round(sum(value)) AS INTEGER), sum(errors),
                 CAST(round(sketch_percentile(durations, 0.95)) AS INTEGER)
             FROM {source} GROUP BY 1 ORDER BY 1"
        ))?;
        let points = query.query_map([], |row| {
            Ok(Point(row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        })?;
        Ok(Chart {
            label,
            start,
            step,
            now: self.now,
            retained_since: retained_since.max(start),
            events_since: events_since.max(start),
            points: points.collect::<rusqlite::Result<_>>()?,
        })
    }
}
