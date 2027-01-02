//! What survives a replay, a failure, a late event, an expired day and a broken disk.
use super::{
    super::{
        files::{reserve, volume},
        writer::last_batch,
    },
    *,
};
use crate::protocol::Loss;
use std::{
    cell::Cell,
    fs::{self, Permissions},
    mem,
    os::unix::fs::PermissionsExt,
    path::Path,
    sync::atomic::Ordering,
};

#[test]
fn a_replayed_batch_is_written_once_and_known_after_a_restart() {
    let mut store = Store::new();
    let batch = |sequence, losses| Envelope {
        sender: u64::MAX,
        sequence,
        losses,
        shares: vec![vec![entry(NOW, 7)].into()],
    };
    let losses = vec![(Loss::Agent, 5), (Loss::Storage, 2)];
    for _ in 0..2 {
        store.send(vec![batch(1, vec![]), batch(2, losses.clone())]);
    }
    assert_eq!(store.list(List::Routes)[0]["hits"], 2);
    assert_eq!(
        pick_all(&store.list(List::Losses), ["reason", "events", "last_seen"]),
        [
            json!(["agent", 5, "2024-10-04T10:30:00Z"]),
            json!(["storage", 2, "2024-10-04T10:30:00Z"])
        ]
    );
    // Older losses, written afterwards, count too.
    store.now += 60;
    store.send(vec![Envelope {
        shares: vec![],
        ..batch(1, vec![(Loss::Agent, 1)])
    }]);
    assert_eq!(
        pick(&store.list(List::Losses)[0], ["events", "last_seen"]),
        json!([6, "2024-10-04T10:31:00Z"])
    );

    let last = |store: &Store, sender| last_batch(&store.files, store.now, sender).unwrap();
    assert_eq!((last(&store, u64::MAX), last(&store, 4)), (2, 0));
    // The next day, a relay can still send a batch of the day before again.
    store.now += DAY;
    assert_eq!(last(&store, u64::MAX), 2);

    // An absurd count does not prevent from reading the others, nor from adding what the server itself loses.
    let absurd = |sequence| {
        batch(
            sequence,
            vec![(Loss::Relay, u64::MAX >> 1), (Loss::Relay, 1)],
        )
    };
    store.send(vec![absurd(3), absurd(4)]);
    assert_eq!(store.list(List::Losses)[0]["events"], i64::MAX);
}

#[test]
fn a_write_tried_again_after_midnight_is_not_doubled() {
    let mut store = Store::new();
    let losses = vec![(Loss::Agent, 5)];
    let batches = [Arc::new(QueuedBatch::new(Envelope {
        losses,
        ..queued(1, 1).envelope.clone()
    }))];
    store.write(NOW, &batches).unwrap();
    store.now += DAY;
    // By the same process, then after a restart.
    for _ in 0..2 {
        store.write(store.now, &batches).unwrap();
        store.writer = Writer::open(&store.files, store.now).unwrap();
    }
    assert_eq!(store.list_of(List::Routes, Period::Week)[0]["hits"], 1);
    assert_eq!(store.list_of(List::Losses, Period::Week)[0]["events"], 5);
    store.write(store.now, &[queued(2, 1)]).unwrap();
    assert_eq!(store.list_of(List::Routes, Period::Week)[0]["hits"], 2);
}

fn queued(sequence: u64, events: usize) -> Arc<QueuedBatch> {
    Arc::new(QueuedBatch::new(Envelope {
        sender: 3,
        sequence,
        shares: vec![vec![entry(NOW, 7); events].into()],
        ..Envelope::default()
    }))
}

