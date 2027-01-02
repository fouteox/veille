//! The hours, computed from the minutes and kept much longer, and the removal of what is too old.
use super::{HOURS_KEPT_DAYS, files::Files, minutes::kinds, window::union};
use crate::clock::{DAY, HOUR};
use anyhow::Result;
use rusqlite::{Connection, OptionalExtension, params};
use std::{collections::HashMap, ops::Range};

/// An hour is only computed two minutes after its end, to leave its batches some time to arrive. In seconds.
const LATE: u64 = 120;

/// Computes the finished hours and removes what is too old. Gives the end of the last computed hour.
pub fn refresh(files: &Files, now: u64, retention_days: u64) -> Result<u64> {
    // After a long stop, an expired file can hold hours that were never computed. But it goes even when their
    // computation fails: on a full disk, this alone can make room.
    let closed = files.without_damage(now, || close_hours(files, now));
    // The current day comes on top of the kept days, or else the oldest one would already be incomplete.
    let expired = |day: &u64| day + retention_days < now / DAY;
    // Only the oldest: a clock that is ahead for a moment must not erase the whole history.
    if let Some(day) = files.days()?.into_iter().find(expired) {
        files.remove(day)?;
    }
    closed
}

/// Computes the finished hours whose minutes count more events than they do.
///
/// "More" rather than "another number": an hour that has lost some of its minutes must not be written again
/// with less.
pub fn close_hours(files: &Files, now: u64) -> Result<u64> {
    let closed = now.saturating_sub(LATE) / HOUR * HOUR;
    let oldest = (now / DAY).saturating_sub(HOURS_KEPT_DAYS) * DAY;
    let mut hours: HashMap<u64, (u64, Vec<u64>)> = HashMap::new();
    for day in files.days()? {
        for (hour, found) in hours_of(files, day, oldest..closed)? {
            let (calls, days) = hours.entry(hour).or_default();
            *calls += found;
            days.push(day);
        }
    }
    let mut db = files.write_durable()?;
    {
        let mut known =
            db.prepare("SELECT calls FROM hour WHERE kind = 0 AND start = ?1 AND key = 0")?;
        for (hour, (missing, _)) in &mut hours {
            let calls = known.query_row([hour], |row| row.get::<_, u64>(0));
            *missing = missing.saturating_sub(calls.optional()?.unwrap_or(0));
        }
    }
    hours.retain(|_, (missing, _)| *missing > 0);
    for (hour, (_, days)) in hours {
        save_hour(files, &mut db, hour, &days)?;
    }
    remove_hours(&mut db, oldest)?;
    Ok(closed)
}

/// Removes the hours before this one, and the labels that only they had: together, or a stop in between would leave
/// these labels for long.
fn remove_hours(db: &mut Connection, oldest: u64) -> Result<()> {
    let tx = db.transaction()?;
    let mut removed = 0;
    for kind in kinds() {
        removed += tx.execute(
            "DELETE FROM hour WHERE kind = ?1 AND start < ?2",
            params![kind, oldest],
        )?;
    }
    // Hours leave by whole days: the labels, which are long to compare, are only read once a day. An older Veille may
    // have left some without any hour.
    let is_empty = "SELECT NOT EXISTS (SELECT 1 FROM hour)";
    if removed > 0 || tx.query_row(is_empty, [], |row| row.get(0))? {
        tx.execute(
            "DELETE FROM label WHERE key NOT IN (SELECT key FROM hour)",
            [],
        )?;
    }
    Ok(tx.commit()?)
}

/// The hours that the minutes of a day cover, with their number of events.
fn hours_of(files: &Files, day: u64, period: Range<u64>) -> Result<Vec<(u64, u64)>> {
    let db = files.read_day(day)?;
    let mut query = db.prepare(
        "SELECT start / 3600 * 3600, sum(calls) FROM minute
         WHERE kind = 0 AND start >= ?1 AND start < ?2 GROUP BY 1",
    )?;
    let hours = query.query_map([period.start, period.end], |row| {
        Ok((row.get(0)?, row.get(1)?))
    })?;
    Ok(hours.collect::<rusqlite::Result<_>>()?)
}

/// `days`: the day itself, and those when late events arrived.
fn save_hour(files: &Files, db: &mut Connection, hour: u64, days: &[u64]) -> Result<()> {
    let names = days.iter().map(|day| format!("d{day}")).collect::<Vec<_>>();
    for (day, name) in days.iter().zip(&names) {
        files.attach(db, *day, name)?;
    }
    let minutes = union(
        &names,
        "SELECT * FROM $.minute WHERE start BETWEEN ?2 AND ?2 + 3540 AND kind = ?1",
    );
    let labels = union(
        &names,
        "SELECT l.* FROM main.hour JOIN $.label AS l USING (key) WHERE kind = ?1 AND start = ?2",
    );
    let tx = db.transaction()?;
    {
        let mut sums = tx.prepare(&format!(
            "INSERT OR REPLACE INTO hour
             SELECT ?1, ?2, key, sum(calls), sum(errors), sum(est_calls), sum(est_errors), sum(est_us),
                 arg_max(trace_id, iif(trace_id, start, NULL)), merge_sketches(durations)
             FROM ({minutes}) GROUP BY key"
        ))?;
        let mut names = tx.prepare(&format!("INSERT OR IGNORE INTO main.label {labels}"))?;
        for kind in kinds() {
            sums.execute([kind.into(), hour])?;
            names.execute([kind.into(), hour])?;
        }
    }
    tx.commit()?;
    for name in names {
        db.execute_batch(&format!("DETACH {name}"))?;
    }
    Ok(())
}
