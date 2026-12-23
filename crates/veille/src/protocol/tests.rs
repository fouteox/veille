use super::{
    batch::LARGEST_ENVELOPE,
    testing::{largest_event, parse_event, sample_event},
    *,
};
use serde_json::Value;

fn is_valid(data: &[u8]) -> bool {
    parse_frame(data).is_some()
}

#[test]
fn batches_are_bounded_by_events_and_bytes_without_partial_changes() {
    let small = sample_event(200, 1).encode();
    let mut full = Batch::default();
    for _ in 0..MAX_EVENTS {
        assert_eq!(full.push(&small), Push::Added);
    }
    assert_eq!(full.push(&small), Push::Full);
    let name = "x".repeat(MAX_NAME);
    let large = Event {
        kind: Kind::Job,
        attempt: 1,
        queue: name.clone(),
        server: name.clone(),
        release: name,
        ..largest_event(1)
    };
    let large = large.encode();
    assert!(large.len() <= MAX_EVENT);
    let mut heavy = Batch::default();
    while heavy.push(&large) == Push::Added {}
    assert_eq!(usize::from(heavy.event_count()), MAX_PLAIN / large.len());
    for other in [&full, &heavy] {
        let mut target = Batch::default();
        assert_eq!(target.push(&large), Push::Added);
        assert!(!target.append_if_fits(other));
        assert_eq!((target.event_count(), target.bytes()), (1, large.len()));
    }
    // Filled to the last byte, a batch must still leave room for its envelope.
    let mut brim = Batch::default();
    while brim.push(&large) == Push::Added {}
    while brim.push(&small) == Push::Added {}
    assert!(brim.bytes() + small.len() > MAX_PLAIN - LARGEST_ENVELOPE);
    let losses = Loss::ALL[..4]
        .iter()
        .map(|loss| (*loss, i64::MAX.cast_unsigned()));
    let losses = losses.collect::<Vec<_>>();
    // The number of events takes at most two more bytes.
    let empty = Batch::default().into_wire(u64::MAX, u64::MAX, &losses);
    assert!(empty.unwrap().body.len() + 2 <= LARGEST_ENVELOPE);
    for batch in [full, heavy, brim] {
        let count = usize::from(batch.event_count());
        let wire = batch.into_wire(u64::MAX, u64::MAX, &losses).unwrap();
        let envelope = decode_wire(&wire.body, wire.zstd).unwrap();
        assert_eq!((envelope.events.len(), &envelope.losses), (count, &losses));
    }
}

#[test]
fn one_error_refuses_the_whole_batch() {
    let event = sample_event(200, 1).encode();
    let plain = |head: &[u8], events: &[u8]| [head, events].concat();
    let good = plain(&[0x95, 1, 5, 6, 0x90, 0x91], &event);
    assert!(decode_wire(&good, false).is_some());
    for bad in [
        vec![0x90],
        plain(&[0x94, 1, 5, 6, 0x91], &event),
        plain(&[0x95, 2, 5, 6, 0x90, 0x91], &event),
        plain(&[0x95, 1, 0, 6, 0x90, 0x91], &event),
        plain(&[0x95, 1, 5, 0, 0x90, 0x91], &event),
        // Neither an event nor a loss.
        vec![0x95, 1, 5, 6, 0x90, 0x90],
        // A reason that is unknown, reserved for the server, zero or repeated.
        vec![0x95, 1, 5, 6, 0x91, 0x92, 9, 1, 0x90],
        vec![0x95, 1, 5, 6, 0x91, 0x92, 5, 1, 0x90],
        vec![0x95, 1, 5, 6, 0x91, 0x92, 1, 0, 0x90],
        // More than SQLite can keep.
        vec![
            0x95, 1, 5, 6, 0x91, 0x92, 1, 0xcf, 0x80, 0, 0, 0, 0, 0, 0, 0, 0x90,
        ],
        vec![0x95, 1, 5, 6, 0x92, 0x92, 1, 1, 0x92, 1, 1, 0x90],
        plain(&[0x95, 1, 5, 6, 0x90, 0x92], &event),
        plain(&[0x95, 1, 5, 6, 0x90, 0xdc, 4, 1], &event.repeat(1025)),
        vec![0x95, 1, 5, 6, 0x90, 0xdd, 255, 255, 255, 255],
        [&good[..], &[0]].concat(),
    ] {
        assert!(decode_wire(&bad, false).is_none());
        assert!(decode_wire(&zstd::bulk::compress(&bad, 1).unwrap(), true).is_none());
    }
    let losses = [0x95, 1, 5, 6, 0x91, 0x92, 1, 3, 0x90];
    let envelope = decode_wire(&losses, false).unwrap();
    assert_eq!(envelope.losses, [(Loss::Agent, 3)]);
    let wire = zstd::bulk::compress(&good, 1).unwrap();
    assert!(decode_wire(&wire, true).is_some());
    assert!(decode_wire(&[&wire[..], &wire].concat(), true).is_none());
    assert!(decode_wire(b"bad zstd", true).is_none());
}

