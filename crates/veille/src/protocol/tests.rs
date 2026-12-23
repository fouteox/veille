use super::{
    batch::LARGEST_ENVELOPE,
    testing::{largest_event, sample_event},
    *,
};
use serde_json::Value;

#[test]
fn batches_are_bounded_by_events_and_bytes_without_partial_changes() {
    let small = sample_event(200, 1).encode().unwrap();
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
    let large = large.encode().unwrap();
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

fn vectors() -> Value {
    serde_json::from_str(include_str!("../../../../protocol/v1.json")).unwrap()
}

fn unhex(value: &Value) -> Vec<u8> {
    let hex = value.as_str().unwrap();
    let byte = |pair| u8::from_str_radix(str::from_utf8(pair).unwrap(), 16).unwrap();
    hex.as_bytes().chunks(2).map(byte).collect()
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
    let limit = u32::try_from(MAX_EVENTS).unwrap();
    for (sequence, count) in (1..).zip([limit, 1, 21, 2, limit, 20]) {
        let mut batch = Batch::default();
        for n in 0..count {
            let event = sample_event(200, n).encode().unwrap();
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
