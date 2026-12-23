//! What Veille knows since its launch, with the clock of the machine.
use super::{super::Storage, *};
use crate::{clock::now, ingest::BatchStore};
use std::fs;

async fn receive(storage: &Storage, content: Envelope) {
    let batch = QueuedBatch::new(Envelope {
        sender: 3,
        sequence: 1,
        ..content
    });
    storage.insert(vec![Arc::new(batch)]).await.unwrap();
}

#[tokio::test]
async fn the_hours_are_read_even_after_a_start_that_could_not_compute_them() {
    let folder = tempfile::tempdir().unwrap();
    let files = Files::open(folder.path().into()).unwrap();
    let today = folder.path().join(format!("days/{}.db", now() / DAY));
    fs::write(today, [0x55; 8192]).unwrap();
    let storage = Storage::open(folder.path().into(), RETENTION_DAYS).unwrap();
    let events = vec![entry(now() - 3 * HOUR, 7)];
    let content = Envelope {
        events,
        ..Envelope::default()
    };
    receive(&storage, content).await;
    storage.refresh().await.unwrap();
    // Only the hours still know this entry.
    for day in files.days().unwrap() {
        files.remove(day).unwrap();
    }
    let chart = storage.chart(Curve::Routes, Some(7), Period::Week).await;
    let chart = to_json(chart.unwrap());
    let calls = chart["points"].as_array().unwrap().iter();
    let calls = calls.map(|point| point[1].as_u64().unwrap());
    assert_eq!(calls.sum::<u64>(), 1);
}

#[tokio::test]
async fn a_screen_does_without_the_finished_day_that_it_cannot_read() {
    let mut store = Store::new();
    store.now = now() - DAY;
    store.insert(vec![refusal(store.now), refusal(store.now)]);
    let storage = Storage::open(store.folder.path().into(), RETENTION_DAYS).unwrap();
    store.damage(store.now / DAY, "failure");
    let rows = storage.list(List::Exceptions, Period::Week).await;
    assert!(rows.unwrap().is_empty());
}

#[tokio::test]
async fn what_happened_before_the_launch_proves_nothing() {
    let folder = tempfile::tempdir().unwrap();
    let open = || Storage::open(folder.path().into(), RETENTION_DAYS).unwrap();
    let ago = |hours| now() - hours * HOUR;
    // A run is missing between both, and the one expected two hours ago did not come.
    let runs: [(_, &[_]); 2] = [
        (ago(6), &[("night", ago(5))]),
        (ago(4), &[("night", ago(2))]),
    ];
    let content = Envelope {
        schedules: schedules(&runs),
        ..Envelope::default()
    };
    receive(&open(), content).await;
    let storage = open();
    storage.track_issues().await.unwrap();
    assert!(storage.issues(State::Todo).await.unwrap().is_empty());
    assert!(!storage.write_alerts(vec!["test"]).await.unwrap());
}
