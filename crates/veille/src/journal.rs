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
        size_of::<Self>() + self.message.len() + weight_of(&self.fields)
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

fn weight_of(fields: &[Field]) -> usize {
    let values = fields.iter().map(|field| match &field.value {
        Value::Text(text) => text.len(),
        Value::Fields(fields) => weight_of(fields),
        Value::Known(_) => 0,
    });
    size_of_val(fields) + values.sum::<usize>()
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

#[cfg(test)]
mod tests {
    use super::*;
    use veille_protocol::{Frame, parse_frame};

    #[test]
    fn a_line_always_has_a_text_and_says_when_it_is_cut() {
        for (message, text, flags) in [
            ("/srv/app/", MASKED_MESSAGE, 0),
            (&*"é".repeat(600), &*"é".repeat(512), flag::CUT_TEXT),
        ] {
            let line = Line::outside(200, message.to_owned(), Vec::new());
            let frame = line.encode("/srv/app", (1, 2)).unwrap();
            let Some(Frame::Event(event)) = parse_frame(&frame) else {
                panic!("{message}");
            };
            assert_eq!(event.label, text);
            assert_eq!(event.flags, flag::KEPT | flag::DETAIL | flags);
        }
    }

    #[test]
    fn a_line_weighs_all_its_data() {
        let field = |value| Field {
            key: "user".into(),
            value,
        };
        let text = field(Value::Text("a".repeat(60)));
        let nested = field(Value::Fields(vec![text, field(true.into())]));
        let line = Line::outside(200, "Order".to_owned(), vec![nested]);
        let data = 3 * size_of::<Field>() + 60;
        assert_eq!(line.weight(), size_of::<Line>() + 5 + data);
    }
}
