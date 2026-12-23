//! One frame of the stream: an entry, a detail or a run of the scheduler.
use super::{
    Kind, LIFETIME, MAX_DETAIL_LABEL, MAX_EVENT, MAX_EXCEPTION_CLASS, MAX_LABEL, MAX_MESSAGE,
    MAX_NAME, MAX_STACK, flag,
};
use rmp_serde::decode::{Deserializer, Error, ReadRefReader};
use serde::{
    Deserialize,
    de::{Error as _, SeqAccess, Visitor, value::SeqAccessDeserializer},
};
use std::fmt::{self, Formatter};

const VERSION: u8 = 1;

/// An entry (request, job, command, task) or one of its details (query, outgoing HTTP request).
/// The fields are in the order of the protocol. A detail only has the first ones, up to its label.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[cfg_attr(test, derive(serde::Serialize))]
#[serde(default)]
pub struct Event {
    pub status: u16,
    pub duration_us: u32,
    pub trace_id: u64,
    pub entry_id: u64,
    pub start_us: u64,
    pub kind: Kind,
    /// Hash of the full label.
    pub key: u64,
    pub sample_percent: u8,
    pub flags: u8,
    pub label: String,
    pub query_count: u32,
    pub query_us: u64,
    /// Executions of the most repeated query, and its key.
    pub repeat_max: u32,
    pub repeat_key: u64,
    /// Outgoing HTTP requests, and the sum of their durations.
    pub http_count: u32,
    pub http_us: u64,
    /// Attempt of a job, from 1. Zero for any other entry.
    pub attempt: u16,
    /// Time spent in the queue. Zero when unknown.
    pub waited_us: u64,
    /// Fingerprint of the signed-in user. Only the application can link it to an account.
    pub user: u64,
    pub exception_class: String,
    pub message: String,
    pub stack: String,
    pub queue: String,
    pub server: String,
    pub release: String,
    /// Line of the application that repeats this query, empty when unknown.
    pub repeat_location: String,
}

/// A run of the scheduler.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[cfg_attr(test, derive(serde::Serialize))]
pub struct Schedule {
    pub start_us: u64,
    /// The tasks, and their next date in seconds.
    pub tasks: Vec<(String, u32)>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Frame {
    Event(Box<Event>),
    Schedule(Schedule),
}

fn printable(text: &str, max: usize) -> bool {
    text.len() <= max && !text.contains(char::is_control)
}

impl Event {
    pub fn has(&self, flag: u8) -> bool {
        self.flags & flag != 0
    }

    pub fn is_detail(&self) -> bool {
        self.has(flag::DETAIL)
    }

    pub fn failed(&self) -> bool {
        self.status >= 500 || self.has(flag::EXCEPTION)
    }

    fn is_valid(&self) -> bool {
        (100..=599).contains(&self.status)
            && self.trace_id != 0
            && self.entry_id != 0
            && self.key != 0
            && LIFETIME.contains(&self.start_us)
            && match self.sample_percent {
                0 => !self.has(flag::KEPT),
                100 => self.has(flag::KEPT),
                percent => percent < 100,
            }
    }

    fn is_valid_detail(&self) -> bool {
        // An empty label refers to the first execution of the same query in the entry.
        self.is_valid()
            && printable(&self.label, MAX_DETAIL_LABEL)
            && matches!(self.kind, Kind::Query | Kind::Http)
            && self.has(flag::KEPT)
            && self.has(flag::DETAIL)
            && self.flags & !(flag::KEPT | flag::DETAIL | flag::CUT_TEXT) == 0
    }