type Change = fn(&mut Event);

fn check(sample: &Event, changes: &[Change], valid: bool) {
    for (index, change) in changes.iter().enumerate() {
        let mut event = sample.clone();
        change(&mut event);
        let read = parse_event(&event.encode());
        assert_eq!(read, valid.then_some(event), "{index}");
    }
}

#[test]
fn an_entry_follows_the_protocol() {
    let sample = sample_event(200, 1);
    let good: [Change; 17] = [
        |_| (),
        |e| (e.sample_percent, e.flags) = (0, 0),
        |e| (e.sample_percent, e.flags) = (10, 0),
        |e| (e.sample_percent, e.flags) = (10, 1),
        |e| (e.key, e.trace_id, e.entry_id) = (u64::MAX, u64::MAX, u64::MAX),
        |e| e.duration_us = u32::MAX,
        |e| (e.query_count, e.repeat_max, e.repeat_key) = (3, 2, 8),
        |e| {
            (e.query_count, e.repeat_max, e.repeat_key) = (3, 2, 8);
            e.repeat_location = "x".repeat(255);
        },
        |e| e.flags |= flag::MISSING_DETAILS | flag::CUT_TEXT,
        |e| e.label = "GET /orders/{número}".into(),
        |e| (e.kind, e.attempt) = (Kind::Job, 1),
        |e| {
            (e.kind, e.attempt, e.waited_us) = (Kind::Job, u16::MAX, u64::MAX);
            e.flags |= flag::REQUEUED;
            e.queue = "high".into();
        },
        |e| (e.kind, e.flags) = (Kind::Task, flag::KEPT | flag::BACKGROUND),
        |e| (e.kind, e.flags) = (Kind::Command, flag::KEPT | flag::COUNTED),
        |e| e.flags |= flag::COUNTED,
        |e| (e.user, e.server, e.release) = (u64::MAX, "web-1".into(), "4f1c".into()),
        |e| {
            (e.status, e.flags) = (500, flag::KEPT | flag::EXCEPTION);
            e.stack = "app/A.php:1\napp/B.php:2".into();
        },
    ];
    check(&sample, &good, true);
    let bad: [Change; 31] = [
        |e| e.status = 99,
        |e| e.status = 600,
        |e| e.trace_id = 0,
        |e| e.entry_id = 0,
        |e| e.key = 0,
        |e| e.start_us = 0,
        |e| e.start_us = u64::MAX,
        |e| e.sample_percent = 101,
        |e| (e.sample_percent, e.flags) = (0, 1),
        |e| e.flags = 0,
        |e| (e.status, e.sample_percent) = (500, 10),
        |e| (e.flags, e.sample_percent) = (5, 10),
        |e| e.kind = Kind::Query,
        |e| e.label.clear(),
        |e| e.exception_class = "Error".into(),
        |e| e.label = "a\nb".into(),
        |e| e.label = "x".repeat(4097),
        |e| (e.query_count, e.repeat_max, e.repeat_key) = (1, 2, 8),
        |e| (e.query_count, e.repeat_max) = (2, 2),
        |e| e.repeat_location = "app/A.php:1".into(),
        |e| {
            (e.query_count, e.repeat_max, e.repeat_key) = (3, 2, 8);
            e.repeat_location = "x".repeat(256);
        },
        // Only a job has a queue, a wait and attempts.
        |e| e.kind = Kind::Job,
        |e| e.attempt = 1,
        |e| e.waited_us = 1,
        |e| e.queue = "high".into(),
        |e| e.flags |= flag::REQUEUED,
        |e| e.flags |= flag::BACKGROUND,
        |e| e.server = "a\nb".into(),
        |e| e.release = "x".repeat(256),
        |e| {
            (e.status, e.flags) = (500, flag::KEPT | flag::EXCEPTION);
            e.message = "a\nb".into();
        },
        |e| {
            (e.status, e.flags) = (500, flag::KEPT | flag::EXCEPTION);
            e.stack = "a\tb".into();
        },
    ];
    check(&sample, &bad, false);
}

