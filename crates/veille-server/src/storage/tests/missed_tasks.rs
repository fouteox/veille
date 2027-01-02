//! The scheduled tasks whose time passed without a run.
use super::*;

impl Store {
    fn receive_schedule(&mut self, runs: &[(u64, &[(&str, u64)])]) {
        self.schedule(runs);
        self.track();
    }
}

#[test]
fn a_task_whose_time_passed_while_the_scheduler_was_down_is_an_issue() {
    let mut store = Store::new();
    let minute = NOW;
    let later = minute + DAY;
    // One run a minute: each task is launched on time.
    let due = [("night", minute + 60), ("day", minute + 60)];
    let next = [("night", minute + 120), ("day", minute + 60 + DAY)];
    store.receive_schedule(&[(minute, &due)]);
    store.now = minute + 61;
    store.receive_schedule(&[(minute + 61, &next)]);
    assert!(store.todo().is_empty());
    // Three minutes down.
    store.now = minute + 400;
    let missed = [
        ("night", minute + 150),
        ("night", minute + 180),
        ("every minute", minute + 180),
        ("removed", minute + 180),
        ("late", later),
        ("twice", minute + 180),
        ("twice", minute + 600),
    ];
    let next = [
        ("night", later),
        ("every minute", minute + 420),
        ("late", later),
        ("twice", later),
        ("twice", minute + 600),
    ];
    store.receive_schedule(&[(minute + 120, &missed)]);
    store.receive_schedule(&[(minute + 362, &next)]);
    assert_eq!(store.todo(), [json!(["missed_task", "night", 2, false])]);
    let names = [
        "entry_kind",
        "message",
        "trace_id",
        "first_seen",
        "last_seen",
        "scheduled_at",
        "next_run_at",
    ];
    assert_eq!(
        pick(&store.issues(State::Todo)[0], names),
        json!([
            "task",
            "",
            null,
            "2024-10-04T10:32:30Z",
            "2024-10-04T10:33:00Z",
            "2024-10-04T10:33:00Z",
            "2024-10-05T10:30:00Z"
        ])
    );
    // The same run, seen by another server or received late, changes nothing.
    store.receive_schedule(&[(minute + 361, &next), (minute + 120, &missed)]);
    store.receive_schedule(&[(minute + 390, &next)]);
    assert_eq!(store.todo(), [json!(["missed_task", "night", 2, false])]);

    // Resolved, then missed again. But not while Veille was stopped.
    store.choose(Choice::Resolved);
    store.now = later + DAY;
    let twice = [("night", later + DAY), ("night", later + DAY + 60)];
    store.schedule(&[(later + 600, &twice)]);
    store.track_since(later + 1);
    assert!(store.todo().is_empty());
    store.now += DAY;
    store.receive_schedule(&[(later + DAY + 600, &[("night", later + 2 * DAY)])]);
    assert_eq!(store.todo(), [json!(["missed_task", "night", 4, true])]);
    assert_eq!(
        pick(&store.issues(State::Todo)[0], names),
        json!([
            "task",
            "",
            null,
            "2024-10-04T10:32:30Z",
            "2024-10-06T10:31:00Z",
            "2024-10-06T10:31:00Z",
            "2024-10-07T10:30:00Z"
        ])
    );
}

#[test]
fn a_run_dated_in_the_future_does_not_hide_the_next_ones() {
    let mut store = Store::new();
    store.receive_schedule(&[(NOW, &[("night", NOW + HOUR)])]);
    // The clock of the server went thirty days ahead, for one run.
    let ahead = NOW + 30 * DAY;
    store.now += 60;
    store.receive_schedule(&[(ahead, &[("night", ahead + DAY)])]);
    assert!(store.todo().is_empty());
    store.now += 60;
    store.receive_schedule(&[(store.now, &[("night", NOW + HOUR)])]);
    store.now += 2 * DAY;
    store.receive_schedule(&[(store.now, &[("night", store.now + DAY)])]);
    assert_eq!(store.todo(), [json!(["missed_task", "night", 1, false])]);
}

#[test]
fn a_long_stop_does_not_make_an_issue_of_every_hourly_task() {
    let before = [
        ("every hour", THIS_HOUR + HOUR),
        ("three times a day", THIS_HOUR + HOUR),
    ];
    let after = [
        ("every hour", THIS_HOUR + 6 * HOUR),
        ("three times a day", THIS_HOUR + 9 * HOUR),
    ];
    // Back on the hour, or a little later.
    for minutes in [0, 5] {
        let mut store = Store::new();
        let back = THIS_HOUR + 5 * HOUR + minutes * MINUTE;
        store.now = back + 60;
        // The day already has events, but no run.
        store.receive(vec![entry(THIS_HOUR, 7)]);
        store.receive_schedule(&[(THIS_HOUR, &before)]);
        store.receive_schedule(&[(back, &after)]);
        assert_eq!(
            store.todo(),
            [json!(["missed_task", "three times a day", 1, false])]
        );
    }
}
