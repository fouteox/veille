//! The present, and the lengths of time that several modules share. In seconds.
use std::time::{SystemTime, UNIX_EPOCH};

pub const MINUTE: u64 = 60;
pub const HOUR: u64 = 60 * MINUTE;
pub const DAY: u64 = 24 * HOUR;

pub fn now() -> u64 {
    // Before 1970, the clock of the machine is wrong and no date makes sense.
    let elapsed = SystemTime::now().duration_since(UNIX_EPOCH);
    elapsed.map_or(0, |elapsed| elapsed.as_secs())
}
