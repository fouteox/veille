//! What the lamp of the dashboard shows: the current traffic, compared with what this site usually gets.
use super::{recent::Recent, window::Reader};
use crate::{
    clock::{DAY, HOUR, MINUTE},
    protocol::Kind,
};
use anyhow::Result;
use rusqlite::{Connection, params};
use serde::Serialize;
use std::collections::BTreeMap;

const REQUESTS: u8 = Kind::Request as u8;
/// In requests per hour. Without this floor, three visits would light up an almost empty site.
const LEAST_PEAK: u64 = 50;
/// Requests that the window must hold at the peak hour, so that chance does not weigh in it.
const ENOUGH: u64 = 50;
/// Minutes during which the lamp keeps its brightness: it does not blink around a threshold.
const HELD: usize = 15;
/// In minutes. The current traffic is also compared with that of the hour before.
const BEFORE: usize = 60;
/// In minutes. On the first day, the peak hour may not have come yet.
const YOUNG: u64 = DAY / MINUTE;
/// Tenths of the peak hour where "usual", "high" and "exceptional" start.
const LEVELS: [u64; 3] = [3, 15, 30];

#[derive(Debug, Serialize)]
pub struct Traffic {
    /// The identifiers of the issues to handle. The screen recognizes the new ones.
    pub todo: Vec<u64>,
    /// From 0, quiet, to 3, exceptional. Empty before two finished minutes.
    pub level: Option<usize>,
    /// The highest rate of the last `window_minutes`.
    pub requests_per_hour: u64,
    pub window_minutes: usize,
    /// Finished minutes since the first received request.
    pub known_minutes: u64,
    /// Requests of the busiest hour of a usual day. Empty without any history.
    pub peak: Option<u64>,
    /// Start of a silence that is not usual.
    pub silent_since: Option<String>,
}

impl Reader<'_> {
    pub fn traffic(&self) -> Result<Traffic> {
        let recent = Recent::open(self.files, self.now, self.started)?;
        let silence = recent.silence(Kind::Request, recent.last(Kind::Request)?)?;
        let first = first_request(&recent)?;
        let known = (self.now / MINUTE).saturating_sub(first / MINUTE);
        let mut days = busiest_hours(&recent, first)?;
        let counts = last_minutes(&recent, known)?;

        let (_, lately) = split(&counts, BEFORE);
        let busiest = usual(&days).unwrap_or(0).max(hourly(lately));
        let window = window(busiest);
        let (earlier, latest) = split(&counts, window + HELD);
        let (_, before) = split(earlier, BEFORE);
        if before.len() >= window {
            let today = days.entry(0).or_default();
            *today = hourly(before).max(*today);
        }
        let rate = held(latest, window);
        let peak = usual(&days);
        Ok(Traffic {
            todo: issues_to_handle(&recent.db)?,
            level: (known > 1).then(|| level(rate, peak.unwrap_or(rate), known)),
            requests_per_hour: rate,
            window_minutes: latest.len(),
            known_minutes: known,
            peak: peak.map(|peak| peak.max(LEAST_PEAK)),
            silent_since: silence
                .map(|silence| date(&recent.db, silence.since))
                .transpose()?,
        })
    }
}

fn date(db: &Connection, at: u64) -> Result<String> {
    let format = "SELECT strftime('%FT%TZ', ?1, 'unixepoch')";
    Ok(db.query_row(format, [at], |row| row.get(0))?)
}

fn issues_to_handle(db: &Connection) -> Result<Vec<u64>> {
    let mut todo = db.prepare("SELECT id FROM issue WHERE raised_us > 0 AND state = 0")?;
    let todo = todo.query_map([], |row| row.get(0))?;
    Ok(todo.collect::<rusqlite::Result<_>>()?)
}