    fn is_valid_entry(&self) -> bool {
        let failure = [&self.exception_class, &self.message, &self.stack];
        let names = [
            &self.queue,
            &self.server,
            &self.release,
            &self.repeat_location,
        ];
        let is_job = self.kind == Kind::Job;
        self.is_valid()
            && !self.has(flag::DETAIL)
            && !matches!(self.kind, Kind::Query | Kind::Http)
            && !self.label.is_empty()
            && printable(&self.label, MAX_LABEL)
            && printable(&self.exception_class, MAX_EXCEPTION_CLASS)
            && printable(&self.message, MAX_MESSAGE)
            // Only the stack holds several lines.
            && self.stack.len() <= MAX_STACK
            && !self.stack.contains(|c: char| c.is_control() && c != '\n')
            && names.iter().all(|name| printable(name, MAX_NAME))
            && (self.has(flag::EXCEPTION) || failure.iter().all(|text| text.is_empty()))
            && (self.sample_percent == 100 || !self.failed())
            && self.repeat_max <= self.query_count
            && (self.repeat_max == 0) == (self.repeat_key == 0)
            && (self.repeat_max != 0 || self.repeat_location.is_empty())
            && is_job == (self.attempt != 0)
            && (is_job
                || (self.waited_us == 0 && self.queue.is_empty() && !self.has(flag::REQUEUED)))
            && (self.kind == Kind::Task || !self.has(flag::BACKGROUND))
    }
}

impl Schedule {
    fn is_valid(&self) -> bool {
        let named = |(task, _): &(String, u32)| !task.is_empty() && printable(task, MAX_NAME);
        // Each task takes at least three more bytes. The other frames are bounded by the size of their texts.
        let size = self.tasks.iter().map(|(task, _)| task.len() + 3);
        LIFETIME.contains(&self.start_us)
            && self.tasks.iter().all(named)
            && size.sum::<usize>() <= MAX_EVENT
    }
}

impl<'de> Deserialize<'de> for Frame {
    fn deserialize<D: serde::Deserializer<'de>>(input: D) -> Result<Self, D::Error> {
        input.deserialize_seq(FrameVisitor)
    }
}

struct FrameVisitor;

impl<'de> Visitor<'de> for FrameVisitor {
    type Value = Frame;

    fn expecting(&self, out: &mut Formatter) -> fmt::Result {
        out.write_str("a frame of the protocol")
    }

    /// The fields share the array of the version and the type, which announce them.
    fn visit_seq<A: SeqAccess<'de>>(self, mut fields: A) -> Result<Frame, A::Error> {
        let count = fields.size_hint();
        let version: Option<u8> = fields.next_element()?;
        let frame_type: Option<u8> = fields.next_element()?;
        let fields = SeqAccessDeserializer::new(fields);
        let (frame, valid) = match (version, frame_type, count) {
            (Some(VERSION), Some(1), Some(28)) => {
                let entry = Event::deserialize(fields)?;
                let valid = entry.is_valid_entry();
                (Frame::Event(entry.into()), valid)
            }
            (Some(VERSION), Some(2), Some(12)) => {
                let detail = Event::deserialize(fields)?;
                let valid = detail.is_valid_detail();
                (Frame::Event(detail.into()), valid)
            }
            (Some(VERSION), Some(3), Some(4)) => {
                let schedule = Schedule::deserialize(fields)?;
                let valid = schedule.is_valid();
                (Frame::Schedule(schedule), valid)
            }
            _ => return Err(A::Error::custom("unknown frame")),
        };
        if valid {
            Ok(frame)
        } else {
            Err(A::Error::custom("invalid frame"))
        }
    }
}

/// Frames that follow each other.
pub(super) type Frames<'a> = Deserializer<ReadRefReader<'a, [u8]>>;

/// Whether every byte was read: only then is there no next value, not even one of another type.
pub(super) fn is_finished(frames: &mut Frames) -> bool {
    matches!(bool::deserialize(frames), Err(Error::InvalidMarkerRead(_)))
}

/// A frame of the agent, if it follows the protocol to its last byte.
pub fn parse_frame(data: &[u8]) -> Option<Frame> {
    let mut frames = Frames::from_read_ref(data);
    let frame = Frame::deserialize(&mut frames).ok()?;
    is_finished(&mut frames).then_some(frame)
}
