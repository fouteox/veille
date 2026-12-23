//! The details of an entry gathered in one block, about four times shorter than rows.
use super::sketch::{push_int, read_int};
use crate::protocol::{Event, Kind};

/// The consecutive details of one entry in a batch.
pub struct Block {
    pub trace_id: u64,
    pub entry_id: u64,
    last_us: u64,
    pub bytes: Vec<u8>,
}

impl Block {
    pub fn new(event: &Event) -> Self {
        Self {
            trace_id: event.trace_id,
            entry_id: event.entry_id,
            last_us: 0,
            bytes: Vec::new(),
        }
    }

    pub fn accepts(&self, event: &Event) -> bool {
        (self.trace_id, self.entry_id) == (event.trace_id, event.entry_id)
    }

    pub fn push(&mut self, event: &Event) {
        // The gap with the previous detail: they usually follow each other.
        let gap = event.start_us.wrapping_sub(self.last_us).cast_signed();
        push_int(&mut self.bytes, gap);
        self.last_us = event.start_us;
        push_int(&mut self.bytes, event.duration_us);
        push_int(&mut self.bytes, event.status);
        // A query already sent in the entry arrives without its text.
        let named = u8::from(!event.label.is_empty());
        self.bytes.extend([event.kind.into(), event.flags, named]);
        self.bytes.extend(event.key.to_le_bytes());
    }
}

/// Each detail, and whether it arrived with its text.
pub fn read(entry_id: u64, mut bytes: &[u8]) -> impl Iterator<Item = (Event, bool)> {
    let mut start_us = 0_u64;
    std::iter::from_fn(move || {
        start_us = start_us.wrapping_add_signed(read_int(&mut bytes)?);
        let duration_us = read_int(&mut bytes)?;
        let status = read_int(&mut bytes)?;
        let (&[kind, flags, named], rest) = bytes.split_first_chunk()?;
        let (&key, rest) = rest.split_first_chunk()?;
        bytes = rest;
        let event = Event {
            entry_id,
            start_us,
            duration_us,
            status,
            kind: Kind::try_from(kind).ok()?,
            flags,
            key: u64::from_le_bytes(key),
            ..Event::default()
        };
        Some((event, named != 0))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_block_gives_back_every_detail_in_any_order() {
        let details = [(9, u32::MAX, 599), (u64::MAX, 0, 100), (5, 128, 200)]
            .into_iter()
            .enumerate()
            .map(|(n, (start_us, duration_us, status))| Event {
                trace_id: u64::MAX,
                entry_id: 7,
                start_us,
                duration_us,
                status,
                kind: Kind::Query,
                flags: 3,
                key: u64::MAX - n as u64,
                ..Event::default()
            })
            .collect::<Vec<_>>();
        let mut block = Block::new(&details[0]);
        for (n, detail) in details.iter().enumerate() {
            assert!(block.accepts(detail));
            let label = "x".repeat(n);
            block.push(&Event {
                label,
                ..detail.clone()
            });
        }
        let found = read(7, &block.bytes).map(|(event, named)| {
            let trace_id = u64::MAX;
            (Event { trace_id, ..event }, named)
        });
        let named = [false, true, true];
        assert!(found.eq(details.into_iter().zip(named)));
        // A cut block gives its complete details.
        let cut = &block.bytes[..block.bytes.len() - 1];
        assert_eq!(read(7, cut).count(), 2);
        let other = Event {
            trace_id: u64::MAX,
            entry_id: 8,
            ..Event::default()
        };
        assert!(!block.accepts(&other));
    }
}
