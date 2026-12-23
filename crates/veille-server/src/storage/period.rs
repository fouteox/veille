//! The periods of the dashboard.
use crate::clock::{DAY, HOUR, MINUTE};
use schemars::JsonSchema;
use serde::Deserialize;

/// A length of time up to now, cut into steps.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, JsonSchema, PartialEq)]
#[schemars(inline)]
pub enum Period {
    #[serde(rename = "1h")]
    Hour,
    #[default]
    #[serde(rename = "24h")]
    Day,
    #[serde(rename = "7d")]
    Week,
    #[serde(rename = "30d")]
    Month,
}

impl Period {
    fn span(self) -> u64 {
        match self {
            Self::Hour => HOUR,
            Self::Day => DAY,
            Self::Week => 7 * DAY,
            Self::Month => 30 * DAY,
        }
    }

    /// 60 to 120 steps: enough to locate a change, wide enough to be read.
    /// Beyond 24 hours, a step covers whole hours, which alone are kept for 90 days.
    pub fn step(self) -> u64 {
        match self {
            Self::Hour => MINUTE,
            Self::Day => 15 * MINUTE,
            Self::Week => 2 * HOUR,
            Self::Month => 6 * HOUR,
        }
    }

    /// Start of the first step. The current step comes on top of the announced length.
    pub fn start(self, now: u64) -> u64 {
        now / self.step() * self.step() - self.span()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_period_ends_with_the_current_step() {
        let now = 1_000 * DAY + 3 * HOUR + 61;
        for (period, steps) in [
            (Period::Hour, 60),
            (Period::Day, 96),
            (Period::Week, 84),
            (Period::Month, 120),
        ] {
            let (start, step) = (period.start(now), period.step());
            assert_eq!(start % step, 0);
            assert_eq!((now - start) / step, steps);
        }
    }
}
