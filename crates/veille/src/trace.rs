use serde::{Deserialize, Serialize};

/// What an entry shares with the jobs and commands it starts.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub(crate) struct Trace {
    pub id: u64,
    /// Share of the traces that keep their details.
    pub sample_percent: u8,
    /// Whether this trace is one of them.
    pub kept: bool,
    /// Fingerprint of the user, zero when there is none.
    pub user: u64,
}

impl Trace {
    pub fn start(sample_percent: u8) -> Self {
        Self::new(random(), sample_percent)
    }

    /// The whole trace is kept or not: its number decides, which is drawn at random.
    pub fn new(id: u64, sample_percent: u8) -> Self {
        Self {
            id,
            sample_percent,
            kept: id % 100 < sample_percent.into(),
            user: 0,
        }
    }

    /// An entry that explains a failure or a slowness is always kept.
    pub fn always_kept(self) -> Self {
        Self {
            sample_percent: 100,
            kept: true,
            ..self
        }
    }
}

/// Never zero, which means that there is none.
pub(crate) fn random() -> u64 {
    getrandom::u64().map_or(1, |number| number.max(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_share_of_the_traces_that_are_kept_is_the_one_asked_for() {
        for (percent, expected) in [(0, 0..=0), (100, 1000..=1000), (30, 200..=400)] {
            let kept = (0..1000).filter(|_| Trace::start(percent).kept).count();
            assert!(expected.contains(&kept), "{percent}: {kept}");
        }
    }

    #[test]
    fn a_trace_goes_through_a_queue_unchanged() {
        let trace = Trace {
            user: u64::MAX,
            ..Trace::start(30)
        };
        let queued = serde_json::to_string(&trace).unwrap();
        assert_eq!(serde_json::from_str::<Trace>(&queued).unwrap(), trace);
    }
}