#[test]
fn a_failed_write_leaves_nothing() {
    let mut store = Store::new();
    store.insert(vec![entry(NOW, 7)]);
    let batches = [queued(2, 1), queued(3, 1)];
    let other = store.files.write_day(NOW / DAY).unwrap();
    other
        .execute_batch(
            "CREATE TRIGGER disk_full BEFORE INSERT ON sender WHEN NEW.sequence = 3
             BEGIN SELECT RAISE(ABORT, 'disk full'); END",
        )
        .unwrap();
    let written = store.write(NOW, &batches);
    assert!(written.is_err());
    // The file is not at fault: it stays, with what it already has.
    assert_eq!(store.list(List::Routes)[0]["hits"], 1);
    other.execute_batch("DROP TRIGGER disk_full").unwrap();
    store.write(NOW, &batches).unwrap();
    assert_eq!(store.list(List::Routes)[0]["hits"], 3);
}

#[test]
fn a_day_that_cannot_be_removed_is_an_error() {
    let store = Store::new();
    let obstacle = store.folder.path().join("days/1.db");
    fs::create_dir(obstacle).unwrap();
    assert!(store.files.remove(1).is_err());
}

#[test]
fn hours_follow_late_events_and_outlive_their_minutes() {
    let mut store = Store::new();
    let at = THIS_HOUR - HOUR;
    let calls = |store: &Store| store.points(Curve::Routes, Some(7), Period::Month);
    let found = |calls| [(at / (6 * HOUR) * (6 * HOUR), calls, 0)];
    store.insert(vec![entry(at, 7); 3]);
    // Before any computation, then after.
    assert_eq!(calls(&store), found(3));
    store.refresh();
    assert_eq!(calls(&store), found(3));
    // One hour late, then one day.
    store.insert(vec![entry(at + 3599, 7)]);
    store.refresh();
    assert_eq!(calls(&store), found(4));
    store.now += DAY;
    store.insert(vec![entry(at + 60, 7)]);
    store.refresh();
    assert_eq!(calls(&store), found(5));

    // The first file expires, then the second one. The hour keeps its five calls.
    for days in [7, 1, 1] {
        store.now += days * DAY;
        store.refresh();
        assert_eq!(calls(&store), found(5));
    }
    assert!(store.files.days().unwrap().is_empty());
    let label = store.chart(Curve::Routes, Some(7), Period::Month)["label"].clone();
    assert_eq!(label, "GET /7");
    // A write creates the file of the day again, and the hour expires in turn.
    store.now = NOW + 91 * DAY;
    store.insert(vec![entry(store.now - 2 * HOUR, 8)]);
    store.refresh();
    assert_eq!(store.hours(7), 0);
    assert_eq!(store.list(List::Routes).len(), 1);
}

#[test]
fn hours_missed_during_a_long_stop_are_computed_before_their_minutes_expire() {
    let mut store = Store::new();
    // A job, in an hour without any request.
    store.insert(vec![job(entry(THIS_HOUR - 60, 5))]);
    // Stopped before the computation of the hour, launched again ten days later.
    store.now += 10 * DAY;
    store.refresh();
    assert!(store.files.days().unwrap().is_empty());
    assert_eq!(store.total(Curve::Jobs, None, Period::Month), 1);
}

#[test]
fn hours_expire_even_when_nothing_arrives_anymore() {
    let mut store = Store::new();
    let refused = Event {
        status: 404,
        ..entry(THIS_HOUR - 60, 7)
    };
    store.insert(vec![refused]);
    store.refresh();
    assert_eq!(store.hours(7), 2);
    store.now += 91 * DAY;
    store.refresh();
    assert_eq!(store.hours(7), 0);
}

#[test]
fn an_hour_waits_two_minutes_for_its_last_batches() {
    let mut store = Store::new();
    store.insert(vec![entry(THIS_HOUR - 60, 7)]);
    for (seconds, hours) in [(119, 0), (120, 1)] {
        store.now = THIS_HOUR + seconds;
        store.refresh();
        assert_eq!(store.hours(7), hours);
    }
}

