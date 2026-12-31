//! The present, and the lengths of time that several modules share. In seconds.
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const MINUTE: u64 = 60;
pub const HOUR: u64 = 60 * MINUTE;
pub const DAY: u64 = 24 * HOUR;

pub fn now() -> u64 {
    since_epoch().as_secs()
}

/// In microseconds, as the entries.
pub fn now_us() -> u64 {
    since_epoch().as_micros().try_into().unwrap_or(u64::MAX)
}

fn since_epoch() -> Duration {
    // Before 1970, the clock of the machine is wrong and no date makes sense.
    let elapsed = SystemTime::now().duration_since(UNIX_EPOCH);
    elapsed.unwrap_or_default()
}