/// The minute of the first received request, or its hour when it is older than yesterday.
fn first_request(recent: &Recent) -> Result<u64> {
    let first = recent.db.query_row(
        "SELECT coalesce(
             (SELECT start FROM hour WHERE kind = ?1 AND start < ?2 ORDER BY start LIMIT 1),
             (SELECT start FROM minutes WHERE kind = ?1 ORDER BY start LIMIT 1), ?3)",
        params![REQUESTS, recent.from, recent.now],
        |row| row.get(0),
    )?;
    Ok(first)
}

/// The busiest hour of each of the last fourteen days, from the most recent. The first hour of Veille is
/// incomplete, and the last minutes are those to judge.
fn busiest_hours(recent: &Recent, first: u64) -> Result<BTreeMap<u64, u64>> {
    let end = (recent.now / MINUTE * MINUTE).saturating_sub(HOUR + 15 * MINUTE);
    let last = (end / HOUR * HOUR).saturating_sub(HOUR);
    let after = (first / HOUR * HOUR).max(last.saturating_sub(14 * DAY));
    let mut query = recent.db.prepare(
        "SELECT (?3 - start) / 86400 AS day, max(calls) FROM (
             SELECT start, sum(calls) AS calls FROM hour
             WHERE kind = ?1 AND start > ?2 AND start <= ?3 GROUP BY start
         ) GROUP BY day",
    )?;
    let days = query.query_map(params![REQUESTS, after, last], |row| row.try_into())?;
    Ok(days.collect::<rusqlite::Result<_>>()?)
}

/// One day out of four at most exceeds this peak hour. A few unusual days do not move it, and a lasting rise
/// becomes usual in four days.
fn usual(days: &BTreeMap<u64, u64>) -> Option<u64> {
    let days = days.values().copied().filter(|most| *most > 0);
    let mut days = days.collect::<Vec<_>>();
    days.sort_unstable_by(|a, b| b.cmp(a));
    days.get(days.len() / 4).copied()
}

/// Minutes over which to measure the rate: the quieter the site, the more it takes.
fn window(peak: u64) -> usize {
    let enough = |minutes: &usize| peak * u64::try_from(*minutes).unwrap_or(0) / 60 >= ENOUGH;
    [5, 15].into_iter().find(enough).unwrap_or(60)
}

/// Requests of each of the last finished minutes, oldest first.
fn last_minutes(recent: &Recent, known: u64) -> Result<Vec<u64>> {
    let end = recent.now / MINUTE;
    let mut query = recent
        .db
        .prepare("SELECT coalesce(sum(calls), 0) FROM minutes WHERE kind = ?1 AND start = ?2")?;
    // Enough to fill the longest window and the hour before it.
    let counts = (end - known.min(135)..end)
        .map(|minute| query.query_row(params![REQUESTS, minute * MINUTE], |row| row.get(0)));
    Ok(counts.collect::<rusqlite::Result<_>>()?)
}

/// The last minutes, after those before.
fn split(counts: &[u64], last: usize) -> (&[u64], &[u64]) {
    counts.split_at(counts.len().saturating_sub(last))
}

fn hourly(counts: &[u64]) -> u64 {
    let minutes = u64::try_from(counts.len()).unwrap_or(u64::MAX);
    counts.iter().sum::<u64>() * 60 / minutes.max(1)
}

/// The highest rate per hour held for two minutes in a row. A single busy minute does not count.
fn held(counts: &[u64], window: usize) -> u64 {
    let window = window.min(counts.len().saturating_sub(1)).max(1);
    let rates = counts.windows(window).map(hourly).collect::<Vec<_>>();
    let held = rates.windows(2).filter_map(|pair| pair.iter().min());
    held.max().copied().unwrap_or(0)
}

/// On the first day, each level asks for more: twice as much at the first minute, then less and less.
fn level(rate: u64, peak: u64, known: u64) -> usize {
    let doubt = 2 * YOUNG - known.min(YOUNG);
    let peak = peak.max(LEAST_PEAK) * doubt;
    let reached = |tenths: &&u64| rate * 10 * YOUNG >= peak * **tenths;
    LEVELS.iter().filter(reached).count()
}