#[test]
fn a_label_leaves_with_its_last_hour() {
    let mut store = Store::new();
    store.insert(vec![entry(THIS_HOUR - 60, 7), query(THIS_HOUR - 60, 9)]);
    store.refresh();
    for (days, labels) in [(10, 2), (91, 1)] {
        store.now = NOW + days * DAY;
        store.insert(vec![entry(store.now - 2 * HOUR, 7)]);
        store.now += 8 * DAY;
        store.refresh();
        let db = store.files.write_durable().unwrap();
        let count = db.query_row("SELECT count(*) FROM label", [], |row| row.get(0));
        assert_eq!(count, Ok(labels));
    }
}

#[test]
fn nothing_keeps_the_names_of_an_application_that_went_silent() {
    let mut store = Store::new();
    store.insert(vec![entry(THIS_HOUR - 60, 7)]);
    store.schedule(&[(NOW, &[("report", NOW + 60)])]);
    let names = |store: &mut Store| -> (u64, u64) {
        store.refresh();
        store.track();
        let db = store.files.read_durable().unwrap();
        let count = "SELECT (SELECT count(*) FROM label), (SELECT count(*) FROM schedule)";
        db.query_row(count, [], |row| row.try_into()).unwrap()
    };
    for (days, left) in [(0, (1, 1)), (8, (1, 1)), (90, (1, 1)), (91, (0, 0))] {
        store.now = NOW + days * DAY;
        assert_eq!(names(&mut store), left, "{days}");
    }
    // Those that an older Veille left behind, once it had no hour any more.
    let db = store.files.write_durable().unwrap();
    db.execute("INSERT INTO label VALUES (7, 'GET /7')", [])
        .unwrap();
    drop(db);
    assert_eq!(names(&mut store), (0, 0));
}

#[test]
fn a_stuck_clock_does_not_stop_the_hours() {
    let mut store = Store::new();
    for day in 0..40 {
        store.now = NOW + day * DAY;
        store.insert(vec![entry(NOW - HOUR, 7)]);
    }
    store.closed = hours::close_hours(&store.files, store.now).unwrap();
    assert_eq!(store.hours(7), 1);
}

/// What a failing disk leaves: noise, or an empty file.
const DAMAGES: [&[u8]; 2] = [&[0x55; 8192], &[]];

#[test]
fn a_damaged_day_is_set_aside_and_the_others_stay_readable() {
    for damage in DAMAGES {
        let mut store = Store::new();
        for day in (0..=3).rev() {
            store.now = NOW - day * DAY;
            store.insert(vec![entry(store.now - 2 * HOUR, 7)]);
        }
        let file = format!("days/{}.db", NOW / DAY - 2);
        let damaged = store.folder.path().join(file);
        fs::write(&damaged, damage).unwrap();
        // Launching Veille again must not fail because of it.
        Files::open(store.folder.path().into()).unwrap();
        store.refresh();
        assert!(!damaged.exists());
        let aside = fs::read(damaged.with_extension("db.damaged")).unwrap();
        assert_eq!(aside, damage);
        let rows = store.list_of(List::Routes, Period::Week);
        assert_eq!(rows[0]["hits"], 3);
    }
}

#[test]
fn an_expired_day_leaves_even_when_the_hours_cannot_be_computed() {
    let mut store = Store::new();
    store.insert(vec![entry(NOW, 7)]);
    store.now += 8 * DAY;
    store.insert(vec![entry(store.now, 7)]);
    let today = store.now / DAY;
    let file = store.folder.path().join(format!("days/{today}.db"));
    fs::write(file, DAMAGES[0]).unwrap();
    assert!(hours::refresh(&store.files, store.now, 7).is_err());
    assert_eq!(store.files.days().unwrap(), [today]);
}

