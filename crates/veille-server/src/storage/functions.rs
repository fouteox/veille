//! The SQL functions that the queries add to those of SQLite.
use super::{details, minutes::QUEUE, sketch::Sketch};
use crate::protocol::Kind;
use rusqlite::{
    Connection, Result,
    functions::{Aggregate, Context, FunctionFlags},
};
use serde_json::json;

/// `merge_sketches(sketch)`: the sum of several sketches.
struct MergeSketches;
/// `sketch_percentile(sketch, share)`, null without any duration.
struct SketchPercentile;
/// `arg_max(value, rank)`: the value of the highest rank that is not null.
struct ArgMax;
/// `last_five(instant)`: the five highest instants, the highest first, in JSON.
struct LastFive;
/// `worst_request(block)`: the outgoing request with the highest status, the last one if there are several, as
/// `[status, key]`. Null when none failed.
struct WorstRequest;

impl Aggregate<Sketch, Vec<u8>> for MergeSketches {
    fn init(&self, _: &mut Context<'_>) -> Result<Sketch> {
        Ok(Sketch::default())
    }
    fn step(&self, row: &mut Context<'_>, sum: &mut Sketch) -> Result<()> {
        sum.merge(row.get_raw(0).as_blob()?);
        Ok(())
    }
    fn finalize(&self, _: &mut Context<'_>, sum: Option<Sketch>) -> Result<Vec<u8>> {
        Ok(sum.unwrap_or_default().pack())
    }
}

impl Aggregate<(Sketch, f64), Option<f64>> for SketchPercentile {
    fn init(&self, _: &mut Context<'_>) -> Result<(Sketch, f64)> {
        Ok(Default::default())
    }
    fn step(&self, row: &mut Context<'_>, (sum, share): &mut (Sketch, f64)) -> Result<()> {
        sum.merge(row.get_raw(0).as_blob_or_null()?.unwrap_or_default());
        *share = row.get(1)?;
        Ok(())
    }
    fn finalize(&self, _: &mut Context<'_>, found: Option<(Sketch, f64)>) -> Result<Option<f64>> {
        Ok(found.and_then(|(sum, share)| sum.percentile(share)))
    }
}

impl Aggregate<Vec<i64>, String> for LastFive {
    fn init(&self, _: &mut Context<'_>) -> Result<Vec<i64>> {
        Ok(Vec::new())
    }
    fn step(&self, row: &mut Context<'_>, last: &mut Vec<i64>) -> Result<()> {
        let instant = row.get(0)?;
        let place = last.partition_point(|known| *known >= instant);
        if place < 5 {
            last.insert(place, instant);
            last.truncate(5);
        }
        Ok(())
    }
    fn finalize(&self, _: &mut Context<'_>, last: Option<Vec<i64>>) -> Result<String> {
        Ok(json!(last.unwrap_or_default()).to_string())
    }
}

impl Aggregate<Option<(i64, i64)>, i64> for ArgMax {
    fn init(&self, _: &mut Context<'_>) -> Result<Option<(i64, i64)>> {
        Ok(None)
    }
    fn step(&self, row: &mut Context<'_>, best: &mut Option<(i64, i64)>) -> Result<()> {
        if let Some(rank) = row.get::<Option<i64>>(1)?
            && best.is_none_or(|(known, _)| rank > known)
        {
            *best = Some((rank, row.get(0)?));
        }
        Ok(())
    }
    fn finalize(&self, _: &mut Context<'_>, best: Option<Option<(i64, i64)>>) -> Result<i64> {
        Ok(best.flatten().map_or(0, |(_, value)| value))
    }
}

impl Aggregate<(u16, u64), Option<String>> for WorstRequest {
    fn init(&self, _: &mut Context<'_>) -> Result<(u16, u64)> {
        // Below 400, a request succeeded.
        Ok((400, 0))
    }
    fn step(&self, row: &mut Context<'_>, worst: &mut (u16, u64)) -> Result<()> {
        for (event, _) in details::read(0, row.get_raw(0).as_blob()?) {
            if event.kind == Kind::Http && event.status >= worst.0 {
                *worst = (event.status, event.key);
            }
        }
        Ok(())
    }
    fn finalize(&self, _: &mut Context<'_>, worst: Option<(u16, u64)>) -> Result<Option<String>> {
        let found = worst.filter(|(_, key)| *key != 0);
        Ok(found.map(|(status, key)| format!("[{status},{}]", key.cast_signed())))
    }
}

/// `kind_name(kind)`, null for a kind that is not an event.
fn kind_name(kind: u16) -> Option<&'static str> {
    if kind == QUEUE {
        return Some("queue");
    }
    let kind = Kind::try_from(u8::try_from(kind).ok()?).ok()?;
    Some(kind.name())
}

/// `issue_type(type)`: the name of the column `type` of the issues.
const fn issue_type(number: u8) -> Option<&'static str> {
    Some(match number {
        1 => "exception",
        2 => "failure",
        3 => "slow_request",
        4 => "n_plus_one",
        5 => "missed_task",
        _ => return None,
    })
}

pub fn register(db: &Connection) -> Result<()> {
    let pure = FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC;
    db.create_aggregate_function("merge_sketches", 1, pure, MergeSketches)?;
    db.create_aggregate_function("sketch_percentile", 2, pure, SketchPercentile)?;
    db.create_aggregate_function("arg_max", 2, pure, ArgMax)?;
    db.create_aggregate_function("last_five", 1, pure, LastFive)?;
    db.create_aggregate_function("worst_request", 1, pure, WorstRequest)?;
    db.create_scalar_function("kind_name", 1, pure, |row| Ok(kind_name(row.get(0)?)))?;
    db.create_scalar_function("issue_type", 1, pure, |row| Ok(issue_type(row.get(0)?)))
}
