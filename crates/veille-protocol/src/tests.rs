use super::{
    testing::{parse_event, sample_event, unhex},
    *,
};
use serde_json::{Value, json};

fn is_valid(data: &[u8]) -> bool {
    parse_frame(data).is_some()
}

type Change = fn(&mut Event);

fn check(sample: &Event, changes: &[Change], valid: bool) {
    for (index, change) in changes.iter().enumerate() {
        let mut event = sample.clone();
        change(&mut event);
        let read = parse_event(&event.encode().unwrap());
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
    let bad: [Change; 32] = [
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
        |e| e.kind = Kind::Log,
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
    let good = sample_event(200, 1).encode().unwrap();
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
    unknown[kind] = 8;
    assert!(!is_valid(&unknown));
}

#[test]
fn a_detail_only_has_its_own_fields() {
    let detail = Event {
        kind: Kind::Query,
        flags: flag::KEPT | flag::DETAIL,
        ..sample_event(200, 1)
    };
    let filled = Event {
        query_count: 128,
        user: u64::MAX,
        queue: "emails".to_owned(),
        ..detail.clone()
    };
    assert_eq!(filled.encode(), detail.encode());
}

#[test]
fn a_detail_follows_the_protocol() {
    let sample = Event {
        kind: Kind::Query,
        flags: flag::KEPT | flag::DETAIL,
        ..sample_event(200, 1)
    };
    let good: [Change; 7] = [
        |_| (),
        |e| (e.kind, e.label) = (Kind::Log, "x".repeat(MAX_MESSAGE)),
        |e| (e.kind, e.label) = (Kind::Line, "x".repeat(MAX_MESSAGE)),
        |e| e.label.clear(),
        |e| e.kind = Kind::Http,
        |e| (e.status, e.kind, e.sample_percent) = (503, Kind::Http, 10),
        |e| e.label = "x".repeat(MAX_DETAIL_LABEL),
    ];
    check(&sample, &good, true);
    let bad: [Change; 10] = [
        |e| e.label = "x".repeat(MAX_DETAIL_LABEL + 1),
        |e| (e.kind, e.label) = (Kind::Log, "x".repeat(MAX_MESSAGE + 1)),
        |e| (e.kind, e.label) = (Kind::Line, "x".repeat(MAX_MESSAGE + 1)),
        |e| (e.kind, e.label) = (Kind::Line, String::new()),
        |e| e.kind = Kind::Request,
        |e| e.flags = flag::DETAIL,
        |e| e.flags |= flag::EXCEPTION,
        |e| e.flags |= flag::MISSING_DETAILS,
        |e| e.flags |= flag::REQUEUED,
        |e| e.flags |= flag::COUNTED,
    ];
    check(&sample, &bad, false);
}

#[test]
fn a_line_of_the_log_never_fails_whatever_its_level() {
    for kind in [Kind::Log, Kind::Line] {
        let line = Event {
            kind,
            flags: flag::KEPT | flag::DETAIL,
            ..sample_event(level::EMERGENCY, 0)
        };
        assert!(!line.failed());
    }
}

#[test]
fn a_level_that_the_application_added_has_the_name_of_the_one_below() {
    let names = [100, 299, 300, 599].map(level::name);
    assert_eq!(names, ["debug", "notice", "warning", "emergency"]);
}

/// The frame of a vector, after its length.
fn frame(vector: &Value) -> Vec<u8> {
    let bytes = unhex(vector.as_str().unwrap()).unwrap();
    let (size, frame) = bytes.split_first_chunk().unwrap();
    assert_eq!(usize::from(u16::from_be_bytes(*size)), frame.len());
    frame.to_vec()
}

fn vectors() -> Value {
    serde_json::from_str(include_str!("../../../protocol/v1.json")).unwrap()
}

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
fn flags_kinds_and_names_are_those_of_the_schema() {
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
    assert_eq!(schema["levels"], numbers(level::ALL));
    let labels = [
        ("unmatched_route", UNMATCHED_ROUTE),
        ("masked_message", MASKED_MESSAGE),
        ("logged_error", LOGGED_ERROR),
    ];
    assert_eq!(schema["labels"], numbers(labels));
    let [one, two] = [1, 2].map(stack::omitted);
    let words = [
        ("cause", stack::CAUSE),
        ("internal", stack::INTERNAL),
        ("external", stack::EXTERNAL),
        ("one_omitted", &one),
        ("omitted", &two),
    ];
    assert_eq!(schema["stack"], numbers(words));
}

#[test]
fn the_limits_and_the_stream_vectors_are_those_of_the_schema() {
    let schema = vectors();
    assert_eq!(schema["stream"]["max_event_bytes"], MAX_EVENT);
    assert_eq!(schema["stream"]["default_socket"], DEFAULT_SOCKET);
    assert_eq!(schema["stream"]["losses_extension"], LOSSES_EXTENSION);
    let trace = [
        ("max_details", MAX_DETAILS),
        ("max_detail_label_bytes", MAX_DETAIL_LABEL),
        ("max_bytes", MAX_ENTRY),
        ("max_log_lines", MAX_LOG_LINES),
    ];
    assert_eq!(schema["trace"], numbers(trace));
    let slow = schema["thresholds"]["slow_us"].as_u64().unwrap();
    assert_eq!(Duration::from_micros(slow), SLOW);
    assert_eq!(schema["thresholds"]["repeats"], REPEATED);
    assert_eq!(schema["thresholds"]["failed_status"], FAILED);
    for (name, max) in [
        ("label", MAX_LABEL),
        ("exception_class", MAX_EXCEPTION_CLASS),
        ("message", MAX_MESSAGE),
        ("stack", MAX_STACK),
        ("queue", MAX_NAME),
        ("server", MAX_NAME),
        ("release", MAX_NAME),
        ("repeat_location", MAX_NAME),
        ("application", MAX_NAME),
    ] {
        assert_eq!(schema["fields"][name][2], max, "{name}");
    }
    for value in schema["stream_vectors"].as_object().unwrap().values() {
        let mut frame = frame(value);
        assert!(is_valid(&frame));
        // The version follows the header of the array, on one or three bytes.
        let version = if frame[0] == 0xdc { 3 } else { 1 };
        assert_eq!(frame[version], 1);
        frame[version] = 2;
        assert!(!is_valid(&frame));
    }
}

#[test]
fn every_value_of_a_vector_is_read_under_its_name_in_the_schema() {
    let schema = vectors();
    for vector in schema["stream_vectors"].as_object().unwrap().values() {
        let frame = frame(vector);
        let values: Vec<Value> = rmp_serde::from_slice(&frame).unwrap();
        let read = match parse_frame(&frame).unwrap() {
            Frame::Event(event) => serde_json::to_value(event),
            Frame::Schedule(schedule) => serde_json::to_value(schedule),
            Frame::Application(name) => Ok(json!({ "application": name })),
        };
        let read = read.unwrap();
        let names = schema["arrays"][values[1].to_string()].as_array();
        // The version and the type come before the fields.
        for (name, value) in names.unwrap().iter().zip(values).skip(2) {
            assert_eq!(read[name.as_str().unwrap()], value, "{name}");
        }
    }
}

/// The package of an application is often updated before Veille.
#[test]
fn the_fields_that_a_later_version_adds_are_ignored() {
    let schema = vectors();
    for (name, vector) in schema["stream_vectors"].as_object().unwrap() {
        let known = frame(vector);
        let mut values: Vec<Value> = rmp_serde::from_slice(&known).unwrap();
        values.extend([json!(7), json!("new"), json!([["a", 1], null])]);
        let later = rmp_serde::to_vec(&values).unwrap();
        // The size of this one is what recognizes it without reading it.
        let expected = parse_frame(&known).filter(|_| name != "application");
        assert_eq!(parse_frame(&later), expected, "{name}");
        // They are read all the same: a frame does not hide another one, nor ends before its last field.
        assert!(!is_valid(&later[..later.len() - 1]), "{name}");
        assert!(!is_valid(&[&later[..], b"x"].concat()), "{name}");
        // None of the known ones may be missing.
        values.truncate(
            schema["arrays"][values[1].to_string()]
                .as_array()
                .unwrap()
                .len()
                - 1,
        );
        assert!(!is_valid(&rmp_serde::to_vec(&values).unwrap()), "{name}");
    }
}

#[test]
fn an_ignored_field_cannot_overflow_the_stack() {
    let nested = |depth| {
        let mut frame = sample_event(200, 1).encode().unwrap();
        // The array says its size on the last of its three first bytes, and is the first level.
        assert_eq!(frame[..3], [0xdc, 0, 28]);
        frame[2] += 1;
        frame.resize(frame.len() + depth - 2, 0x91);
        frame.push(0x90);
        frame
    };
    for (depth, accepted) in [(8, true), (9, false), (MAX_EVENT, false)] {
        let frame = nested(depth);
        assert_eq!(is_valid(&frame), accepted, "{depth}");
        assert_eq!(next_frame(&mut &*frame).is_some(), accepted, "{depth}");
    }
}

/// A vector of any type, with this value in this field, is still a frame.
fn accepts(schema: &Value, field: &str, value: u64) -> bool {
    let vectors = schema["stream_vectors"].as_object().unwrap();
    vectors.values().any(|vector| {
        let mut frame: Vec<Value> = rmp_serde::from_slice(&frame(vector)).unwrap();
        let names = schema["arrays"][frame[1].to_string()].as_array().unwrap();
        let place = names.iter().position(|name| name == field);
        place.is_some_and(|place| {
            frame[place] = value.into();
            is_valid(&rmp_serde::to_vec(&frame).unwrap())
        })
    })
}

#[test]
fn the_numbers_have_the_bounds_of_the_schema() {
    let schema = vectors();
    for (name, field) in schema["fields"].as_object().unwrap() {
        let bounds = (field[0] == "utf8", field[1].as_u64(), field[2].as_u64());
        let (false, Some(min), Some(max)) = bounds else {
            continue;
        };
        assert!(accepts(&schema, name, min), "{name}: {min}");
        // Other fields also bound these two: no frame has every flag, nor more repetitions than queries.
        if !["flags", "repeat_max"].contains(&name.as_str()) {
            assert!(accepts(&schema, name, max), "{name}: {max}");
        }
        let outside = [min.checked_sub(1), max.checked_add(1)];
        for outside in outside.into_iter().flatten() {
            assert!(!accepts(&schema, name, outside), "{name}: {outside}");
        }
    }
}

#[test]
fn a_run_of_the_scheduler_follows_the_protocol() {
    let read = |data: &[u8]| match parse_frame(data)? {
        Frame::Schedule(schedule) => Some(schedule),
        Frame::Event(_) | Frame::Application(_) => None,
    };
    let schedule = Schedule {
        start_us: 1,
        tasks: vec![("backup".into(), 1)],
    };
    let valid = |change: fn(&mut Schedule)| {
        let mut schedule = schedule.clone();
        change(&mut schedule);
        read(&schedule.encode().unwrap()).is_some_and(|found| found == schedule)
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

#[test]
fn the_name_of_an_application_is_one_short_line() {
    let read = |name: &str| parse_application(&encode_application(name).unwrap());
    for name in ["Shop", "Le café de l'été", &"x".repeat(MAX_NAME)] {
        assert_eq!(read(name).as_deref(), Some(name));
    }
    for name in ["", "a\nb", &"x".repeat(MAX_NAME + 1)] {
        assert_eq!(read(name), None, "{name}");
    }
    let entry = sample_event(200, 1).encode().unwrap();
    assert_eq!(parse_application(&entry), None);
}

#[test]
fn a_key_is_the_hash_of_the_whole_label() {
    // The vector of the empty input in the specification of XXH3.
    assert_eq!(key(""), 0x2d06_8005_38d3_94c2);
    assert_ne!(key("GET /a"), key("GET /b"));
}