#[test]
fn a_day_removed_or_damaged_while_it_is_written_starts_again() {
    let mut store = Store::new();
    store.insert(vec![entry(NOW, 7)]);
    store.files.remove(NOW / DAY).unwrap();
    store.insert(vec![entry(NOW, 7)]);
    assert_eq!(store.list(List::Routes)[0]["hits"], 1);

    // Unreadable from the start.
    for (sequence, damage) in [(9, DAMAGES[0]), (10, DAMAGES[1])] {
        store.files.remove(NOW / DAY).unwrap();
        let file = store.folder.path().join(format!("days/{}.db", NOW / DAY));
        fs::write(&file, damage).unwrap();
        store.writer = Writer::open(&store.files, NOW).unwrap();
        fs::remove_file(file.with_extension("db.damaged")).unwrap();
        let batches = [queued(sequence, 2)];
        store.write(NOW, &batches).unwrap();
        assert_eq!(store.list(List::Routes)[0]["hits"], 2);
    }

    // SQLite only sees it at the first write: the writer tries the batch again.
    store.damage(NOW / DAY, "label");
    store.writer = Writer::open(&store.files, NOW).unwrap();
    let batches = [queued(11, 3)];
    let mut write = || store.write(NOW, &batches);
    assert!(write().is_err());
    write().unwrap();
    assert_eq!(store.list(List::Routes)[0]["hits"], 3);
}

impl Store {
    /// Noise in place of the first page of this table.
    pub fn damage(&self, day: u64, table: &str) {
        let page = {
            let db = self.files.write_day(day).unwrap();
            db.execute_batch("PRAGMA wal_checkpoint(TRUNCATE)").unwrap();
            let page = "SELECT rootpage FROM sqlite_schema WHERE name = ?1";
            db.query_row(page, [table], |row| row.get::<_, usize>(0))
                .unwrap()
        };
        let path = self.folder.path().join(format!("days/{day}.db"));
        let mut bytes = fs::read(&path).unwrap();
        bytes[(page - 1) * 4096..page * 4096].fill(0x55);
        fs::write(&path, bytes).unwrap();
    }
}

#[test]
fn unreadable_senders_do_not_refuse_the_relays() {
    // Yesterday, then today after a restart: no write would find it if every relay is refused.
    for later in [DAY, 0] {
        let mut store = Store::new();
        store.insert(vec![entry(NOW, 7)]);
        store.damage(NOW / DAY, "sender");
        store.now += later;
        store.writer = Writer::open(&store.files, store.now).unwrap();
        assert_eq!(last_batch(&store.files, store.now, 3).unwrap(), 0);
        assert_eq!(store.files.days().unwrap(), [store.now / DAY]);
    }
}

#[test]
fn a_day_that_cannot_be_created_does_not_condemn_the_one_before() {
    let mut store = Store::new();
    store.insert(vec![entry(NOW, 7)]);
    let [today, tomorrow] = [NOW, NOW + DAY].map(|at| format!("days/{}", at / DAY));
    let obstacle = store.folder.path().join(tomorrow + ".tmp");
    fs::create_dir(&obstacle).unwrap();
    let batches = [queued(9, 1)];
    assert!(store.write(NOW + DAY, &batches).is_err());
    // The clock of the machine is set back.
    store.write(NOW, &batches).unwrap();
    assert!(store.folder.path().join(today + ".db").exists());
    assert_eq!(store.list(List::Routes)[0]["hits"], 2);
    // Once the file can be created, the writer goes on.
    fs::remove_dir(obstacle).unwrap();
    store.write(NOW + DAY, &batches).unwrap();
    assert_eq!(store.files.days().unwrap().len(), 2);
}

/// A backup copied back by another account. For root, every file can be written.
#[test]
fn a_day_is_written_again_once_its_rights_are_repaired() {
    let mut store = Store::new();
    store.insert(vec![entry(NOW, 7)]);
    let day = store.folder.path().join(format!("days/{}.db", NOW / DAY));
    let allow = |mode| fs::set_permissions(&day, Permissions::from_mode(mode)).unwrap();
    allow(0o444);
    store.writer = Writer::open(&store.files, NOW).unwrap();
    let batches = [queued(9, 1)];
    let _ = store.write(NOW, &batches);
    allow(0o600);
    store.write(NOW, &batches).unwrap();
    assert_eq!(store.list(List::Routes)[0]["hits"], 2);
}

