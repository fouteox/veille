//! Several applications in the same Veille.
use super::{
    super::{Applications, applications::Application},
    *,
};
use crate::{
    alerts::{Outbox, Place},
    clock::{now, now_us},
    ingest::{Admission, BatchStore, Intake},
    protocol::{Loss, Losses, STORAGE_RETRY},
};
use rusqlite::Connection;
use std::{fs, path::Path, time::Duration};
use tokio::time::sleep;

fn open(folder: &Path) -> Applications {
    Applications::open(folder.into(), RETENTION_DAYS).unwrap()
}

fn share(application: &str, events: Vec<Event>) -> Share {
    Share {
        application: application.into(),
        events,
        ..Share::default()
    }
}

fn batch(sequence: u64, shares: Vec<Share>) -> Arc<QueuedBatch> {
    Arc::new(QueuedBatch::new(Envelope {
        sender: 3,
        sequence,
        shares,
        ..Envelope::default()
    }))
}

/// An error that opens an issue.
fn failing(application: &str) -> Share {
    share(application, vec![refusal(now() - 1)])
}

async fn send(applications: &Applications, sequence: u64, shares: Vec<Share>) {
    let batches = vec![batch(sequence, shares)];
    applications.insert(batches).await.unwrap();
}

/// The file of the day of this application refuses every write, until `REPAIR`.
fn break_down(folder: &Path, id: u32) -> Connection {
    let folder = match id {
        1 => folder.to_owned(),
        _ => folder.join(format!("applications/{id}")),
    };
    let day = Connection::open(folder.join(format!("days/{}.db", now() / DAY))).unwrap();
    let refuse =
        "CREATE TRIGGER refuse BEFORE INSERT ON sender BEGIN SELECT RAISE(ABORT, 'no'); END;
         CREATE TRIGGER refuse_loss BEFORE INSERT ON loss BEGIN SELECT RAISE(ABORT, 'no'); END";
    day.execute_batch(refuse).unwrap();
    day
}

const REPAIR: &str = "DROP TRIGGER refuse; DROP TRIGGER refuse_loss";

/// A request of each of these applications.
fn visits(names: &[&str]) -> Vec<Share> {
    let visit = |name: &&str| share(name, vec![entry(now(), 7)]);
    names.iter().map(visit).collect()
}

/// A relay that sends a batch every five seconds to a Veille that runs.
struct Relay {
    intake: Intake,
    sequence: u64,
}

impl Relay {
    async fn start(applications: &Arc<Applications>) -> Self {
        let (intake, writer) = Intake::with_writer(applications.clone(), 1);
        tokio::spawn(writer);
        intake.recognize(3).await.unwrap();
        let sequence = applications.last_batch(3).await.unwrap();
        Self { intake, sequence }
    }

    async fn admit(&mut self, shares: Vec<Share>, losses: Losses) {
        self.sequence += 1;
        let envelope = Envelope {
            sender: 3,
            sequence: self.sequence,
            losses,
            shares,
        };
        assert_eq!(self.intake.admit(envelope), Ok(Admission::Admitted));
        sleep(Duration::from_secs(5)).await;
    }

    /// Each batch holds a request of each application.
    async fn send_for(&mut self, seconds: u64, names: &[&str]) {
        for _ in 0..seconds / 5 {
            self.admit(visits(names), vec![]).await;
        }
    }

    /// Stored, then lost.
    async fn totals(&self) -> (u64, u64) {
        sleep(Duration::from_secs(20)).await;
        let totals = *self.intake.counters.borrow();
        (totals.stored, totals.failed)
    }
}

/// Each reason of the losses, with its events.
async fn losses(applications: &Applications) -> Vec<serde_json::Value> {
    let losses = applications.first().list(List::Losses, Period::Day).await;
    pick_all(&to_rows(losses.unwrap()), ["reason", "events"])
}

/// The number and the name of each application, with the requests that it received.
async fn received(applications: &Applications) -> Vec<(u32, String, u64)> {
    let mut received = Vec::new();
    for storage in applications.all() {
        let routes = storage.list(List::Routes, Period::Day).await.unwrap();
        let hits = to_rows(routes)
            .iter()
            .map(|row| row["hits"].as_u64().unwrap())
            .sum();
        received.push((storage.id, storage.name().to_string(), hits));
    }
    received
}

