//! What the lamp says about the current traffic.
use super::*;
use std::{mem, ops::RangeInclusive};

/// `count` requests to two routes, while a job runs.
fn visits(at: u64, count: usize) -> Vec<Event> {
    let requests = [7, 8].into_iter().cycle().map(|key| entry(at, key));
    let mut events = requests.take(count).collect::<Vec<_>>();
    events.push(job(entry(at, 5)));
    events
}

impl Store {
    /// On each of these days, `count` requests in a single hour, and one more at a quiet hour.
    fn days(&mut self, ago: RangeInclusive<u64>, count: usize) {
        for ago in ago.rev() {
            self.now = NOW - ago * DAY;
            let hour = THIS_HOUR - ago * DAY - 2 * HOUR;
            let mut events = visits(hour, count);
            events.push(entry(hour - HOUR, 8));
            self.insert(events);
            self.refresh();
        }
        self.now = NOW;
    }

    /// `count` requests in each of the finished minutes between these two ages.
    fn minutes(&mut self, ago: RangeInclusive<u64>, count: usize) {
        let minutes = ago.map(|ago| visits(self.now - ago * MINUTE, count));
        self.insert(minutes.flatten().collect());
    }

    fn traffic(&self) -> Value {
        to_json(self.reader().traffic().unwrap())
    }

    fn level(&self) -> Value {
        self.traffic()["level"].take()
    }
}

#[test]
fn a_site_is_judged_from_its_first_minutes() {
    let mut store = Store::new();
    let mut expected = json!({
        "todo": [], "level": null, "requests_per_hour": 0, "window_minutes": 0, "known_minutes": 0,
        "peak": null, "silent_since": null
    });
    assert_eq!(store.traffic(), expected);
    store.minutes(0..=1, 20);
    assert_eq!(store.level(), Value::Null);
    store.minutes(2..=2, 20);
    for (name, value) in [
        ("level", 1),
        ("requests_per_hour", 1200),
        ("window_minutes", 2),
        ("known_minutes", 2),
    ] {
        expected[name] = json!(value);
    }
    assert_eq!(store.traffic(), expected);
}

#[test]
fn neither_an_incomplete_first_hour_nor_a_silence_is_a_usual_peak() {
    let mut store = Store::new();
    store.insert(vec![entry(THIS_HOUR - 70 * MINUTE, 7); 100]);
    for _ in 0..2 {
        store.refresh();
        assert_eq!(store.traffic()["peak"], Value::Null);
        store.now += HOUR;
    }
    // The hour that ended just before the last minutes is one.
    let mut store = Store::new();
    store.days(0..=0, 300);
    assert_eq!(store.traffic()["peak"], 300);
    // Not the one that still holds minutes to judge.
    let mut store = Store::new();
    store.now = THIS_HOUR + 65 * MINUTE;
    store.insert(vec![entry(THIS_HOUR - 3 * HOUR, 7)]);
    store.insert(vec![entry(THIS_HOUR - 5 * MINUTE, 7); 120]);
    store.refresh();
    assert_eq!(store.traffic()["peak"], Value::Null);
}

#[test]
fn a_young_site_is_compared_to_what_came_before_with_caution() {
    // Forty minutes at twenty requests, then five times more. On the first day, three times more is still "usual".
    let mut store = Store::new();
    store.minutes(7..=40, 20);
    let mut known = 0;
    for (count, level) in [(20, 1), (57, 1), (60, 2), (110, 2), (120, 3)] {
        store.minutes(1..=6, count - mem::replace(&mut known, count));
        assert_eq!(
            pick(&store.traffic(), ["level", "peak", "known_minutes"]),
            json!([level, 1200, 40]),
            "{count}"
        );
    }
}

#[test]
fn the_lamp_compares_the_traffic_to_the_usual_peak() {
    // 600 requests at the peak hour: ten a minute, measured over five minutes.
    let mut store = Store::new();
    store.days(1..=8, 600);
    let mut known = 0;
    for (count, level) in [(1, 0), (2, 0), (3, 1), (14, 1), (15, 2), (29, 2), (30, 3)] {
        store.minutes(1..=6, count - mem::replace(&mut known, count));
        let expected = json!({
            "todo": [], "level": level, "requests_per_hour": count * 60, "window_minutes": 20,
            "known_minutes": 8 * DAY / MINUTE + 210, "peak": 600, "silent_since": null
        });
        assert_eq!(store.traffic(), expected, "{count}");
    }
}

#[test]
fn one_extraordinary_day_does_not_change_what_is_usual() {
    let mut store = Store::new();
    store.days(4..=9, 200);
    store.days(3..=3, 3000);
    store.days(1..=2, 200);
    let names = ["peak", "window_minutes"];
    assert_eq!(pick(&store.traffic(), names), json!([200, 30]));
}

#[test]
fn a_lasting_rise_becomes_usual_in_four_days() {
    for (days, peak) in [(3, 200), (4, 600)] {
        let mut store = Store::new();
        store.days(days + 1..=13, 200);
        store.days(1..=days, 600);
        assert_eq!(store.traffic()["peak"], peak, "{days}");
    }
}

#[test]
fn a_few_visits_do_not_light_a_nearly_empty_site() {
    let mut store = Store::new();
    store.days(1..=8, 2);
    store.minutes(1..=10, 1);
    assert_eq!(pick(&store.traffic(), ["peak", "level"]), json!([50, 0]));
}

#[test]
fn the_lamp_ignores_one_busy_minute_and_does_not_flicker() {
    let mut store = Store::new();
    store.days(1..=8, 600);
    // The current minute is not finished: it tells nothing.
    store.minutes(0..=0, 200);
    assert_eq!(store.level(), 0);
    store.now += MINUTE;
    assert_eq!(store.level(), 0);
    store.now += MINUTE;
    assert_eq!(store.level(), 3);
    // The light stays after the peak, then goes out.
    store.now += 16 * MINUTE;
    assert_eq!(store.level(), 3);
    store.now += 3 * MINUTE;
    assert_eq!(store.level(), 0);
}

#[test]
fn a_silence_is_not_a_quiet_moment() {
    let mut store = Store::new();
    for week in [2, 1] {
        let ago = week * 7 * DAY;
        store.now = NOW - ago + DAY / 2;
        let hours = (0..12).flat_map(|hour| vec![entry(THIS_HOUR - ago + hour * HOUR, 7); 100]);
        store.insert(hours.collect());
        store.refresh();
    }
    store.now = NOW;
    store.minutes(40..=40, 1);
    // The jobs go on.
    store.minutes(1..=1, 0);
    assert_eq!(store.traffic()["silent_since"], "2024-10-04T09:51:00Z");
    store.minutes(1..=1, 1);
    assert_eq!(store.traffic()["silent_since"], Value::Null);
}

#[test]
fn the_menu_counts_only_what_is_left_to_handle() {
    let mut store = Store::new();
    // A single slow request is not an issue yet.
    store.receive(vec![refusal(NOW), slow(NOW)]);
    assert_eq!(store.traffic()["todo"], json!([1]));
    store.choose(Choice::Ignored);
    assert_eq!(store.traffic()["todo"], json!([]));
}
