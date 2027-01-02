use super::{
    batch::LARGEST_ENVELOPE,
    testing::{largest_event, sample_event, unhex},
    *,
};
use serde_json::Value;
use std::sync::Arc;

#[test]
fn batches_are_bounded_by_events_and_bytes_without_partial_changes() {
    let unnamed = Arc::default();
    let small = sample_event(200, 1).encode().unwrap();
    let mut full = Batch::of(MAX_EVENTS, 1);
    assert_eq!(full.push(&unnamed, &small), Push::Full);
    let name = "x".repeat(MAX_NAME);
    let large = Event {
        kind: Kind::Job,
        attempt: 1,
        queue: name.clone(),
        server: name.clone(),
        release: name,
        ..largest_event(1)
    };
    let large = large.encode().unwrap();
    assert!(large.len() <= MAX_EVENT);
    let mut heavy = Batch::default();
    while heavy.push(&unnamed, &large) == Push::Added {}
    assert_eq!(usize::from(heavy.event_count()), MAX_PLAIN / large.len());
    for other in [&full, &heavy] {
        let mut target = Batch::default();
        assert_eq!(target.push(&unnamed, &large), Push::Added);
        assert!(!target.append_if_fits(other));
        assert_eq!((target.event_count(), target.bytes()), (1, large.len()));
    }
    // Filled to the last byte, a batch must still leave room for its envelope.
    let mut brim = Batch::default();
    while brim.push(&unnamed, &large) == Push::Added {}
    while brim.push(&unnamed, &small) == Push::Added {}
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
        assert_eq!((envelope.event_count(), &envelope.losses), (count, &losses));
    }
}