#[test]
fn a_frame_is_read_to_its_last_byte_and_no_further() {
    let good = sample_event(200, 1).encode();
    assert!(is_valid(&good));
    assert!(!is_valid(&[&good[..], b"x"].concat()));
    assert!(!is_valid(&good[..good.len() - 1]));
    // Text that is not UTF-8, then a kind out of the protocol.
    let mut broken = good.clone();
    *broken.iter_mut().find(|byte| **byte == b'G').unwrap() = 0xff;
    assert!(!is_valid(&broken));
    // Status, duration, trace, entry, date, then kind.
    let kind = 5 + 2 + 1 + 1 + 1 + 5;
    assert_eq!(good[kind], Kind::Request as u8);
    let mut unknown = good;
    unknown[kind] = 7;
    assert!(!is_valid(&unknown));
}

#[test]
fn a_detail_follows_the_protocol() {
    let sample = Event {
        kind: Kind::Query,
        flags: flag::KEPT | flag::DETAIL,
        ..sample_event(200, 1)
    };
    let good: [Change; 5] = [
        |_| (),
        |e| e.label.clear(),
        |e| e.kind = Kind::Http,
        |e| (e.status, e.kind, e.sample_percent) = (503, Kind::Http, 10),
        |e| e.label = "x".repeat(MAX_DETAIL_LABEL),
    ];
    check(&sample, &good, true);
    let bad: [Change; 7] = [
        |e| e.label = "x".repeat(MAX_DETAIL_LABEL + 1),
        |e| e.kind = Kind::Request,
        |e| e.flags = flag::DETAIL,
        |e| e.flags |= flag::EXCEPTION,
        |e| e.flags |= flag::MISSING_DETAILS,
        |e| e.flags |= flag::REQUEUED,
        |e| e.flags |= flag::COUNTED,
    ];
    check(&sample, &bad, false);
}

fn vectors() -> Value {
    serde_json::from_str(include_str!("../../../../protocol/v1.json")).unwrap()
}

fn unhex(value: &Value) -> Vec<u8> {
    let hex = value.as_str().unwrap();
    let byte = |pair| u8::from_str_radix(str::from_utf8(pair).unwrap(), 16).unwrap();
    hex.as_bytes().chunks(2).map(byte).collect()
}

/// The length before each frame of the stream.
const PREFIX: usize = 2;

/// The names and the numbers of one object of the schema.
fn numbers<'a, N: Into<Value>>(known: impl IntoIterator<Item = (&'a str, N)>) -> Value {
    let known = known.into_iter();
    Value::Object(
        known
            .map(|(name, number)| (name.into(), number.into()))
            .collect(),
    )
}

#[test]
fn flags_kinds_and_losses_are_those_of_the_schema() {
    let schema = vectors();
    let flags = [
        ("kept", flag::KEPT),
        ("detail", flag::DETAIL),
        ("exception", flag::EXCEPTION),
        ("missing_details", flag::MISSING_DETAILS),
        ("cut_text", flag::CUT_TEXT),
        ("requeued", flag::REQUEUED),
        ("background", flag::BACKGROUND),
        ("counted", flag::COUNTED),
    ];
    assert_eq!(schema["bits"], numbers(flags));
    let statuses = [("error_only", ERROR_ONLY), ("no_answer", NO_ANSWER)];
    assert_eq!(schema["statuses"], numbers(statuses));
    let kinds = Kind::ALL.map(|kind| (kind.name(), kind as u8));
    assert_eq!(schema["kinds"], numbers(kinds));
    let losses = Loss::ALL.map(|loss| (loss.name(), loss as u8));
    assert_eq!(schema["losses"], numbers(losses));
}

#[test]
fn batches_of_any_size_do_not_depend_on_each_other() {
    let limit = u32::try_from(MAX_EVENTS).unwrap();
    for (sequence, count) in (1..).zip([limit, 1, 21, 2, limit, 20]) {
        let mut batch = Batch::default();
        for n in 0..count {
            let event = sample_event(200, n).encode();
            assert_eq!(batch.push(&event), Push::Added);
        }
        let wire = batch.into_wire(8, sequence, &[]).unwrap();
        assert_eq!(wire.zstd, count >= 20);
        assert!(decode_wire(&wire.body, !wire.zstd).is_none());
        // A damaged frame must not spoil the next one.
        let oversized = zstd::bulk::compress(&vec![0; MAX_PLAIN + 1], 1).unwrap();
        assert!(decode_wire(&oversized, true).is_none());
        let envelope = decode_wire(&wire.body, wire.zstd).unwrap();
        assert_eq!((envelope.sender, envelope.sequence), (8, sequence));
        let durations = envelope.events.iter().map(|event| event.duration_us);
        assert!(durations.eq(0..count));
    }
    // Without any event or loss, a batch says nothing.
    let empty = Batch::default().into_wire(8, 1, &[]).unwrap();
    assert!(decode_wire(&empty.body, empty.zstd).is_none());
}

