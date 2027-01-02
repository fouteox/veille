//! The durable file and those of the days of a period, gathered behind views.
use super::{files::Files, period::Period};
use crate::clock::{DAY, HOUR};
use anyhow::Result;
use rusqlite::{Connection, Params};
use serde_json::value::RawValue;
use std::time::{Duration, Instant};

/// A hundred rows with the longest texts of the protocol fit, or thousands of ordinary issues. The next ones are left
/// out: they would only slow the browser down. In bytes.
const MAX_ANSWER: usize = 4 << 20;

/// Rows that SQLite already wrote in JSON.
pub type Rows = Vec<Box<RawValue>>;

/// What every read needs to know.
pub struct Reader<'a> {
    pub files: &'a Files,
    pub now: u64,
    /// End of the last computed hour.
    pub closed: u64,
    /// Start of Veille, or the end of a full disk.
    pub started: u64,
    pub retention_days: u64,
    /// For each open connection.
    pub time_limit: Duration,
}

/// The same selection in each open file, which `$` stands for.
pub fn union(names: &[String], select: &str) -> String {
    let parts = names.iter().map(|name| select.replace('$', name));
    parts.collect::<Vec<_>>().join(" UNION ALL ")
}

pub fn during(start: u64, now: u64) -> String {
    format!("start_us BETWEEN {start}000000 AND {now}999999")
}

pub fn rows(db: &Connection, sql: &str, params: impl Params) -> Result<Rows> {
    Ok(first_rows(db, sql, params)?.0)
}

/// The rows that fit in an answer, and whether others were left out.
pub fn first_rows(db: &Connection, sql: &str, params: impl Params) -> Result<(Rows, bool)> {
    let mut found = Rows::new();
    let mut size = 0;
    let mut query = db.prepare(sql)?;
    let mut rows = query.query(params)?;
    while let Some(row) = rows.next()? {
        let json: String = row.get(0)?;
        size += json.len();
        // The most important rows come first. Without them, nobody could resolve the huge ones.
        if size > MAX_ANSWER {
            return Ok((found, true));
        }
        found.push(RawValue::from_string(json)?);
    }
    Ok((found, false))
}

pub struct Window {
    pub db: Connection,
    names: Vec<String>,
}

impl Window {
    pub fn view(&self, name: &str, select: &str) -> Result<()> {
        self.view_with(name, select, "")
    }

    /// A view that gathers the same selection of each file, and `more`.
    fn view_with(&self, name: &str, select: &str, more: &str) -> Result<()> {
        let all = union(&self.names, select);
        let sql = format!("CREATE TEMP VIEW {name} AS {all} {more}");
        Ok(self.db.execute_batch(&sql)?)
    }
}

impl Reader<'_> {
    /// Gives up a read that takes too long.
    pub fn limit_time(&self, db: &mut Connection) -> Result<()> {
        let end = Instant::now() + self.time_limit;
        db.progress_handler(10_000, Some(move || Instant::now() > end))?;
        Ok(())
    }

    /// Opens the days from `start` to now.
    pub fn open(&self, start: u64) -> Result<Window> {
        let days = (start / DAY..=self.now / DAY).collect::<Vec<_>>();
        let (mut db, names) = self.files.read(&days)?;
        self.limit_time(&mut db)?;
        let window = Window { db, names };
        window.view("label", "SELECT * FROM $.label")?;
        Ok(window)
    }

    /// The entries and the losses of a period, as long as their days are kept.
    pub fn entries(&self, period: Period) -> Result<Window> {
        let start = period.start(self.now);
        let window = self.open(start)?;
        window.view("loss", &format!("SELECT * FROM $.loss WHERE at >= {start}"))?;
        for name in ["slow_request", "repeated_query", "exception"] {
            let during = during(start, self.now);
            window.view(name, &format!("SELECT * FROM $.{name} WHERE {during}"))?;
        }
        Ok(window)
    }

    /// The occurrences of a single issue, as `occurrence`.
    pub fn occurrences(&self, issue: u64, period: Period) -> Result<Window> {
        let start = period.start(self.now);
        let window = self.open(start)?;
        // An occurrence without an exception has no message. The type comes first: without it, SQLite reads the slow
        // requests and the repeated queries of each day for an error, and the reverse.
        let select = format!(
            "SELECT symptom.*, queue, server, release,
                 coalesce((SELECT message FROM $.failure WHERE failure.id = symptom.failure), '') AS message
             FROM main.issue JOIN $.symptom AS symptom
                 USING (type, entry_kind, entry_key, query_key, class, location)
             JOIN $.source ON source.id = symptom.source
             WHERE issue.id = {issue} AND symptom.type = (SELECT type FROM main.issue WHERE id = {issue})
                 AND symptom.{}",
            during(start, self.now)
        );
        window.view("occurrence", &select)?;
        Ok(window)
    }

    /// These columns of the sums of a period, as `recent`. A finished hour saves reading 60 minutes.
    /// `closed`: end of the last hour to use. `rest`: the end of the selection, made in each table.
    pub fn sums(&self, period: Period, closed: u64, columns: &str, rest: &str) -> Result<Window> {
        let now = self.now;
        let start = period.start(now);
        let first = start.next_multiple_of(HOUR);
        let closed = closed.max(first);
        // A period that starts with an hour only needs the minutes that are not gathered yet.
        let minutes = if start < first { start } else { closed };
        let window = self.open(minutes)?;
        // The trace of an hour may have expired before it.
        let kept = self.oldest_day()?;
        window.view_with(
            "recent",
            &format!(
                "SELECT {columns} FROM $.minute WHERE start >= {start} AND start < {first} {rest} UNION ALL
                 SELECT {columns} FROM $.minute WHERE start >= {closed} AND start <= {now} {rest}"
            ),
            &format!(
                "UNION ALL SELECT {columns} FROM (
                     SELECT kind, start, key, calls, errors, est_calls, est_errors, est_us,
                         iif(start >= {kept}, trace_id, 0) AS trace_id, durations
                     FROM main.hour
                 ) WHERE start >= {first} AND start < {closed} {rest}"
            ),
        )?;
        Ok(window)
    }

    /// Start of the oldest day whose events are still kept.
    fn oldest_day(&self) -> Result<u64> {
        let days = self.files.days()?;
        Ok(days.first().map_or(self.now, |day| day * DAY))
    }

    /// Where the sums start, then the events. An installation starts at its first minute. Later, the events go
    /// back to the oldest kept day, whether it began quietly or not.
    pub fn beginnings(&self) -> Result<(u64, u64)> {
        let day_start = self.oldest_day()?;
        let first = |db: Connection, table: &str| {
            let sql = format!("SELECT min(start) FROM {table} WHERE kind = 0");
            let first = db.query_row(&sql, [], |row| row.get::<_, Option<u64>>(0))?;
            anyhow::Ok(first.unwrap_or(day_start))
        };
        let hour = first(self.files.read_durable()?, "hour")?;
        let day = day_start / DAY;
        // An application that has been silent for long only has its hours left.
        if hour < day_start || !self.files.has(day) {
            return Ok((hour, day_start));
        }
        // A job received that day may have started the day before.
        let minute = first(self.files.read_day(day)?, "minute")?.max(day_start);
        Ok((minute, minute))
    }
}
