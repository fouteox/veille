//! What the tests of every module need to act as the agent.
use super::{Event, Frame, Kind, Schedule, flag, parse_frame};
use rmp::encode::{write_array_len, write_uint};
use serde::Serialize;

fn framed(frame_type: u64, fields: u32, body: &impl Serialize) -> Vec<u8> {
    let mut out = Vec::new();
    write_array_len(&mut out, fields).unwrap();
    write_uint(&mut out, 1).unwrap();
    write_uint(&mut out, frame_type).unwrap();
    // The fields share the array of the header.
    let body = rmp_serde::to_vec(body).unwrap();
    let header = if body[0] == 0xdc { 3 } else { 1 };
    out.extend_from_slice(&body[header..]);
    out
}

impl Event {
    pub fn encode(&self) -> Vec<u8> {
        if !self.is_detail() {
            return framed(1, 28, self);
        }
        // Empty, each of the sixteen fields that a detail does not have takes one byte.
        let mut detail = framed(2, 12, self);
        detail.truncate(detail.len() - 16);
        detail
    }
}

impl Schedule {
    pub fn encode(&self) -> Vec<u8> {
        framed(3, 4, self)
    }
}

pub fn parse_event(data: &[u8]) -> Option<Event> {
    match parse_frame(data)? {
        Frame::Event(event) => Some(*event),
        Frame::Schedule(_) => None,
    }
}

/// The smallest valid entry.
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
