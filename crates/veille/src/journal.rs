//! Every line of the log, when the application asks for it. They leave on their own, whatever happens to their entry: a
//! job that is killed has already said where it was.
use crate::{
    entry::{Frames, Label, now_us},
    masking::{self, Field, Value},
    trace::random,
};
use std::panic::{AssertUnwindSafe, catch_unwind};
use veille_protocol::{Event, Kind, MASKED_MESSAGE, MAX_MESSAGE, flag};

/// Lines that are written to Veille at once, in bytes.
const MAX_BYTES: usize = 64 << 10;

/// The trace and the entry that a line belongs to.
pub(crate) type Place = (u64, u64);

pub(crate) struct Line {
    /// `None` outside any entry.
    pub place: Option<Place>,
    /// Among those of [`veille_protocol::level`].
    pub level: u16,
    pub start_us: u64,
    pub message: String,
    pub fields: Vec<Field>,
}

impl Line {
    /// A line written now, outside any entry.
    pub fn outside(level: u16, message: String, fields: Vec<Field>) -> Self {
        Self {
            place: None,
            level,
            start_us: now_us(),
            message,
            fields,
        }
    }

    /// The protocol wants a text, and an empty line has nothing to say.
    pub fn is_blank(&self) -> bool {
        self.fields.is_empty() && self.message.trim_ascii().is_empty()
    }

    /// About what it holds in memory.
    pub fn weight(&self) -> usize {
        let texts = self.fields.iter().map(|field| match &field.value {
            Value::Text(text) => text.len(),
            _ => 0,
        });
        size_of::<Self>()
            + self.message.len()
            + self.fields.len() * size_of::<Field>()
            + texts.sum::<usize>()
    }

    fn encode(&self, root: &str, (trace_id, entry_id): Place) -> Option<Vec<u8>> {
        let mut text = masking::line(&self.message, &self.fields, root);
        if text.value.is_empty() {
            MASKED_MESSAGE.clone_into(&mut text.value);
        }
        let label = Label::of(&text, MAX_MESSAGE);
        let event = Event {
            status: self.level,
            trace_id,
            entry_id,
            start_us: self.start_us,
            kind: Kind::Line,
            key: label.key,
            sample_percent: 100,
            flags: flag::KEPT | flag::DETAIL | label.flags,
            label: label.text,
            ..Event::default()
        };
        event.encode()
    }
}

/// Lines that leave together.
pub(crate) struct Batch {
    /// Where those written outside any entry are read together.
    outside: Place,
    pub frames: Frames,
    /// Lines that could not be written.
    pub lost: u32,
    pub weight: usize,
}

impl Default for Batch {
    fn default() -> Self {
        Self {
            outside: (random(), random()),
            frames: Frames::default(),
            lost: 0,
            weight: 0,
        }
    }
}

impl Batch {
    pub fn push(&mut self, line: &Line, root: &str) {
        self.weight += line.weight();
        let place = line.place.unwrap_or(self.outside);
        // Whatever happens to one line, the next ones are sent.
        let encoded = catch_unwind(AssertUnwindSafe(|| line.encode(root, place)));
        if !self.frames.push(encoded.ok().flatten(), usize::MAX) {
            self.lost += 1;
        }
    }

    pub fn count(&self) -> u32 {
        self.frames.count + self.lost
    }

    pub fn is_full(&self) -> bool {
        self.frames.bytes.len() >= MAX_BYTES
    }
}
