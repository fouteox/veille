//! The lists of the dashboard. Each query gives one JSON object for each row.
use super::{
    period::Period,
    window::{Reader, Rows, during, rows},
};
use crate::protocol::{FAILED, Kind, flag};
use anyhow::Result;
use serde::Deserialize;

const TOTALS: &str = include_str!("queries/totals.sql");
const COSTS: &str = include_str!("queries/costs.sql");

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum List {
    Routes,
    /// The routes, by 95th percentile of their duration.
    SlowRoutes,
    /// The jobs, the commands and the scheduled tasks together.
    Jobs,
    /// The queues of the jobs, with their wait.
    Queues,
    Queries,
    OutgoingRequests,
    SlowRequests,
    NPlusOne,
    Exceptions,
    Losses,
}

/// A job, a command or a task, whose runs are shown.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum RunKind {
    Job,
    Command,
    Task,
}

impl From<RunKind> for Kind {
    fn from(kind: RunKind) -> Self {
        match kind {
            RunKind::Job => Self::Job,
            RunKind::Command => Self::Command,
            RunKind::Task => Self::Task,
        }
    }
}

/// The runs to show first, when there are too many of them.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum Order {
    #[default]
    Latest,
    Errors,
    Longest,
}

impl Reader<'_> {
    pub fn list(&self, list: List, period: Period) -> Result<Rows> {
        let sums = |sql: &str, kinds: &str| {
            let sql = sql.replace("IN ($)", &format!("IN ({kinds})"));
            rows(&self.sums(period, self.closed, "*", "")?.db, &sql, [])
        };
        let totals = |kinds, by| {
            let sql = TOTALS.replace("ORDER BY $", &format!("ORDER BY {by}"));
            sums(&sql, kinds)
        };
        let entries = |sql| rows(&self.entries(period)?.db, sql, []);
        match list {
            List::Routes => totals("1", "sum(calls)"),
            List::SlowRoutes => totals("1", "sketch_percentile(durations, 0.95)"),
            List::Jobs => totals("2, 3, 6", "sum(calls)"),
            List::Queues => totals("7", "sum(calls)"),
            List::Queries => sums(COSTS, "4"),
            List::OutgoingRequests => sums(COSTS, "5"),
            List::SlowRequests => entries(include_str!("queries/slow_requests.sql")),
            List::NPlusOne => entries(include_str!("queries/n_plus_one.sql")),
            List::Exceptions => entries(include_str!("queries/exceptions.sql")),
            List::Losses => entries(include_str!("queries/losses.sql")),
        }
    }

    pub fn runs(&self, kind: RunKind, key: u64, order: Order, period: Period) -> Result<Rows> {
        let start = period.start(self.now);
        let window = self.open(start)?;
        let (only, by) = match order {
            Order::Latest => (String::new(), "start_us"),
            // The same rule as the count of the errors, made when writing.
            Order::Errors => (
                format!("AND (status >= {FAILED} OR flags & {})", flag::EXCEPTION),
                "start_us",
            ),
            // The duration of a task in the background is unknown.
            Order::Longest => (
                format!("AND NOT flags & {}", flag::BACKGROUND),
                "duration_us",
            ),
        };
        // The same rule as the totals, see `minutes::is_counted`.
        // "kind <> 1" repeats the condition of the index entry_run: SQLite does not use it otherwise.
        // Sorted and cut in each file: the index gives the last ones without reading all the others.
        let select = format!(
            "SELECT * FROM (
                 SELECT entry.*, queue, server, release
                 FROM $.entry JOIN $.source ON source.id = entry.source
                 WHERE kind <> 1 AND kind = {} AND NOT flags & {} AND key = {} AND {} {only}
                 ORDER BY {by} DESC LIMIT 100)",
            u8::from(Kind::from(kind)),
            flag::COUNTED,
            key.cast_signed(),
            during(start, self.now)
        );
        window.view("run", &select)?;
        let sql = include_str!("queries/runs.sql");
        rows(
            &window.db,
            &sql.replace("ORDER BY $", &format!("ORDER BY {by}")),
            [],
        )
    }
}
