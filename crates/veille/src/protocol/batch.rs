//! A batch of frames, from a relay to the server.
use super::{
    Event, Frame, Loss, Losses, MAX_EVENTS, MAX_LOSSES, MAX_PLAIN, Schedule,
    event::{Frames, is_finished, parse_frame},
};
use rmp::{
    decode::{read_array_len, read_int},
    encode::{write_array_len, write_uint},
};
use serde::Deserialize;
use zstd::bulk;

const VERSION: u8 = 1;
// Version, sender, sequence number and losses, each integer in its longest form.
const ENVELOPE: usize = 32 + 12 * MAX_LOSSES;
/// Below, compression saves nothing.
const MIN_COMPRESSED: usize = 128;

#[derive(Debug, PartialEq, Eq)]
pub enum Push {
    Added,
    Full,
    Invalid,
}

/// Frames that are already encoded, end to end. The envelope is added when the batch leaves.
#[derive(Default)]
pub struct Batch {
    data: Vec<u8>,
    count: u16,
}

#[derive(Clone)]
pub struct Wire {
    pub body: Vec<u8>,
    pub zstd: bool,
}

impl Batch {
    fn fits(&self, count: u16, bytes: usize) -> bool {
        usize::from(self.count + count) <= MAX_EVENTS
            && self.data.len() + bytes <= MAX_PLAIN - ENVELOPE
    }

    /// Changes neither batch when there is not enough room.
    pub fn append_if_fits(&mut self, other: &Self) -> bool {
        let fits = self.fits(other.count, other.data.len());
        if fits {
            self.data.extend_from_slice(&other.data);
            self.count += other.count;
        }
        fits
    }

    pub fn bytes(&self) -> usize {
        self.data.len()
    }

    pub fn event_count(&self) -> u16 {
        self.count
    }

    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    pub fn push(&mut self, data: &[u8]) -> Push {
        if parse_frame(data).is_none() {
            return Push::Invalid;
        }
        if !self.fits(1, data.len()) {
            return Push::Full;
        }
        self.data.extend_from_slice(data);
        self.count += 1;
        Push::Added
    }

    /// `[version, sender, sequence, losses, events]`.
    pub fn into_wire(
        self,
        sender: u64,
        sequence: u64,
        losses: &[(Loss, u64)],
    ) -> anyhow::Result<Wire> {
        let mut plain = Vec::with_capacity(ENVELOPE + self.data.len());
        write_array_len(&mut plain, 5)?;
        for value in [VERSION.into(), sender, sequence] {
            write_uint(&mut plain, value)?;
        }
        write_array_len(&mut plain, losses.len().try_into()?)?;
        for (loss, events) in losses {
            write_array_len(&mut plain, 2)?;
            write_uint(&mut plain, *loss as u64)?;
            write_uint(&mut plain, *events)?;
        }
        write_array_len(&mut plain, self.count.into())?;
        plain.extend_from_slice(&self.data);
        if plain.len() >= MIN_COMPRESSED {
            let body = bulk::compress(&plain, 1)?;
            if body.len() < plain.len() {
                return Ok(Wire { body, zstd: true });
            }
        }
        Ok(Wire {
            body: plain,
            zstd: false,
        })
    }
}

/// A batch as the server admits it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Envelope {
    pub sender: u64,
    pub sequence: u64,
    pub losses: Losses,
    pub events: Vec<Event>,
    /// The runs of the scheduler, which also count as events.
    pub schedules: Vec<Schedule>,
}

impl Envelope {
    pub fn push(&mut self, frame: Frame) {
        match frame {
            Frame::Event(event) => self.events.push(*event),
            Frame::Schedule(schedule) => self.schedules.push(schedule),
        }
    }

    pub fn event_count(&self) -> usize {
        self.events.len() + self.schedules.len()
    }
}

fn decompress(wire: &[u8]) -> Option<Vec<u8>> {
    // One frame, and nothing after it.
    let size = zstd::zstd_safe::find_frame_compressed_size(wire).ok()?;
    if size != wire.len() {
        return None;
    }
    bulk::decompress(wire, MAX_PLAIN).ok()
}

pub fn decode_wire(wire: &[u8], zstd: bool) -> Option<Envelope> {
    if zstd {
        read_envelope(&decompress(wire)?)
    } else {
        read_envelope(wire)
    }
}

fn read_envelope(mut input: &[u8]) -> Option<Envelope> {
    let input = &mut input;
    if read_array_len(input).ok()? != 5 || read_int::<u8, _>(input).ok()? != VERSION {
        return None;
    }
    let mut envelope = Envelope {
        sender: read_int(input).ok().filter(|id| *id != 0)?,
        sequence: read_int(input).ok().filter(|number| *number != 0)?,
        losses: read_losses(input)?,
        ..Envelope::default()
    };
    let count = read_array_len(input).ok()? as usize;
    if count > MAX_EVENTS || (count == 0 && envelope.losses.is_empty()) {
        return None;
    }
    envelope.events.reserve_exact(count);
    let mut frames = Frames::from_read_ref(input);
    for _ in 0..count {
        envelope.push(Frame::deserialize(&mut frames).ok()?);
    }
    is_finished(&mut frames).then_some(envelope)
}

fn read_losses(input: &mut &[u8]) -> Option<Losses> {
    let mut losses = Losses::new();
    for _ in 0..read_array_len(input).ok()? {
        if read_array_len(input).ok()? != 2 {
            return None;
        }
        let loss = Loss::from_code(read_int(input).ok()?)?;
        // Storage losses belong to the server alone, and a batch gives each reason once.
        if loss == Loss::Storage || losses.iter().any(|(known, _)| *known == loss) {
            return None;
        }
        // SQLite has no larger integer.
        let count = 1..=i64::MAX.cast_unsigned();
        losses.push((loss, read_int(input).ok().filter(|n| count.contains(n))?));
    }
    Some(losses)
}

#[cfg(test)]
pub(super) const LARGEST_ENVELOPE: usize = ENVELOPE;
