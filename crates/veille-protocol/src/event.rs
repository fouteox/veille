//! One frame of the stream: an entry, a detail, a run of the scheduler, or the name of the application.
use super::{
    FAILED, Kind, MAX_DETAIL_LABEL, MAX_EVENT, MAX_EXCEPTION_CLASS, MAX_LABEL, MAX_MESSAGE,
    MAX_NAME, MAX_STACK, flag,
};
use rmp::{
    decode::{read_array_len, read_int},
    encode::{write_array_len, write_uint},
};
use rmp_serde::decode::Deserializer;
use serde::{
    Deserialize, Serialize,
    de::{Error as _, IgnoredAny, SeqAccess, Visitor, value::SeqAccessDeserializer},
};
use std::{
    fmt::{self, Formatter},
    ops::RangeInclusive,
};

const VERSION: u8 = 1;
/// The array, the version and the type of a frame, in their longest form.
const HEADER: usize = 5;
/// The first depth that is refused. Our arrays take three. The fields of a later version may have any type, and reading
/// any depth would overflow the stack.
const MAX_DEPTH: usize = 9;
/// The type of a frame, and the size of its array. A later version may add fields at the end.
const ENTRY: (u8, u8) = (1, 28);
const DETAIL: (u8, u8) = (2, 12);
const SCHEDULE: (u8, u8) = (3, 4);
/// The only frame of this size, so that it is recognized without reading it.
const APPLICATION: (u8, u8) = (4, 3);
/// Microseconds whose seconds fit in 32 bits, until 2106.
const LIFETIME: RangeInclusive<u64> = 1..=u32::MAX as u64 * 1_000_000;

/// An entry (request, job, command, task) or one of its details (query, outgoing HTTP request, line of the log).
/// The fields are in the order of the protocol. A detail only has the first ones, up to its label: see [`Detail`].
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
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

/// The fields of a detail. Read as an [`Event`], it would give its later fields to those of an entry.
#[derive(Deserialize)]
struct Detail(u16, u32, u64, u64, u64, Kind, u64, u8, u8, String);

impl From<Detail> for Event {
    fn from(detail: Detail) -> Self {
        Self {
            status: detail.0,
            duration_us: detail.1,
            trace_id: detail.2,
            entry_id: detail.3,
            start_us: detail.4,
            kind: detail.5,
            key: detail.6,
            sample_percent: detail.7,
            flags: detail.8,
            label: detail.9,
            ..Self::default()
        }
    }
}

/// A run of the scheduler.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct Schedule {
    pub start_us: u64,
    /// The tasks, and their next date in seconds.
    pub tasks: Vec<(String, u32)>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Frame {
    Event(Box<Event>),
    Schedule(Schedule),
    /// The next frames of the stream come from the application of this name.
    Application(String),
}

fn printable(text: &str, max: usize) -> bool {
    text.len() <= max && !text.contains(char::is_control)
}

impl Event {
    #[must_use]
    pub fn has(&self, flag: u8) -> bool {
        self.flags & flag != 0
    }

    #[must_use]
    pub fn is_detail(&self) -> bool {
        self.has(flag::DETAIL)
    }

    #[must_use]
    pub fn failed(&self) -> bool {
        // The status of a line is its level.
        (self.status >= FAILED && !self.kind.is_of_log()) || self.has(flag::EXCEPTION)
    }