fn expected(applications: &[(u32, &str, u64)]) -> Vec<(u32, String, u64)> {
    let applications = applications.iter();
    applications
        .map(|(id, name, hits)| (*id, (*name).to_owned(), *hits))
        .collect()
}

#[tokio::test]
async fn each_application_has_its_own_events_even_after_a_restart() {
    let folder = tempfile::tempdir().unwrap();
    let applications = open(folder.path());
    let visits = |count| vec![entry(now(), 7); count];
    send(
        &applications,
        1,
        vec![share("Shop", visits(2)), share("Blog", visits(3))],
    )
    .await;
    send(&applications, 2, vec![share("Blog", visits(1))]).await;
    let all = expected(&[(1, "Shop", 2), (2, "Blog", 4)]);
    assert_eq!(received(&applications).await, all);
    drop(applications);
    let applications = open(folder.path());
    assert_eq!(received(&applications).await, all);
    send(
        &applications,
        3,
        vec![share("Admin", visits(1)), share("Blog", visits(1))],
    )
    .await;
    let all = expected(&[(1, "Shop", 2), (2, "Blog", 5), (3, "Admin", 1)]);
    assert_eq!(received(&applications).await, all);
}

#[tokio::test]
async fn an_application_is_known_to_have_sent_something_from_its_first_event() {
    let folder = tempfile::tempdir().unwrap();
    let applications = open(folder.path());
    let received = async || applications.list().await[0].received;
    assert!(!received().await);
    // The losses that a relay counts are not those of an application.
    let losses = Envelope {
        sender: 3,
        sequence: 1,
        losses: vec![(Loss::Agent, 1)],
        ..Envelope::default()
    };
    let losses = Arc::new(QueuedBatch::new(losses));
    applications.insert(vec![losses]).await.unwrap();
    assert!(!received().await);
    send(&applications, 2, vec![share("", vec![entry(now(), 7)])]).await;
    assert!(received().await);
}

#[tokio::test]
async fn the_first_name_takes_over_what_had_none() {
    let folder = tempfile::tempdir().unwrap();
    let applications = open(folder.path());
    let visit = |name| share(name, vec![entry(now(), 7)]);
    send(&applications, 1, vec![visit("")]).await;
    assert_eq!(received(&applications).await, expected(&[(1, "", 1)]));
    send(&applications, 2, vec![visit("Shop")]).await;
    // A process that still runs the package of before.
    send(&applications, 3, vec![visit(""), visit("Blog")]).await;
    let all = expected(&[(1, "Shop", 3), (2, "Blog", 1)]);
    assert_eq!(received(&applications).await, all);
}

#[tokio::test]
async fn the_data_of_a_version_that_followed_one_application_is_kept() {
    let folder = tempfile::tempdir().unwrap();
    // The files of Veille 0.2.0.
    let mut store = Store::new();
    store.now = now();
    store.insert(vec![refusal(now() - 1)]);
    store.track();
    store.downgrade(2);
    let from = store.folder.path().to_owned();
    fs::create_dir(folder.path().join("days")).unwrap();
    let day = format!("days/{}.db", now() / DAY);
    for name in ["veille.db", &day] {
        fs::copy(from.join(name), folder.path().join(name)).unwrap();
        let journal = format!("{name}-wal");
        fs::copy(from.join(&journal), folder.path().join(journal)).unwrap();
    }

    let applications = open(folder.path());
    send(&applications, 9, vec![failing("Shop")]).await;
    applications.first().track_issues().await.unwrap();
    assert_eq!(received(&applications).await, expected(&[(1, "Shop", 2)]));
    let issues = applications.first().issues(State::Todo).await.unwrap();
    assert_eq!(pick_all(&to_rows(issues.issues), ["hits"]), [json!([2])]);
}

