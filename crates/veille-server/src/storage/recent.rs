//! The traffic of the last two days by minute, and that of the past weeks by hour.
use super::{files::Files, window::union};
use crate::{
    clock::{DAY, HOUR, MINUTE},
    protocol::Kind,
};
use anyhow::Result;
use rusqlite::{Connection, params};

/// Finished minutes of the error rate, before the current one. In seconds.
const RATE_WINDOW: u64 = 5 * MINUTE;
/// The shortest silence that matters. In seconds.
const MIN_SILENCE: u64 = 15 * MINUTE;
/// Entries that would have arrived on a comparable day. With twenty expected, none is not a matter of chance.
const MIN_EXPECTED: f64 = 20.0;
const WEEK: u64 = 7 * DAY;

pub struct Recent {
    pub db: Connection,
    pub now: u64,
    started: u64,
    /// Start of yesterday. Nothing older is read by minute.
    pub from: u64,
}

/// A silence that is not usual.
pub struct Silence {
    pub since: u64,
    /// The entries that should have arrived.
    pub expected: f64,
}

impl Recent {
    pub fn open(files: &Files, now: u64, started: u64) -> Result<Self> {
        let yesterday = now / DAY - 1;
        let (db, names) = files.read(&[yesterday, yesterday + 1])?;
        let minutes = union(&names, "SELECT kind, start, calls, errors FROM $.minute");
        db.execute_batch(&format!("CREATE TEMP VIEW minutes AS {minutes}"))?;
        Ok(Self {
            db,
            now,
            started,
            from: yesterday * DAY,
        })
    }

    /// Start of the first minute that the error rate counts.
    pub fn rate_from(&self) -> u64 {
        self.now / MINUTE * MINUTE - RATE_WINDOW
    }

    /// Calls and errors since `rate_from`.
    pub fn outcomes(&self, kind: Kind) -> Result<(u64, u64)> {
        let outcomes = self.db.query_row(
            "SELECT coalesce(sum(calls), 0), coalesce(sum(errors), 0) FROM minutes
             WHERE kind = ?1 AND start BETWEEN ?2 AND ?3",
            params![u8::from(kind), self.rate_from(), self.now],
            |row| row.try_into(),
        )?;
        Ok(outcomes)
    }

    /// End of the last minute when an entry started, zero without any since yesterday.
    pub fn last(&self, kind: Kind) -> Result<u64> {
        let last = self.db.query_row(
            // Neither max() nor "start + 60" inside: SQLite would read every minute of the view.
            "SELECT coalesce((SELECT start FROM minutes WHERE kind = ?1 AND start <= ?2
                 ORDER BY start DESC LIMIT 1) + 60, 0)",
            params![u8::from(kind), self.now],
            |row| row.get(0),
        )?;
        Ok(last)
    }

    /// `last`: what the function of the same name gives.
    pub fn silence(&self, kind: Kind, last: u64) -> Result<Option<Silence>> {
        // Before its start, or on a full disk, Veille was the silent one.
        let since = last.max(self.started).max(self.from);
        if since + MIN_SILENCE > self.now {
            return Ok(None);
        }
        let expected = self.expected(kind, since)?;
        Ok((expected >= MIN_EXPECTED).then_some(Silence { since, expected }))
    }

    /// Entries that arrived at the same time one and two weeks earlier, the quietest of both. A single week of
    /// history is enough. Without any, nothing tells what is normal.
    fn expected(&self, kind: Kind, start: u64) -> Result<f64> {
        let mut least = None;
        for ago in [WEEK, 2 * WEEK] {
            let (from, to) = (start.saturating_sub(ago), self.now.saturating_sub(ago));
            let known = self.db.query_row(
                "SELECT EXISTS (SELECT 1 FROM hour WHERE kind = 0 AND start <= ?1)",
                [from],
                |row| row.get::<_, bool>(0),
            )?;
            if !known {
                break;
            }
            // The share of each hour that the silence covers.
            let calls = self.db.query_row(
                "SELECT coalesce(sum(calls * (min(start + ?4, ?3) - max(start, ?2)) / (?4 * 1.0)), 0.0)
                 FROM hour WHERE kind = ?1 AND start > ?2 - ?4 AND start < ?3",
                params![u8::from(kind), from, to, HOUR],
                |row| row.get::<_, f64>(0),
            )?;
            least = Some(least.map_or(calls, |least: f64| least.min(calls)));
        }
        Ok(least.unwrap_or(0.0))
    }
}
