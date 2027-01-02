//! A batch of frames, from a relay to the server.
use super::{
    Event, Frame, Kind, Loss, Losses, MAX_EVENTS, MAX_LOSSES, MAX_PLAIN, Schedule,
    encode_application, is_application, next_frame, parse_frame,
};
use rmp::{
    decode::{read_array_len, read_int},
    encode::{write_array_len, write_uint},
};
use std::{ops::Range, sync::Arc};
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
    /// Those that name an application included.
    frames: u16,
    events: u16,
    /// Where the lines of the log are in the data.
    lines: Vec<Range<usize>>,
    /// The first event comes from an application that gives no name.
    starts_unnamed: bool,
    /// Where the last event comes from.
    application: Arc<str>,
}

#[derive(Clone)]
pub struct Wire {
    pub body: Vec<u8>,
    pub zstd: bool,
}

impl Batch {
    fn fits(&self, frames: u16, bytes: usize) -> bool {
        usize::from(self.frames + frames) <= MAX_EVENTS
            && self.data.len() + bytes <= MAX_PLAIN - ENVELOPE
    }

    /// Changes neither batch when there is not enough room. No frame takes a name back: without one, the events of
    /// the other batch would join the last application of this one.
    pub fn append_if_fits(&mut self, other: &Self) -> bool {
        let fits = self.fits(other.frames, other.data.len())
            && (!other.starts_unnamed || self.application.is_empty());
        if fits {
            self.starts_unnamed |= self.is_empty() && other.starts_unnamed;
            let start = self.data.len();
            let moved = |line: &Range<usize>| start + line.start..start + line.end;
            self.lines.extend(other.lines.iter().map(moved));
            self.data.extend_from_slice(&other.data);
            self.frames += other.frames;
            self.events += other.events;
            self.application = other.application.clone();
        }
        fits
    }

    pub fn bytes(&self) -> usize {
        self.data.len()
    }

    pub fn event_count(&self) -> u16 {
        self.events
    }

    pub fn is_empty(&self) -> bool {
        self.events == 0
    }

    /// Gives how many lines of the log leave the batch.
    pub fn drop_lines(&mut self) -> u16 {
        let before = self.events;
        let mut kept = Vec::new();
        let mut start = 0;
        for line in self.lines.drain(..) {
            kept.extend_from_slice(self.data.get(start..line.start).unwrap_or_default());
            start = line.end;
            self.frames -= 1;
            self.events -= 1;
        }
        // Nothing moves after the last one: without any line, this costs nothing.
        self.data.splice(..start, kept);
        // The memory of a relay only counts what is left.
        self.data.shrink_to_fit();
        self.lines.shrink_to_fit();
        before - self.events
    }

    pub fn push(&mut self, application: &Arc<str>, data: &[u8]) -> Push {
        let Some(frame) = parse_frame(data) else {
            return Push::Invalid;
        };
        let name = if *application == self.application {
            Vec::new()
        } else if application.is_empty() {
            return Push::Full;
        } else {
            encode_application(application).unwrap_or_default()
        };
        let frames = if name.is_empty() { 1 } else { 2 };
        if !self.fits(frames, name.len() + data.len()) {
            return Push::Full;
        }
        self.starts_unnamed |= self.is_empty() && application.is_empty();
        self.data.extend(name);
        let start = self.data.len();
        self.data.extend_from_slice(data);
        if matches!(frame, Frame::Event(event) if event.kind == Kind::Line) {
            self.lines.push(start..self.data.len());
        }
        self.frames += frames;
        self.events += 1;
        self.application = application.clone();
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
        write_array_len(&mut plain, self.frames.into())?;
        plain.extend_from_slice(&self.data);
        if plain.len() >= MIN_COMPRESSED {
            let mut body = bulk::compress(&plain, 1)?;
            if body.len() < plain.len() {
                // It was given the room of a text that does not compress, and a relay may keep it for minutes.
                body.shrink_to_fit();
                return Ok(Wire { body, zstd: true });
            }
        }
        Ok(Wire {
            body: plain,
            zstd: false,
        })
    }
}

/// What one application sent.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Share {
    /// Its name, empty when it gives none.
    pub application: Arc<str>,
    pub events: Vec<Event>,
    /// The runs of the scheduler, which also count as events.
    pub schedules: Vec<Schedule>,
}

impl Share {
    pub fn event_count(&self) -> usize {
        self.events.len() + self.schedules.len()
    }
}

/// Of an application that gives no name.
#[cfg(test)]
impl From<Vec<Event>> for Share {
    fn from(events: Vec<Event>) -> Self {
        Self {
            events,
            ..Self::default()
        }
    }
}

/// A batch as the server admits it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Envelope {
    pub sender: u64,
    pub sequence: u64,
    pub losses: Losses,
    /// One for each application.
    pub shares: Vec<Share>,
}

impl Envelope {
    pub fn push(&mut self, application: &Arc<str>, frame: Frame) {
        // There are few of them, and the last one is often the right one.
        let mut known = self.shares.iter_mut();
        let share = match known.rfind(|share| share.application == *application) {
            Some(share) => share,
            None => self.shares.push_mut(Share {
                application: application.clone(),
                ..Share::default()
            }),
        };
        match frame {
            Frame::Event(event) => share.events.push(*event),
            Frame::Schedule(schedule) => share.schedules.push(schedule),
            Frame::Application(_) => {}
        }
    }

    pub fn event_count(&self) -> usize {
        self.shares.iter().map(Share::event_count).sum()
    }

    pub fn has_lines(&self) -> bool {
        let events = self.shares.iter().flat_map(|share| &share.events);
        events.into_iter().any(|event| event.kind == Kind::Line)
    }

    /// Counts the lines of the log as lost.
    pub fn drop_lines(&mut self) {
        let before = self.event_count();
        for share in &mut self.shares {
            share.events.retain(|event| event.kind != Kind::Line);
            // The queue only counts what is left.
            share.events.shrink_to_fit();
        }
        let dropped = before - self.event_count();
        self.losses.push((Loss::Storage, dropped as u64));
    }

    #[cfg(test)]
    pub fn events(&self) -> impl Iterator<Item = &Event> {
        self.shares.iter().flat_map(|share| &share.events)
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
    if count > MAX_EVENTS {
        return None;
    }
    let mut application = Arc::default();
    let mut unknown = 0;
    for _ in 0..count {
        match next_frame(input)? {
            Ok(Frame::Application(name)) => application = name.into(),
            Ok(frame) => envelope.push(&application, frame),
            // The next events would join the previous application.
            Err(data) if is_application(data) => return None,
            // A relay can know another version. The other events of the batch are worth keeping.
            Err(_) => unknown += 1,
        }
    }
    if !input.is_empty() {
        return None;
    }
    if unknown > 0 {
        envelope.losses.push((Loss::Invalid, unknown));
    }
    let says_something = envelope.event_count() > 0 || !envelope.losses.is_empty();
    says_something.then_some(envelope)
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

#[cfg(test)]
impl Batch {
    pub fn allocated(&self) -> usize {
        self.data.capacity() + self.lines.capacity()
    }

    /// So many events of this duration, without a name.
    pub fn of(events: usize, duration_us: u32) -> Self {
        let event = super::testing::sample_event(200, duration_us);
        let event = event.encode().unwrap();
        let mut batch = Self::default();
        for _ in 0..events {
            assert_eq!(batch.push(&Arc::default(), &event), Push::Added);
        }
        batch
    }
}