#[tokio::test]
async fn a_write_that_failed_for_one_application_is_finished_without_doubling_the_others() {
    let folder = tempfile::tempdir().unwrap();
    let applications = open(folder.path());
    send(&applications, 1, visits(&NAMES)).await;
    let admin = break_down(folder.path(), 3);
    let write = async || applications.insert(vec![batch(2, visits(&NAMES))]).await;
    let error = format!("{:#}", write().await.unwrap_err());
    assert!(error.contains("applications/3: no"), "{error}");
    // A relay keeps this batch until every application has its share.
    assert_eq!(applications.last_batch(3).await.unwrap(), 1);
    admin.execute_batch(REPAIR).unwrap();
    for _ in 0..2 {
        write().await.unwrap();
    }
    assert_eq!(applications.last_batch(3).await.unwrap(), 2);
    let all = expected(&[(1, "Shop", 2), (2, "Blog", 2), (3, "Admin", 2)]);
    assert_eq!(received(&applications).await, all);
}

const NAMES: [&str; 3] = ["Shop", "Blog", "Admin"];

#[tokio::test(start_paused = true)]
async fn an_application_that_cannot_be_written_takes_nothing_from_the_others() {
    for broken in [1, 2] {
        let folder = tempfile::tempdir().unwrap();
        let applications = Arc::new(open(folder.path()));
        send(&applications, 1, visits(&NAMES)).await;
        let day = break_down(folder.path(), broken);
        let mut relay = Relay::start(&applications).await;
        let others = [NAMES[2 - broken as usize], "Admin"];
        // Ten minutes. Some batches only hold events of the broken one, or nothing from it.
        for n in 0..120 {
            let names = match n % 4 {
                0 => &NAMES,
                1 => &NAMES[broken as usize - 1..][..1],
                _ => &others[..],
            };
            let lost = (n == 60).then_some((Loss::Agent, 7));
            relay.admit(visits(names), lost.into_iter().collect()).await;
            assert!(n == 0 || relay.intake.counters.borrow().is_failing, "{n}");
        }
        // Nothing waits behind it any more.
        assert_eq!(relay.totals().await, (180, 60), "{broken}");
        day.execute_batch(REPAIR).unwrap();
        relay.admit(visits(&NAMES), vec![]).await;
        assert_eq!(relay.totals().await, (183, 60), "{broken}");
        assert!(!relay.intake.counters.borrow().is_failing);
        let hits = |id| if id == broken { 2 } else { 92 };
        let all = [(1, "Shop", hits(1)), (2, "Blog", hits(2)), (3, "Admin", 92)];
        assert_eq!(received(&applications).await, expected(&all));
        let lost = [json!(["storage", 60]), json!(["agent", 7])];
        assert_eq!(losses(&applications).await, lost);
    }
}

#[tokio::test(start_paused = true)]
async fn an_application_that_cannot_be_created_takes_nothing_from_the_others() {
    let folder = tempfile::tempdir().unwrap();
    let applications = Arc::new(open(folder.path()));
    let mut relay = Relay::start(&applications).await;
    let obstacle = folder.path().join("applications");
    fs::write(&obstacle, "").unwrap();
    relay.send_for(450, &NAMES).await;
    assert_eq!(relay.totals().await, (90, 180));
    fs::remove_file(obstacle).unwrap();
    relay.send_for(5, &NAMES).await;
    assert_eq!(relay.totals().await, (93, 180));
    let all = [(1, "Shop", 91), (2, "Blog", 1), (3, "Admin", 1)];
    assert_eq!(received(&applications).await, expected(&all));
    assert_eq!(losses(&applications).await, [json!(["storage", 180])]);
}

#[tokio::test(start_paused = true)]
async fn applications_that_fail_together_lose_nothing_when_one_recovers_first() {
    let folder = tempfile::tempdir().unwrap();
    let applications = Arc::new(open(folder.path()));
    send(&applications, 1, visits(&NAMES)).await;
    let days = [1, 2, 3].map(|id| break_down(folder.path(), id));
    let mut relay = Relay::start(&applications).await;
    relay.send_for(190, &NAMES).await;
    for day in days {
        day.execute_batch(REPAIR).unwrap();
        relay.send_for(5, &NAMES).await;
    }
    assert_eq!(relay.totals().await, (123, 0));
}