    /// `None` for a text whose length `MessagePack` cannot write.
    #[must_use]
    pub fn encode(&self) -> Option<Vec<u8>> {
        if !self.is_detail() {
            return encode(ENTRY, self);
        }
        let fields = (
            self.status,
            self.duration_us,
            self.trace_id,
            self.entry_id,
            self.start_us,
            self.kind,
            self.key,
            self.sample_percent,
            self.flags,
            &self.label,
        );
        encode(DETAIL, &fields)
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
        let max = match self.kind {
            Kind::Query | Kind::Http => MAX_DETAIL_LABEL,
            Kind::Log | Kind::Line => MAX_MESSAGE,
            Kind::Request | Kind::Job | Kind::Command | Kind::Task => return false,
        };
        // An empty label refers to the first detail of the entry with the same key.
        self.is_valid()
            && printable(&self.label, max)
            && self.has(flag::KEPT)
            && self.has(flag::DETAIL)
            && self.flags & !(flag::KEPT | flag::DETAIL | flag::CUT_TEXT) == 0
            // Its entry may be unknown, so that there is no first detail to refer to.
            && (self.kind != Kind::Line || !self.label.is_empty())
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
            && !matches!(self.kind, Kind::Query | Kind::Http | Kind::Log | Kind::Line)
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
    /// `None` for a text whose length `MessagePack` cannot write.
    #[must_use]
    pub fn encode(&self) -> Option<Vec<u8>> {
        encode(SCHEDULE, self)
    }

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
        let count = fields.size_hint().unwrap_or_default();
        let version: Option<u8> = fields.next_element()?;
        let frame_type: Option<u8> = fields.next_element()?;
        let is = |(known, size): (u8, u8)| frame_type == Some(known) && count >= size.into();
        let known = SeqAccessDeserializer::new(&mut fields);
        let (frame, valid) = match version {
            Some(VERSION) if is(ENTRY) => {
                let entry = Event::deserialize(known)?;
                let valid = entry.is_valid_entry();
                (Frame::Event(entry.into()), valid)
            }
            Some(VERSION) if is(DETAIL) => {
                let detail = Event::from(Detail::deserialize(known)?);
                let valid = detail.is_valid_detail();
                (Frame::Event(detail.into()), valid)
            }
            Some(VERSION) if is(SCHEDULE) => {
                let schedule = Schedule::deserialize(known)?;
                let valid = schedule.is_valid();
                (Frame::Schedule(schedule), valid)
            }
            Some(VERSION) if is(APPLICATION) && count == usize::from(APPLICATION.1) => {
                let (name,) = <(String,)>::deserialize(known)?;
                let valid = !name.is_empty() && printable(&name, MAX_NAME);
                (Frame::Application(name), valid)
            }
            _ => return Err(A::Error::custom("unknown frame")),
        };
        // Those of a later version.
        while fields.next_element::<IgnoredAny>()?.is_some() {}
        if valid {
            Ok(frame)
        } else {
            Err(A::Error::custom("invalid frame"))
        }
    }
}

/// Reads the next value of several ones end to end, and moves to what follows it.
fn read_next<'de, T: Deserialize<'de>>(data: &mut &[u8]) -> Option<T> {
    let mut reader = Deserializer::new(data);
    reader.set_max_depth(MAX_DEPTH);
    T::deserialize(&mut reader).ok()
}

/// The next frame of several ones end to end. When it breaks the protocol, its bytes: the following ones are still
/// readable. `None` when nothing tells where it ends.
pub fn next_frame<'a>(data: &mut &'a [u8]) -> Option<Result<Frame, &'a [u8]>> {
    let start = *data;
    if let Some(frame) = read_next(data) {
        return Some(Ok(frame));
    }
    *data = start;
    read_next::<IgnoredAny>(data)?;
    Some(Err(start.get(..start.len() - data.len())?))
}

/// A frame of the agent, if it follows the protocol to its last byte.
#[must_use]
pub fn parse_frame(mut data: &[u8]) -> Option<Frame> {
    read_next(&mut data).filter(|_| data.is_empty())
}

/// Whether this frame is of the type that names an application, even if nothing else in it is valid.
#[must_use]
pub fn is_application(mut data: &[u8]) -> bool {
    let data = &mut data;
    read_array_len(data).is_ok()
        && read_int::<u8, _>(data).is_ok()
        && read_int(data).is_ok_and(|frame_type: u8| frame_type == APPLICATION.0)
}

/// The name of an application, only if this frame gives one. Any other frame is hardly read.
#[must_use]
pub fn parse_application(data: &[u8]) -> Option<String> {
    if !is_application(data) {
        return None;
    }
    match parse_frame(data)? {
        Frame::Application(name) => Some(name),
        Frame::Event(_) | Frame::Schedule(_) => None,
    }
}

/// The frame that precedes those of an application. `None` for a name whose length `MessagePack` cannot write.
#[must_use]
pub fn encode_application(name: &str) -> Option<Vec<u8>> {
    encode(APPLICATION, &(name,))
}

/// The fields share the array of the version and the type, which announce them.
fn encode((frame_type, count): (u8, u8), fields: &impl Serialize) -> Option<Vec<u8>> {
    let fields = rmp_serde::to_vec(fields).ok()?;
    let mut fields = fields.as_slice();
    read_array_len(&mut fields).ok()?;
    let mut frame = Vec::with_capacity(HEADER + fields.len());
    write_array_len(&mut frame, count.into()).ok()?;
    write_uint(&mut frame, VERSION.into()).ok()?;
    write_uint(&mut frame, frame_type.into()).ok()?;
    frame.extend_from_slice(fields);
    Some(frame)
}
