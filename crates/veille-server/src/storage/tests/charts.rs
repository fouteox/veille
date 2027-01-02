use super::*;

#[test]
fn a_list_and_its_chart_count_the_same_period() {
    let mut store = Store::new();
    let repeated = |at| Event {
        duration_us: 2_000_000,
        repeat_max: 5,
        repeat_key: 9,
        ..refusal(at)
    };
    // At both edges of each period, then just before.
    for days in (0..=30).rev() {
        store.now = NOW - days * DAY;
        store.insert(vec![repeated(store.now), query(store.now, 9)]);
        store.refresh();
        if days == 0 {
            let late = [HOUR, HOUR + 1, DAY, DAY + 1].map(|ago| repeated(NOW - ago));
            store.insert(late.to_vec());
            store.refresh();
        }
    }
    // Yesterday at 10:30 is received twice: on time, then late.
    for (period, expected) in [(Period::Hour, 2), (Period::Day, 5), (Period::Week, 12)] {
        let hits = |list, field: &str| {
            let rows = store.list_of(list, period);
            let hits = rows.iter().map(|row| row[field].as_u64().unwrap());
            hits.sum::<u64>()
        };
        assert_eq!(hits(List::Routes, "hits"), expected, "{period:?}");
        assert_eq!(hits(List::Exceptions, "hits"), expected, "{period:?}");
        assert_eq!(hits(List::NPlusOne, "entries"), expected, "{period:?}");
        let slow = store.list_of(List::SlowRequests, period).len() as u64;
        assert_eq!(slow, expected, "{period:?}");
        for (curve, key, errors) in [
            (Curve::Routes, Some(1), expected),
            // Only the routes and the jobs tell their failures apart.
            (Curve::SlowRequests, None, 0),
            (Curve::NPlusOne, None, 0),
            (Curve::Exceptions, None, 0),
        ] {
            let points = store.points(curve, key, period).into_iter();
            let sums = points.fold((0, 0), |sums, p| (sums.0 + p.1, sums.1 + p.2));
            assert_eq!(sums, (expected, errors), "{curve:?} {period:?}");
        }
    }
    // The routes and the queries have their hours. The events only have the kept days.
    let month = |curve| store.total(curve, None, Period::Month);
    assert_eq!(month(Curve::Routes), 35);
    near(&json!(month(Curve::Queries)), 31_000.0);
    assert_eq!(month(Curve::Exceptions), 12);
}

#[test]
fn a_chart_tells_where_kept_data_begins() {
    let mut store = Store::new();
    let since = |store: &Store, curve, period| {
        store.chart(curve, None, period)["retained_since"]
            .as_u64()
            .unwrap()
    };
    // Installed in the first hour of this day: nothing before today.
    let installed = NOW / DAY * DAY + 30 * MINUTE;
    store.now = installed;
    // Whatever its kind.
    store.insert(vec![job(entry(installed, 7))]);
    store.now += HOUR;
    store.refresh();
    // At its first minute, not at the start of its day nor of its hour.
    assert_eq!(since(&store, Curve::SlowRequests, Period::Day), installed);
    assert_eq!(since(&store, Curve::Routes, Period::Day), installed);
    for _ in 0..20 {
        store.now += DAY;
        store.insert(vec![entry(store.now, 7)]);
        store.refresh();
    }
    // Seven whole days, and the current one.
    for curve in [
        Curve::Routes,
        Curve::SlowRequests,
        Curve::NPlusOne,
        Curve::Exceptions,
    ] {
        let chart = store.chart(curve, None, Period::Week);
        assert_eq!(chart["retained_since"], chart["start"], "{curve:?}");
    }
    let oldest_day = store.now / DAY * DAY - 7 * DAY;
    let slow = since(&store, Curve::SlowRequests, Period::Month);
    assert_eq!(slow, oldest_day);
    let hour = installed / HOUR * HOUR;
    assert_eq!(since(&store, Curve::Routes, Period::Month), hour);
    // The losses follow the events.
    let routes = store.chart(Curve::Routes, None, Period::Month);
    assert_eq!(routes["events_since"], oldest_day);
    // Silent for so long that no event is left: the hours are still there.
    store.now += 8 * DAY;
    for _ in 0..8 {
        store.refresh();
    }
    assert!(store.files.days().unwrap().is_empty());
    assert_eq!(since(&store, Curve::Routes, Period::Month), hour);
    let slow = since(&store, Curve::SlowRequests, Period::Month);
    assert_eq!(slow, store.now);
}

#[test]
fn a_quarter_of_an_hour_stays_in_its_place_once_its_hour_is_computed() {
    let mut store = Store::new();
    let at = THIS_HOUR - 15 * MINUTE;
    // The second minute is quieter: the points follow the time, not the number of calls.
    let failed = [60, 60, 120].map(|seconds| Event {
        status: 500,
        ..entry(at + seconds, 7)
    });
    store.insert(failed.into());
    store.insert(vec![query(at + 60, 9)]);
    for _ in 0..2 {
        let points = |curve, key, period| store.points(curve, key, period);
        assert_eq!(points(Curve::Routes, None, Period::Day), [(at, 3, 3)]);
        assert_eq!(points(Curve::Routes, Some(7), Period::Day), [(at, 3, 3)]);
        assert_eq!(points(Curve::Queries, None, Period::Day)[0].0, at);
        // Together, the queries have no 95th percentile.
        let percentile = |key| store.chart(Curve::Queries, key, Period::Day)["points"][0][3].take();
        assert_eq!(percentile(None), Value::Null);
        near(&percentile(Some(9)), 1000.0);
        let minutes = [(at + 60, 2, 2), (at + 120, 1, 1)];
        assert_eq!(points(Curve::Routes, None, Period::Hour), minutes);
        store.refresh();
    }
}

#[test]
fn a_month_of_events_can_be_read_when_all_its_days_are_kept() {
    let store = Store::new();
    for ago in 0..=30 {
        store.files.write_day(NOW / DAY - ago).unwrap();
    }
    assert!(store.list_of(List::SlowRequests, Period::Month).is_empty());
}