#[test]
fn the_limits_and_the_stream_vectors_are_those_of_the_schema() {
    let schema = vectors();
    assert_eq!(schema["stream"]["max_event_bytes"], MAX_EVENT);
    assert_eq!(schema["batch"]["max_plain_bytes"], MAX_PLAIN);
    assert_eq!(schema["batch"]["max_events"], MAX_EVENTS);
    assert_eq!(schema["batch"]["max_losses"], MAX_LOSSES);
    assert_eq!(schema["trace"]["max_detail_label_bytes"], MAX_DETAIL_LABEL);
    for (name, max) in [
        ("label", MAX_LABEL),
        ("exception_class", MAX_EXCEPTION_CLASS),
        ("message", MAX_MESSAGE),
        ("stack", MAX_STACK),
        ("queue", MAX_NAME),
        ("server", MAX_NAME),
        ("release", MAX_NAME),
        ("repeat_location", MAX_NAME),
    ] {
        assert_eq!(schema["fields"][name][2], max, "{name}");
    }
    for value in schema["stream_vectors"].as_object().unwrap().values() {
        let mut bytes = unhex(value);
        let size = usize::from(u16::from_be_bytes([bytes[0], bytes[1]]));
        assert_eq!(bytes.len(), size + PREFIX);
        assert!(is_valid(&bytes[PREFIX..]));
        // The version follows the header of the array, on one or three bytes.
        let version = if bytes[2] == 0xdc { 5 } else { 3 };
        assert_eq!(bytes[version], 1);
        bytes[version] = 2;
        assert!(!is_valid(&bytes[PREFIX..]));
    }
}

#[test]
fn every_value_of_a_vector_is_read_under_its_name_in_the_schema() {
    let schema = vectors();
    for vector in schema["stream_vectors"].as_object().unwrap().values() {
        let frame = &unhex(vector)[PREFIX..];
        let values: Vec<Value> = rmp_serde::from_slice(frame).unwrap();
        let read = match parse_frame(frame).unwrap() {
            Frame::Event(event) => serde_json::to_value(event),
            Frame::Schedule(schedule) => serde_json::to_value(schedule),
        };
        let read = read.unwrap();
        let names = schema["arrays"][values[1].to_string()].as_array();
        // The version and the type come before the fields.
        for (name, value) in names.unwrap().iter().zip(values).skip(2) {
            assert_eq!(read[name.as_str().unwrap()], value, "{name}");
        }
    }
}

#[test]
fn batches_are_those_of_the_schema() {
    let schema = &vectors()["batch_vectors"];
    let losses = [(Loss::Agent, 3), (Loss::Refused, 2)];
    let wire = Batch::default().into_wire(8, 1, &losses).unwrap();
    assert_eq!((wire.body, wire.zstd), (unhex(&schema["losses"]), false));
    let mut bytes = unhex(&schema["events"]);
    let envelope = decode_wire(&bytes, false).unwrap();
    assert_eq!((envelope.sender, envelope.sequence), (8, 9));
    assert_eq!(envelope.events.len(), 1);
    // Another version of the batch is refused.
    bytes[1] = 2;
    assert!(decode_wire(&bytes, false).is_none());
}

#[test]
fn a_run_of_the_scheduler_follows_the_protocol() {
    let read = |data: &[u8]| match parse_frame(data)? {
        Frame::Schedule(schedule) => Some(schedule),
        Frame::Event(_) => None,
    };
    let schedule = Schedule {
        start_us: 1,
        tasks: vec![("backup".into(), 1)],
    };
    let valid = |change: fn(&mut Schedule)| {
        let mut schedule = schedule.clone();
        change(&mut schedule);
        read(&schedule.encode()).is_some_and(|found| found == schedule)
    };
    assert!(valid(|_| ()));
    assert!(valid(|schedule| schedule.tasks.clear()));
    assert!(!valid(|schedule| schedule.start_us = 0));
    assert!(!valid(|schedule| schedule.tasks[0].0.clear()));
    assert!(!valid(|schedule| schedule.tasks[0].0 = "x".repeat(256)));
    // Each task counts for its name and three bytes.
    assert!(valid(
        |schedule| schedule.tasks = vec![("x".repeat(253), 1); MAX_EVENT / 256]
    ));
    assert!(!valid(|schedule| {
        schedule.tasks = vec![("x".repeat(253), 1); MAX_EVENT / 256];
        schedule.tasks[0].0.push('x');
    }));
}