#[test]
fn one_error_refuses_the_whole_batch() {
    let event = sample_event(200, 1).encode().unwrap();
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

/// A relay can be newer than the server, or pass on a field whose value only the server refuses.
#[test]
fn an_unknown_frame_of_a_batch_is_lost_alone() {
    let batch = |frames: &[&[u8]]| {
        let count = 0x90 + u8::try_from(frames.len()).unwrap();
        let wire = [
            &[0x95, 1, 5, 6, 0x91, 0x92, 2, 3, count][..],
            &frames.concat(),
        ]
        .concat();
        decode_wire(&wire, false)
    };
    let name = encode_application("Shop").unwrap();
    let events = [1, 2].map(|duration| sample_event(200, duration).encode().unwrap());
    let [first, last] = &events;
    // Another type, then a text in place of a number.
    for unknown in [&[0x93, 1, 9, 1][..], &[0x94, 1, 3, 0xa1, b'x', 0x90]] {
        let envelope = batch(&[&name, first, unknown, unknown, last]).unwrap();
        let [share] = &envelope.shares[..] else {
            panic!("one application")
        };
        assert_eq!((&*share.application, share.events.len()), ("Shop", 2));
        // Next to those that the relay counted.
        assert_eq!(envelope.losses, [(Loss::Invalid, 3), (Loss::Invalid, 2)]);
    }
    // Without its name, what follows would join another application.
    for unnamed in [
        &[0x93, 1, 4, 0xa0][..],
        &[0x92, 1, 4],
        &[0x94, 1, 4, 0xa1, b'x', 1],
    ] {
        assert!(batch(&[&name, first, unnamed, last]).is_none());
    }
}

/// The applications of a batch once received, with the durations that identify their events.
fn received(batch: Batch) -> Vec<(String, Vec<u32>)> {
    let wire = batch.into_wire(8, 1, &[]).unwrap();
    let envelope = decode_wire(&wire.body, wire.zstd).unwrap();
    let shares = envelope.shares.iter().map(|share| {
        let durations = share.events.iter().map(|event| event.duration_us);
        (share.application.to_string(), durations.collect())
    });
    shares.collect()
}

/// A batch where each event, one after the other, comes from one of these applications.
fn batch_of(events: &[(&str, u32)]) -> Batch {
    let mut batch = Batch::default();
    for (name, duration) in events {
        let event = sample_event(200, *duration).encode().unwrap();
        assert_eq!(batch.push(&(*name).into(), &event), Push::Added);
    }
    batch
}

#[test]
fn a_batch_keeps_the_events_of_each_application_apart() {
    let batch = batch_of(&[("", 1), ("Shop", 2), ("Shop", 3), ("Blog", 4), ("Shop", 5)]);
    assert_eq!(batch.event_count(), 5);
    let expected = [
        (String::new(), vec![1]),
        ("Shop".into(), vec![2, 3, 5]),
        ("Blog".into(), vec![4]),
    ];
    assert_eq!(received(batch), expected);
}

#[test]
fn a_batch_loses_its_lines_and_nothing_else() {
    let line = Event {
        kind: Kind::Line,
        flags: flag::KEPT | flag::DETAIL,
        ..sample_event(200, 0)
    };
    let line = line.encode().unwrap();
    let mut batch = batch_of(&[("Shop", 1)]);
    let mut other = Batch::default();
    for name in ["Blog", "Shop"] {
        assert_eq!(batch.push(&name.into(), &line), Push::Added);
        assert_eq!(other.push(&name.into(), &line), Push::Added);
    }
    assert!(other.append_if_fits(&batch_of(&[("Shop", 2), ("Blog", 3)])));
    assert!(batch.append_if_fits(&other));
    assert_eq!((batch.event_count(), batch.drop_lines()), (7, 4));
    assert_eq!((batch.event_count(), batch.drop_lines()), (3, 0));
    assert_eq!(batch.allocated(), batch.bytes());
    // Its places are still right for what comes next.
    assert_eq!(batch.push(&"Blog".into(), &line), Push::Added);
    assert!(batch.append_if_fits(&batch_of(&[("Shop", 4)])));
    assert_eq!(batch.drop_lines(), 1);
    assert_eq!(
        received(batch),
        [("Shop".into(), vec![1, 2, 4]), ("Blog".into(), vec![3])]
    );
}

#[test]
fn an_event_without_a_name_never_joins_the_application_before_it() {
    let event = sample_event(200, 9).encode().unwrap();
    let mut named = batch_of(&[("Shop", 1)]);
    assert_eq!(named.push(&Arc::default(), &event), Push::Full);
    assert!(!named.append_if_fits(&batch_of(&[("", 2)])));
    assert!(!named.append_if_fits(&batch_of(&[("", 2), ("Shop", 3)])));
    assert!(named.append_if_fits(&batch_of(&[("Blog", 4), ("Shop", 5)])));
    assert_eq!(
        received(named),
        [("Shop".into(), vec![1, 5]), ("Blog".into(), vec![4])]
    );
    // The other way around, nothing is mixed.
    let mut unnamed = batch_of(&[("", 1)]);
    assert!(unnamed.append_if_fits(&batch_of(&[("", 2), ("Shop", 3)])));
    assert!(!unnamed.append_if_fits(&batch_of(&[("", 4)])));
    assert_eq!(
        received(unnamed),
        [(String::new(), vec![1, 2]), ("Shop".into(), vec![3])]
    );
    let mut empty = Batch::default();
    assert!(empty.append_if_fits(&batch_of(&[("", 1)])));
    assert!(!batch_of(&[("Shop", 1)]).append_if_fits(&empty));
    let mut empty = Batch::default();
    assert!(empty.append_if_fits(&batch_of(&[("Blog", 1)])));
    assert!(batch_of(&[("Shop", 1)]).append_if_fits(&empty));
}

#[test]
fn the_names_count_in_the_limit_of_a_batch() {
    let event = sample_event(200, 1).encode().unwrap();
    let names = ["Shop", "Blog"].map(Arc::<str>::from);
    let mut batch = Batch::default();
    let mut pushed = names.iter().cycle();
    while batch.push(pushed.next().unwrap(), &event) == Push::Added {}
    // Each event changes the application, so it takes two frames.
    assert_eq!(usize::from(batch.event_count()), MAX_EVENTS / 2);
    assert_eq!(received(batch).len(), 2);
}

fn vectors() -> Value {
    serde_json::from_str(include_str!("../../../../protocol/v1.json")).unwrap()
}

#[test]
fn the_losses_and_the_limits_are_those_of_the_schema() {
    let schema = vectors();
    let losses = Loss::ALL.map(|loss| (loss.name().to_owned(), Value::from(loss as u8)));
    assert_eq!(
        schema["losses"],
        Value::Object(losses.into_iter().collect())
    );
    assert_eq!(schema["batch"]["max_plain_bytes"], MAX_PLAIN);
    assert_eq!(schema["batch"]["max_events"], MAX_EVENTS);
    assert_eq!(schema["batch"]["max_losses"], MAX_LOSSES);
}

#[test]
fn batches_of_any_size_do_not_depend_on_each_other() {
    let unnamed = Arc::default();
    let limit = u32::try_from(MAX_EVENTS).unwrap();
    for (sequence, count) in (1..).zip([limit, 1, 21, 2, limit, 20]) {
        let mut batch = Batch::default();
        for n in 0..count {
            let event = sample_event(200, n).encode().unwrap();
            assert_eq!(batch.push(&unnamed, &event), Push::Added);
        }
        let wire = batch.into_wire(8, sequence, &[]).unwrap();
        assert_eq!(wire.zstd, count >= 20);
        // The memory of a relay is counted by the length of what it holds.
        assert!(wire.body.capacity() <= wire.body.len() + LARGEST_ENVELOPE);
        assert!(decode_wire(&wire.body, !wire.zstd).is_none());
        // A damaged frame must not spoil the next one.
        let oversized = zstd::bulk::compress(&vec![0; MAX_PLAIN + 1], 1).unwrap();
        assert!(decode_wire(&oversized, true).is_none());
        let envelope = decode_wire(&wire.body, wire.zstd).unwrap();
        assert_eq!((envelope.sender, envelope.sequence), (8, sequence));
        let durations = envelope.events().map(|event| event.duration_us);
        assert!(durations.eq(0..count));
    }
    // Without any event or loss, a batch says nothing.
    let mut empty = Batch::default().into_wire(8, 1, &[]).unwrap().body;
    assert!(decode_wire(&empty, false).is_none());
    // Neither does a name alone.
    assert_eq!(empty.pop(), Some(0x90));
    empty.push(0x91);
    empty.extend(encode_application("Shop").unwrap());
    assert!(decode_wire(&empty, false).is_none());
}

#[test]
fn batches_are_those_of_the_schema() {
    let schema = &vectors()["batch_vectors"];
    let vector = |name| unhex(schema[name].as_str().unwrap()).unwrap();
    let losses = [(Loss::Agent, 3), (Loss::Refused, 2)];
    let wire = Batch::default().into_wire(8, 1, &losses).unwrap();
    assert_eq!((wire.body, wire.zstd), (vector("losses"), false));
    let mut bytes = vector("events");
    let envelope = decode_wire(&bytes, false).unwrap();
    assert_eq!((envelope.sender, envelope.sequence), (8, 9));
    assert_eq!(envelope.event_count(), 1);
    // Another version of the batch is refused.
    bytes[1] = 2;
    assert!(decode_wire(&bytes, false).is_none());
}