#[tokio::test(start_paused = true)]
async fn a_short_failure_loses_nothing_next_to_a_long_one() {
    let folder = tempfile::tempdir().unwrap();
    let applications = Arc::new(open(folder.path()));
    send(&applications, 1, visits(&NAMES)).await;
    let blog = break_down(folder.path(), 2);
    let mut relay = Relay::start(&applications).await;
    relay.send_for(170, &NAMES).await;
    let admin = break_down(folder.path(), 3);
    relay.send_for(20, &NAMES).await;
    admin.execute_batch(REPAIR).unwrap();
    relay.send_for(60, &NAMES).await;
    assert_eq!(relay.totals().await, (100, 50));
    assert!(relay.intake.counters.borrow().is_failing);
    // It sends nothing any more, so nothing is lost any more.
    sleep(STORAGE_RETRY).await;
    assert!(!relay.intake.counters.borrow().is_failing);
    // Later, the others wait for it again.
    relay.send_for(60, &NAMES).await;
    blog.execute_batch(REPAIR).unwrap();
    assert_eq!(relay.totals().await, (136, 50));
}

#[tokio::test(start_paused = true)]
async fn what_is_written_before_a_failure_is_not_counted_as_lost() {
    let folder = tempfile::tempdir().unwrap();
    let applications = Arc::new(open(folder.path()));
    send(&applications, 1, visits(&NAMES)).await;
    let _blog = break_down(folder.path(), 2);
    let mut relay = Relay::start(&applications).await;
    relay.send_for(5, &NAMES).await;
    // It already has its share of the batch that waits for the other one.
    let _admin = break_down(folder.path(), 3);
    sleep(STORAGE_RETRY).await;
    assert_eq!(relay.totals().await, (2, 1));
}

#[tokio::test]
async fn a_relay_learns_that_a_batch_is_stored_whatever_its_application() {
    let folder = tempfile::tempdir().unwrap();
    let applications = open(folder.path());
    send(&applications, 1, vec![failing("Shop")]).await;
    send(&applications, 2, vec![failing("Blog")]).await;
    assert_eq!(applications.last_batch(3).await.unwrap(), 2);
}

#[tokio::test]
async fn beyond_the_limit_the_events_of_a_new_application_are_counted_as_lost() {
    let folder = tempfile::tempdir().unwrap();
    let applications = Arc::new(open(folder.path()));
    let (intake, writer) = Intake::with_writer(applications.clone(), 1);
    tokio::spawn(writer);
    let names = (0..52).map(|n| format!("App {n}"));
    let shares = names.map(|name| share(&name, vec![entry(now(), 7); 2]));
    let envelope = Envelope {
        sender: 3,
        sequence: 1,
        losses: vec![(Loss::Refused, 5)],
        shares: shares.collect(),
    };
    intake.recognize(3).await.unwrap();
    assert_eq!(intake.admit(envelope.clone()), Ok(Admission::Admitted));
    let mut counters = intake.counters.subscribe();
    let settled = counters.wait_for(|totals| totals.stored > 0).await;
    let totals = *settled.unwrap();
    assert_eq!(
        (totals.accepted, totals.stored, totals.failed),
        (104, 100, 4)
    );
    // Written again after a doubt, it is not counted twice.
    let again = Arc::new(QueuedBatch::new(envelope));
    applications.insert(vec![again]).await.unwrap();
    assert_eq!(applications.all().len(), 50);
    assert_eq!(losses(&applications).await, [json!(["refused", 9])]);
}