#[test]
fn a_damaged_durable_file_does_not_stop_the_events_of_the_next_day() {
    for damage in DAMAGES {
        let mut store = Store::new();
        store.insert(vec![entry(NOW, 7)]);
        fs::write(store.folder.path().join("veille.db"), damage).unwrap();
        store.write(NOW + DAY, &[queued(2, 1)]).unwrap();
        let db = store.files.read_day(NOW / DAY + 1).unwrap();
        let count = db.query_row("SELECT count(*) FROM entry", [], |row| row.get(0));
        assert_eq!(count, Ok(1));
    }
}

#[test]
fn a_write_never_takes_the_last_room_of_the_machine() {
    let mut store = Store::new();
    store.insert(vec![entry(NOW, 7)]);
    let kept_free = mem::replace(&mut store.files.kept_free, u128::MAX);
    let batches = [queued(2, 1)];
    let refused = store.write(NOW, &batches);
    assert!(!store.files.has_room_for_lines());
    assert!(refused.unwrap_err().to_string().contains("free"));
    assert_eq!(store.list(List::Routes)[0]["hits"], 1);
    // The expired days still leave: they are what gives the room back.
    let later = NOW + 8 * DAY;
    hours::refresh(&store.files, later, RETENTION_DAYS).unwrap();
    assert!(store.files.days().unwrap().is_empty());
    store.files.kept_free = kept_free;
    store.write(later, &batches).unwrap();
    assert!(store.files.has_room_for_lines());
}

#[test]
fn the_log_leaves_room_to_the_errors_until_a_day_expires() {
    let mut store = Store::new();
    let (_, free) = volume(store.folder.path()).unwrap();
    for (kept_free, has_room) in [(free / 4, false), (free / 6, true)] {
        store.files.kept_free = kept_free;
        store.files.ensure_room(NOW).unwrap();
        assert_eq!(store.files.has_room_for_lines(), has_room);
    }
}

#[test]
fn a_small_volume_is_almost_all_for_the_events() {
    const GIB: u128 = 1 << 30;
    assert!((GIB / 100..GIB / 10).contains(&reserve(GIB)));
    assert!((GIB / 100..=GIB).contains(&reserve(1000 * GIB)));
    // In bytes, and its files take some of them.
    let store = Store::new();
    let (size, free) = volume(store.folder.path()).unwrap();
    assert!(size > GIB / 4 && free < size, "{free} of {size}");
}

#[test]
fn a_clock_ahead_for_a_moment_does_not_erase_the_history() {
    let mut store = Store::new();
    for day in (0..3).rev() {
        store.now = NOW - day * DAY;
        store.insert(vec![entry(store.now, 7)]);
    }
    let today = NOW / DAY;
    for left in [&[today - 1, today][..], &[today], &[]] {
        hours::refresh(&store.files, NOW + 30 * DAY, RETENTION_DAYS).unwrap();
        assert_eq!(store.files.days().unwrap(), left);
    }
}

#[test]
fn a_damage_of_today_that_no_write_meets_lasts_until_the_next_one() {
    let mut store = Store::new();
    store.insert(vec![refusal(NOW)]);
    store.damage(NOW / DAY, "failure");
    let read = |store: &Store| {
        let list = || store.reader().list(List::Exceptions, Period::Day);
        store.files.without_damage(NOW, list)
    };
    assert!(read(&store).is_err());
    store.insert(vec![entry(NOW, 7)]);
    assert!(read(&store).unwrap().is_empty());
    // Reading the whole file at each write would be too long.
    assert!(!store.files.today_damaged.load(Ordering::Relaxed));
    // Another read was still checking the old file: the new one is not to blame.
    store.files.today_damaged.store(true, Ordering::Relaxed);
    store.insert(vec![entry(NOW, 7)]);
    assert_eq!(store.list(List::Routes)[0]["hits"], 2);
}

#[test]
fn a_sound_read_checks_no_file_and_is_done_once() {
    let mut store = Store::new();
    store.insert(vec![entry(NOW, 7)]);
    let reads = Cell::new(0);
    let read = || {
        reads.set(reads.get() + 1);
        Ok(())
    };
    store.files.without_damage(NOW, read).unwrap();
    assert_eq!(reads.get(), 1);
}

