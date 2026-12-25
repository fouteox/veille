//! What the tests of an agent or of the server need to act as the other one.
use super::{Event, Frame, Kind, flag, parse_frame};

/// The bytes of a vector of the schema.
#[must_use]
pub fn unhex(digits: &str) -> Option<Vec<u8>> {
    let pairs = digits.as_bytes().chunks(2);
    let byte = |pair| u8::from_str_radix(str::from_utf8(pair).ok()?, 16).ok();
    pairs.map(byte).collect()
}

#[must_use]
pub fn parse_event(data: &[u8]) -> Option<Event> {
    match parse_frame(data)? {
        Frame::Event(event) => Some(*event),
        Frame::Schedule(_) | Frame::Application(_) => None,
    }
}

/// The smallest valid entry.
#[must_use]
pub fn sample_event(status: u16, duration_us: u32) -> Event {
    Event {
        status,
        duration_us,
        trace_id: 9,
        entry_id: 7,
        start_us: 1_000_000,
        kind: Kind::Request,
        key: 1,
        sample_percent: 100,
        flags: flag::KEPT,
        label: "GET /".into(),
        ..Event::default()
    }
}

/// An entry whose four long texts are full.
#[must_use]
pub fn largest_event(duration_us: u32) -> Event {
    Event {
        flags: flag::KEPT | flag::EXCEPTION,
        label: "x".repeat(super::MAX_LABEL),
        exception_class: "x".repeat(super::MAX_EXCEPTION_CLASS),
        message: "x".repeat(super::MAX_MESSAGE),
        stack: "x".repeat(super::MAX_STACK),
        ..sample_event(500, duration_us)
    }
}
