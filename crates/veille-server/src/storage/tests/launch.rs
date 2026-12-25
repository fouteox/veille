//! What Veille knows since its launch, with the clock of the machine.
use super::{super::Applications, *};
use crate::{clock::now, ingest::BatchStore};
use std::fs;

async fn receive(applications: &Applications, share: Share) {
    let batch = QueuedBatch::new(Envelope {
        sender: 3,
        sequence: 1,
        shares: vec![share],
        ..Envelope::default()
    });
    applications.insert(vec![Arc::new(batch)]).await.unwrap();
}

#[tokio::test]
async fn the_hours_are_read_even_after_a_start_that_could_not_compute_them() {
    let folder = tempfile::tempdir().unwrap();
    let files = Files::open(folder.path().into()).unwrap();
    let today = folder.path().join(format!("days/{}.db", now() / DAY));
    fs::write(today, [0x55; 8192]).unwrap();
    let applications = Applications::open(folder.path().into(), RETENTION_DAYS).unwrap();
    let storage = applications.first();
    receive(&applications, vec![entry(now() - 3 * HOUR, 7)].into()).await;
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
    let applications = Applications::open(store.folder.path().into(), RETENTION_DAYS).unwrap();
    let storage = applications.first();
    store.damage(store.now / DAY, "failure");
    let rows = storage.list(List::Exceptions, Period::Week).await;
    assert!(rows.unwrap().is_empty());
}

#[tokio::test]
async fn what_happened_before_the_launch_proves_nothing() {
    let folder = tempfile::tempdir().unwrap();
    let open = || Applications::open(folder.path().into(), RETENTION_DAYS).unwrap();
    let ago = |hours| now() - hours * HOUR;
    // A run is missing between both, and the one expected two hours ago did not come.
    let runs: [(_, &[_]); 2] = [
        (ago(6), &[("night", ago(5))]),
        (ago(4), &[("night", ago(2))]),
    ];
    let content = Share {
        schedules: schedules(&runs),
        ..Share::default()
    };
    receive(&open(), content).await;
    let applications = open();
    let storage = applications.first();
    storage.track_issues().await.unwrap();
    assert!(storage.issues(State::Todo).await.unwrap().issues.is_empty());
    assert!(
        !storage
            .write_alerts(vec!["test"], false, None)
            .await
            .unwrap()
    );
}