#[tokio::test]
async fn an_application_without_any_data_left_disappears() {
    let folder = tempfile::tempdir().unwrap();
    let applications = open(folder.path());
    for (sequence, name) in (1..).zip(["Shop", "Old", "Hours", "Issues", "Recent"]) {
        send(&applications, sequence, vec![failing(name)]).await;
    }
    let schedule = Schedule {
        start_us: now() * 1_000_000,
        tasks: vec![("backup".into(), 0)],
    };
    let nightly = Share {
        application: "Scheduler".into(),
        schedules: vec![schedule],
        ..Share::default()
    };
    send(&applications, 6, vec![nightly]).await;
    applications.all()[3].track_issues().await.unwrap();
    drop(applications);
    let file = |id, name: &str| folder.path().join(format!("applications/{id}/{name}"));
    // The days have expired: nothing is left, or only an hour, or only an issue.
    for id in [2, 3, 4] {
        fs::remove_dir_all(file(id, "days")).unwrap();
    }
    let hours = Connection::open(file(3, "veille.db")).unwrap();
    let hour = "INSERT INTO hour VALUES (1, ?1, 7, 1, 0, 1, 0, 1, 0, x'')";
    hours.execute(hour, [now() / HOUR * HOUR - DAY]).unwrap();
    drop(hours);
    // Its creation was interrupted.
    fs::create_dir(folder.path().join("applications/9")).unwrap();
    let names = open(folder.path()).all().into_iter();
    let names = names.map(|storage| storage.name().to_string());
    assert_eq!(
        names.collect::<Vec<_>>(),
        ["Shop", "Hours", "Issues", "Recent", "Scheduler"]
    );
    assert!(!folder.path().join("applications/2").exists());
    assert!(!folder.path().join("applications/9").exists());
}

#[tokio::test]
async fn the_number_of_an_application_that_is_gone_is_never_given_again() {
    let folder = tempfile::tempdir().unwrap();
    let other = |id: u32| folder.path().join(format!("applications/{id}"));
    let applications = open(folder.path());
    let shares = ["Shop", "Blog", "Forum"].map(failing).to_vec();
    send(&applications, 1, shares).await;
    drop(applications);
    // Removed by hand, as docs/maintenance.md says.
    fs::remove_dir_all(other(3)).unwrap();
    let applications = open(folder.path());
    // The number of the new one cannot be kept at first: the previous one stays.
    let obstacle = folder.path().join("applications/last.tmp");
    fs::create_dir(&obstacle).unwrap();
    let wiki = || vec![batch(2, vec![failing("Wiki")])];
    applications.insert(wiki()).await.unwrap_err();
    fs::remove_dir(&obstacle).unwrap();
    applications.insert(wiki()).await.unwrap();
    drop(applications);
    assert!(!other(3).exists() && other(4).exists());
    // Veille 0.8 did not keep the last number, and nothing is left of this application at the next start.
    fs::remove_file(folder.path().join("applications/last")).unwrap();
    fs::remove_dir_all(other(4)).unwrap();
    fs::create_dir(other(4)).unwrap();
    // Its folder stays as long as its number is not kept elsewhere.
    fs::create_dir(&obstacle).unwrap();
    assert!(open(folder.path()).get(4).is_some());
    fs::remove_dir(&obstacle).unwrap();
    let applications = open(folder.path());
    assert!(!other(4).exists());
    send(&applications, 3, vec![failing("News")]).await;
    assert!(applications.get(4).is_none() && applications.get(5).is_some());
}

#[tokio::test]
async fn an_alert_names_its_application_when_there_are_several() {
    let folder = tempfile::tempdir().unwrap();
    let applications = open(folder.path());
    let subjects = async |several| {
        for storage in applications.all() {
            storage.track_issues().await.unwrap();
            let written = storage.write_alerts(vec!["test"], several, None).await;
            written.unwrap();
        }
        let mut subjects = Vec::new();
        while let Some(message) = applications
            .next_alert("test", Place::default())
            .await
            .unwrap()
        {
            applications.alert_sent(&message).await.unwrap();
            subjects.push(message.subject);
        }
        subjects.sort_unstable();
        subjects
    };
    send(&applications, 1, vec![failing("Shop")]).await;
    assert_eq!(subjects(false).await, ["an issue needs your attention"]);
    let blogs = ["Blog", "Le café de l'été"].map(failing);
    send(&applications, 2, blogs.to_vec()).await;
    assert_eq!(
        subjects(true).await,
        [
            "[Blog] an issue needs your attention",
            "[Le café de l'été] an issue needs your attention"
        ]
    );
    let listed = applications.list().await;
    let listed = listed
        .iter()
        .map(|Application { id, todo, .. }| (*id, *todo));
    assert_eq!(listed.collect::<Vec<_>>(), [(1, 1), (2, 1), (3, 1)]);
}