/// No test can cut the power: SQLite tells whether it waits for the disk.
#[test]
fn a_confirmed_write_is_on_the_disk() {
    const FULL: u8 = 2;
    let store = Store::new();
    let files = &store.files;
    for db in [files.write_day(NOW / DAY), files.write_durable()] {
        let level = "PRAGMA synchronous";
        let level = db.unwrap().query_row(level, [], |row| row.get(0));
        assert_eq!(level, Ok(FULL));
    }
}

#[test]
fn one_unreadable_page_stops_neither_the_issues_nor_the_hours() {
    for table in ["entry", "label", "minute"] {
        let mut store = Store::new();
        store.insert(vec![refusal(NOW)]);
        store.now += DAY;
        store.insert(vec![entry(store.now, 7)]);
        store.now += DAY;
        store.insert(vec![error(
            store.now - HOUR,
            ["Other", "no", "app/B.php:1"],
        )]);
        let day = NOW / DAY;
        store.damage(day, table);
        store.refresh();
        let track =
            || super::super::issues::track(&store.files, store.now * SECOND, 0, store.closed);
        store.files.without_damage(store.now, track).unwrap();
        assert_eq!(store.files.days().unwrap(), [day + 1, day + 2], "{table}");
        assert_eq!(store.issues(State::Todo)[0]["exception_class"], "Other");
    }
}

#[test]
fn a_file_of_a_newer_veille_is_named_and_left_as_it_is() {
    let mut store = Store::new();
    store.insert(vec![entry(NOW, 1)]);
    let refused = |file: &Path, open: &dyn Fn() -> Result<()>| {
        let db = Connection::open(file).unwrap();
        db.pragma_update(None, "user_version", 99).unwrap();
        let error = open().unwrap_err().to_string();
        let name = file.file_name().unwrap().to_str().unwrap();
        assert!(error.contains(name) && error.contains("newer"), "{error}");
        let version = db.pragma_query_value(None, "user_version", |row| row.get::<_, u32>(0));
        assert_eq!(version.unwrap(), 99);
    };
    let folder = store.folder.path();
    let day = folder.join(format!("days/{}.db", NOW / DAY));
    refused(&day, &|| store.files.write_day(NOW / DAY).map(drop));
    refused(&folder.join("veille.db"), &|| {
        Files::open(folder.into()).map(drop)
    });
}

impl Store {
    /// Whether the durable file, once its journal is back in it, still holds this text somewhere.
    fn holds(&self, text: &str) -> bool {
        let checkpoint = "PRAGMA wal_checkpoint(TRUNCATE)";
        let db = self.files.write_durable().unwrap();
        db.query_row(checkpoint, [], |_| Ok(())).unwrap();
        holds(&self.folder.path().join("veille.db"), text)
    }
}

/// Whether the bytes of this file hold a text, even where SQLite no longer reads it.
pub fn holds(path: &Path, text: &str) -> bool {
    let file = fs::read(path).unwrap();
    file.windows(text.len())
        .any(|bytes| bytes == text.as_bytes())
}

#[test]
fn a_replaced_or_expired_message_leaves_the_durable_file() {
    let mut store = Store::new();
    let say = |now, message: &str| {
        // Longer than a page: SQLite then writes it apart, where the next one does not always go.
        let message = format!("{message} {}", "x".repeat(900));
        Event {
            message,
            stack: "app/a.php:1 f\n".repeat(500),
            ..refusal(now)
        }
    };
    store.receive(vec![say(NOW, "No customer Smith")]);
    store.now += 89 * DAY;
    store.receive(vec![say(store.now, "No customer Jones")]);
    store.refresh();
    assert!(store.holds("Jones"));
    assert!(!store.holds("Smith"), "the replaced message stays");
    store.now += 91 * DAY;
    store.track();
    assert!(!store.holds("Jones"), "the expired message stays");
}
