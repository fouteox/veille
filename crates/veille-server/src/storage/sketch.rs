//! `DDSketch` at 1 %: each duration falls into a slot, and a percentile is wrong by 1 % at most.
//! Sketches add up, so an hour or a day is computed from its minutes.
//!
//! The published crates store the settings and the totals of each sketch, for about 50 bytes. Here, one duration
//! takes 3 bytes, and ten of them 20.
use integer_encoding::VarInt;
use std::{collections::BTreeMap, sync::LazyLock};

const GAMMA: f64 = 1.01 / 0.99;
static WIDTH: LazyLock<f64> = LazyLock::new(|| GAMMA.ln());

/// Number of durations in each slot. Slot 0 counts the zero durations.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sketch(BTreeMap<u32, u64>);

pub fn push_int(out: &mut Vec<u8>, value: impl VarInt) {
    // The longest one takes ten bytes.
    let mut bytes = [0; 10];
    let size = value.encode_var(&mut bytes);
    out.extend_from_slice(bytes.get(..size).unwrap_or_default());
}

/// Nothing when the bytes are cut.
pub fn read_int<T: VarInt>(bytes: &mut &[u8]) -> Option<T> {
    let (value, size) = T::decode_var(bytes)?;
    *bytes = bytes.get(size..)?;
    Some(value)
}

#[expect(
    clippy::cast_precision_loss,
    reason = "exact up to 2^53, that is 285 years in microseconds"
)]
pub fn real(n: u64) -> f64 {
    n as f64
}

impl Sketch {
    pub fn add(&mut self, duration_us: u64) {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "the logarithm of a positive integer stays between 0 and 45"
        )]
        let slot = match duration_us {
            0 => 0,
            us => (real(us).ln() / *WIDTH).ceil() as u32 + 1,
        };
        *self.0.entry(slot).or_default() += 1;
    }

    /// Gap with the previous slot, then count: usually two bytes for each slot.
    pub fn pack(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(2 * self.0.len());
        let mut last = 0;
        for (&slot, &count) in &self.0 {
            push_int(&mut out, slot - last);
            push_int(&mut out, count);
            last = slot;
        }
        out
    }

    pub fn merge(&mut self, mut packed: &[u8]) {
        let mut slot = 0_u32;
        while let Some(gap) = read_int::<u32>(&mut packed)
            && let Some(count) = read_int::<u64>(&mut packed)
        {
            slot = slot.saturating_add(gap);
            *self.0.entry(slot).or_default() += count;
        }
    }

    /// The smallest duration that this share of the durations does not exceed. With few of them, the 95th
    /// percentile is the longest one.
    pub fn percentile(&self, share: f64) -> Option<f64> {
        let rank = share * real(self.0.values().sum());
        let mut seen = 0;
        let (&slot, _) = self.0.iter().find(|&(_, count)| {
            seen += count;
            real(seen) >= rank
        })?;
        // The middle of the slot, in terms of relative error.
        let middle = |slot: u32| 2.0 * (f64::from(slot - 1) * *WIDTH).exp() / (1.0 + GAMMA);
        Some(if slot == 0 { 0.0 } else { middle(slot) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_p95_of_a_few_durations_is_the_longest() {
        let mut sketch = Sketch::default();
        assert_eq!(sketch.percentile(0.95), None);
        for us in [72, 80, 3910] {
            sketch.add(us);
        }
        let [median, p95] = [0.5, 0.95].map(|share| sketch.percentile(share).unwrap());
        assert!((median - 80.0).abs() < 1.0 && (p95 - 3910.0).abs() < 40.0);
    }

    #[test]
    fn percentiles_stay_within_one_percent_after_packing_and_merging() {
        // From 1 µs to more than an hour, in three sketches.
        let mut all = (0..3000_u64)
            .scan(1_000_000_u64, |us, n| {
                *us += *us / 140;
                Some(*us / 1_000_000 + n % 7)
            })
            .collect::<Vec<_>>();
        let mut sum = Sketch::default();
        for part in all.chunks(1000) {
            let mut sketch = Sketch::default();
            for us in part {
                sketch.add(*us);
            }
            sum.merge(&sketch.pack());
        }
        all.sort_unstable();
        // Ranks from 0 to 2999: the last of the 3000 × share first durations.
        for (share, rank) in [
            (0.0, 0),
            (0.5, 1499),
            (0.95, 2849),
            (0.99, 2969),
            (1.0, 2999),
        ] {
            let exact = f64::from(u32::try_from(all[rank]).unwrap());
            let found = sum.percentile(share).unwrap();
            assert!(
                (found - exact).abs() <= exact * 0.0101,
                "{share} {found} {exact}"
            );
        }
    }

    #[test]
    fn absent_zero_and_extreme_durations() {
        assert_eq!(Sketch::default().percentile(0.5), None);
        let mut sketch = Sketch::default();
        sketch.add(0);
        assert_eq!(sketch.percentile(0.99), Some(0.0));
        sketch.add(u32::MAX.into());
        let highest = sketch.percentile(1.0).unwrap();
        assert!((highest / f64::from(u32::MAX) - 1.0).abs() < 0.0101);
        // Cut bytes keep their complete slots.
        let packed = sketch.pack();
        let mut cut = Sketch::default();
        cut.merge(&packed[..packed.len() - 1]);
        assert_eq!(cut.percentile(1.0), Some(0.0));
    }
}