#[tokio::test]
async fn the_messages_of_every_application_make_a_single_queue() {
    let folder = tempfile::tempdir().unwrap();
    let applications = open(folder.path());
    let shares = ["Shop", "Blog", "Admin"].map(failing);
    send(&applications, 1, shares.to_vec()).await;
    for storage in applications.all() {
        storage.track_issues().await.unwrap();
        let written = storage.write_alerts(vec!["test"], true, None).await;
        written.unwrap();
    }
    // Often written in the same second, with the same number in each application.
    let mut after = Place::default();
    let mut met = Vec::new();
    while let Some(message) = applications.next_alert("test", after).await.unwrap() {
        after = message.place();
        met.push(message.application);
    }
    assert_eq!(met, [1, 2, 3]);
}

#[tokio::test]
async fn the_events_of_an_application_outlive_its_name() {
    let folder = tempfile::tempdir().unwrap();
    let applications = open(folder.path());
    send(&applications, 1, vec![failing("Shop"), failing("Blog")]).await;
    drop(applications);
    // What a failing disk can leave.
    fs::write(folder.path().join("applications/2/veille.db"), "").unwrap();
    let all = expected(&[(1, "Shop", 1), (2, "", 1)]);
    assert_eq!(received(&open(folder.path())).await, all);
}

#[tokio::test]
async fn an_unreadable_application_hides_nothing_of_the_others() {
    let folder = tempfile::tempdir().unwrap();
    let applications = open(folder.path());
    send(&applications, 1, vec![failing("Shop"), failing("Blog")]).await;
    for storage in applications.all() {
        storage.track_issues().await.unwrap();
        let alerts = storage.write_alerts(vec!["test"], true, None).await;
        alerts.unwrap();
    }
    fs::write(folder.path().join("applications/2/veille.db"), "damaged").unwrap();
    let listed = applications.list().await.into_iter();
    let listed = listed.map(|Application { name, todo, .. }| (name, todo));
    assert_eq!(
        listed.collect::<Vec<_>>(),
        [("Shop".into(), 1), ("Blog".into(), 0)]
    );
    let alert = applications
        .next_alert("test", Place::default())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(alert.subject, "[Shop] an issue needs your attention");
    applications.alert_sent(&alert).await.unwrap();
    // The channel tries again later.
    assert!(
        applications
            .next_alert("test", Place::default())
            .await
            .is_err()
    );
}

#[tokio::test]
async fn an_unreadable_day_of_an_application_does_not_stop_the_start() {
    let folder = tempfile::tempdir().unwrap();
    let applications = open(folder.path());
    send(&applications, 1, vec![failing("Shop"), failing("Blog")]).await;
    drop(applications);
    // Neither a database nor something that Veille can rename or read.
    let day = format!("applications/2/days/{}.db", now() / DAY - 1);
    fs::create_dir(folder.path().join(day)).unwrap();
    let names = open(folder.path()).all().into_iter();
    let names = names.map(|storage| storage.name().to_string());
    assert_eq!(names.collect::<Vec<_>>(), ["Shop", "Blog"]);
}

#[tokio::test]
async fn a_click_separates_the_errors_of_its_second() {
    let folder = tempfile::tempdir().unwrap();
    let applications = open(folder.path());
    let storage = applications.first();
    let fails = async |sequence| {
        let error = Event {
            start_us: now_us(),
            ..refusal(0)
        };
        send(&applications, sequence, vec![share("Shop", vec![error])]).await;
    };
    let todo = async || {
        storage.track_issues().await.unwrap();
        applications.list().await[0].todo
    };
    fails(1).await;
    assert_eq!(todo().await, 1);
    fails(2).await;
    assert!(storage.choose(1, Choice::Resolved).await.unwrap());
    assert_eq!(todo().await, 0);
    fails(3).await;
    assert_eq!(todo().await, 1);
}

#[tokio::test]
async fn an_issue_drawn_at_the_start_stays() {
    let folder = tempfile::tempdir().unwrap();
    send(&open(folder.path()), 1, vec![failing("Shop")]).await;
    let applications = open(folder.path());
    applications.first().track_issues().await.unwrap();
    assert_eq!(applications.list().await[0].todo, 1);
}
