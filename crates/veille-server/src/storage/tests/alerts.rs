//! What triggers an alert, and what ends it.
use super::{
    super::{
        alert_rules::{self, Subject},
        erase::erase_user,
        outbox,
    },
    issues::repeated,
    *,
};
use crate::alerts::{LONGEST_ADDRESS, Message, Place};
use std::{iter, mem, path::PathBuf};

const WEEK: u64 = 7 * DAY;

impl Store {
    /// Subjects of the new messages, with a Veille that started long ago.
    fn alerts(&self) -> Vec<String> {
        let messages = self.messages(0).into_iter();
        messages.map(|message| message.subject).collect()
    }

    fn messages(&self, started: u64) -> Vec<Message> {
        let about = Subject {
            id: 1,
            ..Subject::default()
        };
        self.messages_about(&about, started)
    }

    fn messages_about(&self, about: &Subject, started: u64) -> Vec<Message> {
        self.track();
        let started = self.files.attentive_since(self.now, started);
        let written = alert_rules::write_alerts(&self.files, self.now, started, &["test"], about);
        let written = written.unwrap();
        let messages = iter::from_fn(|| {
            let message = outbox::next(&self.files, 1, "test", Place::default()).unwrap()?;
            outbox::remove(&self.files, message.id).unwrap();
            Some(message)
        });
        let messages = messages.collect::<Vec<_>>();
        assert_eq!(written, !messages.is_empty());
        messages
    }

    /// The same steady traffic each week, `count` of these entries an hour on the day of NOW.
    fn usual(&mut self, weeks_ago: u64, count: usize, event: fn(u64) -> Event) {
        let now = mem::replace(&mut self.now, NOW - weeks_ago * WEEK);
        // An older hour proves that Veille was already running.
        self.insert(vec![event(self.now - DAY / 2)]);
        for hour in 0..4 {
            let at = THIS_HOUR - weeks_ago * WEEK - 2 * HOUR + hour * HOUR;
            self.now = at + 3599;
            let other = Event {
                key: 8,
                ..event(at)
            };
            let events = [event(at), other].into_iter().cycle();
            self.insert(events.take(count).collect());
        }
        self.now += 2 * HOUR;
        self.refresh();
        self.now = now;
    }
}

fn visit(at: u64) -> Event {
    entry(at, 7)
}

fn numbered(at: u64, n: usize) -> Event {
    error(at, ["Refused", "no", &format!("app/A{n}.php:1")])
}

#[test]
fn a_new_issue_is_told_once_with_what_it_takes_to_judge_it() {
    let mut store = Store::new();
    let met = Event {
        user: 9,
        ..refusal(NOW - 30)
    };
    store.insert(vec![refusal(NOW - 60), met]);
    // Neither of these issues is worth a message.
    store.insert([vec![slow(NOW); 5], vec![repeated(NOW); 5]].concat());
    let messages = store.messages(0);
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].subject, "an issue needs your attention");
    assert_eq!(
        messages[0].body,
        "Refused\nGET /1\nno\nSeen 2 times since 2024-10-04 10:29 UTC, 1 user affected\n\n\
         Everything is on the Issues screen of the dashboard."
    );
    store.now += 600;
    store.insert(vec![refusal(store.now)]);
    assert!(store.alerts().is_empty());
}

#[test]
fn an_issue_resolved_at_the_next_deployment_is_told_once_deployed() {
    let mut store = Store::new();
    store.insert(vec![released("v1", refusal(NOW))]);
    assert_eq!(store.alerts().len(), 1);
    store.choose(Choice::NextDeployment);
    store.now += 600;
    store.insert(vec![released("v1", refusal(store.now))]);
    assert!(store.alerts().is_empty());
    store.insert(vec![released("v2", refusal(store.now))]);
    let body = store.messages(0).remove(0).body;
    assert!(body.starts_with("Back again: Refused\n"), "{body}");
}

#[test]
fn a_failure_without_exception_tells_its_status_and_the_request_that_failed() {
    for (status, told) in [
        (503, "maps.test answered 503"),
        (599, "maps.test did not answer"),
    ] {
        let mut store = Store::new();
        let silent = Event {
            status: 502,
            ..entry(NOW, 7)
        };
        let request = http(silent.trace_id, "maps.test", status);
        store.insert(vec![silent, request]);
        let body = store.messages(0).remove(0).body;
        let start = format!(
            "Response 502 without a reported error\nGET /7\n{told}\nSeen once, on 2024-10-04 10:30 UTC\n"
        );
        assert!(body.starts_with(&start), "{body}");
    }
}

#[test]
fn an_error_of_a_vague_type_is_named_by_its_message() {
    let vague = "*errors.errorString";
    for (class, message, told) in [
        (vague, "card refused", "card refused\nGET /1\nSeen once"),
        (vague, "", "*errors.errorString\nGET /1\nSeen once"),
        (
            vague,
            "[masked]",
            "*errors.errorString\nGET /1\n[masked]\nSeen once",
        ),
        (
            "*pay.Refusal",
            "card refused",
            "*pay.Refusal\nGET /1\ncard refused\nSeen once",
        ),
    ] {
        let mut store = Store::new();
        store.insert(vec![error(NOW, [class, message, "app/A.go:1"])]);
        let body = store.messages(0).remove(0).body;
        assert!(body.starts_with(told), "{body}");
    }
}

#[test]
fn an_error_of_a_vague_type_is_recognized_however_short_its_message_must_be() {
    let about = Subject {
        dashboard: Some(format!("{:a<LONGEST_ADDRESS$}", "https://")),
        ..Subject::default()
    };
    let mut store = Store::new();
    let class = "core::io::error::Error";
    store.insert(vec![error(NOW, [class, "no disk", "src/lib.rs:1"])]);
    let body = store.messages_about(&about, 0).remove(0).body;
    assert!(body.starts_with("no disk\nGET /1\nSeen once"), "{body}");
}

#[test]
fn the_vague_types_are_those_that_the_dashboard_knows() {
    let protocol = include_str!("../../../../../protocol/v1.json");
    let protocol = serde_json::from_str::<Value>(protocol).unwrap();
    assert_eq!(protocol["vague_errors"], json!(alert_rules::VAGUE_ERRORS));
}

#[test]
fn an_alert_leads_to_each_issue_in_the_dashboard() {
    let about = |id| Subject {
        id,
        dashboard: Some("https://veille.test".into()),
        ..Subject::default()
    };
    for (id, end) in [
        (1, "\nhttps://veille.test/issues/1?period=7d"),
        (2, "\nhttps://veille.test/issues/1?period=7d&app=2"),
    ] {
        let mut store = Store::new();
        store.insert(vec![refusal(NOW)]);
        let body = store.messages_about(&about(id), 0).remove(0).body;
        assert!(body.ends_with(end), "{body}");
    }
    let mut store = Store::new();
    store.insert((1..=5).map(|n| numbered(NOW - 9 + n as u64, n)).collect());
    let body = store.messages_about(&about(1), 0).remove(0).body;
    // The last one first.
    let links = body.lines().filter_map(|line| {
        line.strip_prefix("https://veille.test/issues/")?
            .strip_suffix("?period=7d")
    });
    assert!(links.eq(["5", "4", "3", "2", "1"]), "{body}");
    assert!(
        !body.contains("Everything is on the Issues screen"),
        "{body}"
    );
    // The issues that are not shown, and the other alerts, lead to the list.
    let mut store = Store::new();
    store.insert((0..10).map(|n| numbered(NOW, n)).collect());
    for message in store.messages_about(&about(2), 0) {
        let list = "https://veille.test/issues?app=2";
        assert!(message.body.ends_with(list), "{}", message.body);
    }
}

#[test]
fn a_burst_of_issues_makes_two_messages() {
    let mut store = Store::new();
    store.insert(vec![numbered(NOW, 0)]);
    assert_eq!(store.alerts(), ["an issue needs your attention"]);
    // The next ones wait five minutes, and arrive together.
    store.now += 299;
    store.insert((1..=7).map(|n| numbered(NOW + n as u64, n)).collect());
    assert!(store.alerts().is_empty());
    store.now += 1;
    let messages = store.messages(0);
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].subject, "7 issues need your attention");
    assert_eq!(messages[0].body.matches("Refused").count(), 5);
    assert!(messages[0].body.contains("\n\nAnd 2 more.\n\n"));
    store.now += 600;
    assert!(store.alerts().is_empty());
    // A message shows five of them.
    store.insert((8..=12).map(|n| numbered(store.now, n)).collect());
    let body = store.messages(0).remove(0).body;
    assert_eq!(body.matches("Refused").count(), 5);
    assert!(!body.contains("more"), "{body}");
}

#[test]
fn an_issue_tells_how_many_users_it_affects() {
    for (users, told) in [
        (0, ""),
        (1, ", 1 user affected"),
        (100, ", 100 users affected"),
        (101, ", more than 100 users affected"),
    ] {
        let mut store = Store::new();
        let mut events = vec![refusal(NOW)];
        events.extend((1..=users).map(|user| Event {
            user,
            ..refusal(NOW)
        }));
        store.insert(events);
        let body = store.messages(0).remove(0).body;
        let seen = body.lines().find(|line| line.starts_with("Seen"));
        assert!(seen.unwrap().ends_with(&format!(" UTC{told}")), "{body}");
    }
}

#[test]
fn a_message_of_long_issues_stays_short_enough_for_discord() {
    let mut store = Store::new();
    let long = "é".repeat(500);
    // The worst case: they all come back, after more than a hundred affected users each.
    let issues = |at| {
        let seen = |n: u64| Event {
            key: n % 9 + 1,
            user: n + 1,
            label: long.clone(),
            ..job(error(at, [&long, &long, "app/A.php:1"]))
        };
        (0..9 * 101).map(seen).collect::<Vec<_>>()
    };
    store.insert(issues(NOW));
    store.alerts();
    let about = |dashboard| Subject {
        id: 123,
        application: long.clone(),
        among_others: true,
        dashboard,
    };
    let longest = format!("{:a<LONGEST_ADDRESS$}", "https://");
    for (dashboard, shown) in [
        (None, 84),
        (Some(longest), 13),
        (Some("https://veille.test".into()), 65),
    ] {
        for _ in 0..9 {
            store.choose(Choice::Resolved);
        }
        store.now += 600;
        store.insert(issues(store.now));
        let messages = store.messages_about(&about(dashboard), 0);
        let of_issues = |message: &&Message| message.subject.ends_with("need your attention");
        let Message { subject, body, .. } = messages.iter().find(of_issues).unwrap();
        let start = format!("Back again: {}…\n", "é".repeat(shown));
        assert!(body.starts_with(&start), "{body}");
        assert!(body.contains(", more than 100 users affected"));
        let length = format!("Veille: {subject}\n{body}").chars().count();
        assert!((1500..2000).contains(&length), "{length}");
    }
}

#[test]
fn only_a_resolved_issue_that_returns_is_told_again() {
    let mut store = Store::new();
    store.insert(vec![refusal(NOW)]);
    assert_eq!(store.alerts().len(), 1);
    for (choice, told) in [
        (Choice::Resolved, 1),
        (Choice::Ignored, 0),
        (Choice::Todo, 0),
        (Choice::Resolved, 1),
    ] {
        store.choose(choice);
        store.now += 600;
        assert!(store.alerts().is_empty());
        store.insert(vec![refusal(store.now)]);
        let messages = store.messages(0);
        assert_eq!(messages.len(), told);
        assert!(messages.iter().all(|m| m.body.starts_with("Back again: ")));
    }
}

#[test]
fn a_first_channel_does_not_tell_old_issues() {
    let mut store = Store::new();
    store.insert(vec![refusal(NOW)]);
    store.now += DAY + 1;
    assert!(store.alerts().is_empty());
}

#[test]
fn an_error_rate_is_told_when_it_starts_and_when_it_ends() {
    let mut store = Store::new();
    let failing = |at| Event {
        status: 500,
        ..entry(at, 7)
    };
    let rates = |store: &Store| {
        let mut all = store.alerts();
        all.retain(|subject| !subject.contains("attention"));
        all
    };
    // Nine errors out of nine: too few to speak of a rate.
    store.insert(vec![failing(NOW - 5 * MINUTE); 9]);
    assert!(rates(&store).is_empty());
    store.insert(vec![failing(NOW - 60)]);
    assert_eq!(rates(&store), ["too many errors in the HTTP requests"]);
    assert!(rates(&store).is_empty());
    // One error out of twenty, then no request at all: nothing tells that it is over.
    store.insert(vec![entry(NOW - 60, 7); 190]);
    assert!(rates(&store).is_empty());
    store.now += HOUR;
    assert!(rates(&store).is_empty());
    store.insert(vec![entry(store.now, 7)]);
    let messages = store.messages(0);
    assert_eq!(messages[0].subject, "the HTTP requests are back to normal");
    assert_eq!(
        messages[0].body,
        "0 errors out of 1 HTTP requests since 2024-10-04 11:25 UTC.\nThe alert lasted 1 h 00 min."
    );
    assert!(rates(&store).is_empty());

    // One error out of ten, on two routes.
    let mut store = Store::new();
    let failed = (0..10).map(|n| Event {
        key: 7 + n % 2,
        ..failing(NOW - 60)
    });
    store.insert(failed.clone().collect());
    store.insert(vec![entry(NOW - 60, 7); 90]);
    assert_eq!(rates(&store).len(), 1);
    // Just below.
    let mut store = Store::new();
    store.insert(failed.collect());
    store.insert(vec![entry(NOW - 60, 8); 91]);
    assert!(rates(&store).is_empty());
    // The jobs have their own rate.
    store.insert(vec![job(failing(NOW - 60)); 10]);
    assert_eq!(rates(&store), ["too many errors in the jobs"]);

    // The minutes before midnight count too.
    let mut store = Store::new();
    let midnight = (NOW / DAY + 1) * DAY;
    store.now = midnight - 1;
    store.insert(vec![failing(midnight - 60); 10]);
    store.now = midnight + 60;
    assert_eq!(rates(&store).len(), 1);
}

#[test]
fn the_rate_covers_five_finished_minutes_and_the_current_one() {
    let failing = |at| Event {
        status: 500,
        ..entry(at, 7)
    };
    for (elapsed, errors) in [(300, 10), (359, 10), (360, 5)] {
        let mut store = Store::new();
        store.insert(vec![failing(NOW); 5]);
        store.now += elapsed;
        store.insert(vec![failing(store.now); 5]);
        let messages = store.messages(0);
        let rate = messages.iter().find(|text| text.subject.contains("many"));
        assert_eq!(rate.is_some(), errors == 10, "{elapsed}");
        if let Some(rate) = rate {
            let expected = "10 errors out of 10 HTTP requests since 2024-10-04 10:30 UTC.";
            assert!(rate.body.starts_with(expected), "{}", rate.body);
        }
    }
}

#[test]
fn an_unusual_silence_is_told_until_traffic_returns() {
    let mut store = Store::new();
    store.usual(1, 100, visit);
    store.insert(vec![entry(NOW - 60, 7)]);
    // The last minute ends at NOW: fifteen minutes later, twenty-five were expected.
    store.now += 899;
    assert!(store.alerts().is_empty());
    store.now += 1;
    let messages = store.messages(0);
    assert_eq!(messages[0].subject, "no more HTTP requests");
    assert_eq!(
        messages[0].body,
        "Nothing since 2024-10-04 10:30 UTC, while about 25 HTTP requests usually come in during that time.\n\
         The application is down, or nothing reaches Veille any more. In that second case, \
         check the connection of the application (see the documentation of its package).\nAnother message will tell when it is over."
    );
    // Days later, the silence still goes on.
    store.now += 3 * DAY;
    assert!(store.alerts().is_empty());
    store.insert(vec![entry(store.now, 7)]);
    let messages = store.messages(0);
    assert_eq!(messages[0].subject, "the HTTP requests are coming in again");
    assert_eq!(messages[0].body, "The silence lasted 72 h 16 min.");
}

#[test]
fn a_disk_almost_full_is_not_taken_for_a_silence() {
    let mut store = Store::new();
    store.usual(1, 100, visit);
    store.insert(vec![entry(NOW - 60, 7)]);
    store.schedule(&[(NOW, &[("backup", NOW + 60)])]);
    let kept_free = mem::replace(&mut store.files.kept_free, u128::MAX);
    assert_eq!(store.alerts(), ["the disk is almost full"]);
    store.now += HOUR;
    assert!(store.alerts().is_empty());
    // The applications did not stop: their next entries come within a few minutes.
    store.files.kept_free = kept_free;
    store.now += 60;
    assert!(store.alerts().is_empty());
    store.schedule(&[(store.now, &[("backup", store.now + HOUR)])]);
    store.insert(vec![entry(store.now, 7)]);
    store.now += 239;
    assert!(store.alerts().is_empty());
    store.now += 1;
    assert_eq!(store.alerts(), ["the disk has room again"]);
    // A real silence is told as before.
    store.now += 900;
    assert!(store.alerts().contains(&"no more HTTP requests".into()));
}

#[test]
fn a_disk_with_room_again_accuses_nobody_of_what_it_missed() {
    let mut store = Store::new();
    // Three visits in five minutes: none is a matter of chance.
    store.usual(1, 40, visit);
    store.insert(vec![entry(NOW - 60, 7)]);
    store.schedule(&[(NOW, &[("night", NOW + 60)])]);
    let kept_free = mem::replace(&mut store.files.kept_free, u128::MAX);
    store.alerts();
    store.now += HOUR / 2;
    assert!(store.alerts().is_empty());
    let silent_since = |store: &Store| store.reader().traffic().unwrap().silent_since;
    assert_eq!(silent_since(&store), None);
    store.files.kept_free = kept_free;
    // This task ran, but Veille could not write it.
    store.now += 60;
    store.schedule(&[(store.now, &[("night", NOW + DAY)])]);
    store.now += 240;
    assert_eq!(store.alerts(), ["the disk has room again"]);
    assert_eq!(store.todo(), [Value::Null; 0]);
    assert_eq!(silent_since(&store), None);
    // The silence that goes on is told, from the time when Veille could see it.
    store.now += HOUR;
    assert_eq!(store.alerts(), ["no more HTTP requests"]);
}

#[test]
fn a_clock_that_was_ahead_does_not_leave_the_disk_full() {
    let mut store = Store::new();
    store.insert(vec![entry(NOW, 7)]);
    let kept_free = mem::replace(&mut store.files.kept_free, u128::MAX);
    store.now = NOW + DAY;
    assert_eq!(store.alerts(), ["the disk is almost full"]);
    store.files.kept_free = kept_free;
    store.now = NOW + 600;
    assert_eq!(store.alerts(), ["the disk has room again"]);
}

#[test]
fn a_silence_of_the_jobs_names_the_workers() {
    let mut store = Store::new();
    store.usual(1, 100, |at| job(visit(at)));
    store.insert(vec![job(visit(NOW - 60))]);
    store.now += 900;
    let messages = store.messages(0);
    assert_eq!(messages[0].subject, "no more jobs");
    let body = &messages[0].body;
    assert!(body.contains("\nThe workers are stopped, or "), "{body}");
}

#[test]
fn a_stopped_scheduler_names_five_late_tasks() {
    // In the order of their dates. The first one has two of them.
    let due = (NOW + 60..).step_by(60);
    let tasks = ["a", "a", "b", "c", "d", "e", "f"].into_iter().zip(due);
    let tasks = tasks.collect::<Vec<_>>();
    for (count, end) in [
        (6, "\na\nb\nc\nd\ne\n\n"),
        (7, "\na\nb\nc\nd\ne\nAnd 1 more.\n\n"),
    ] {
        let mut store = Store::new();
        let tasks = tasks[..count].iter().rev().copied().collect::<Vec<_>>();
        store.schedule(&[(NOW, &tasks)]);
        store.now += 600;
        let body = store.messages(0).remove(0).body;
        assert!(body.contains(end), "{body}");
    }
}

#[test]
fn a_stopped_scheduler_is_told_once_a_task_is_late() {
    let mut store = Store::new();
    // Nothing to launch before an hour: a few minutes without a run bother nobody.
    let due = NOW + HOUR;
    store.schedule(&[(NOW, &[("backup", due), ("report", due + 60)])]);
    store.now = due + 299;
    assert!(store.alerts().is_empty());
    store.now += 1;
    let messages = store.messages(0);
    assert_eq!(messages[0].subject, "the scheduler is stopped");
    let start = "Its last run was on 2024-10-04 10:30 UTC. These tasks should have been launched since:\n\
                 backup\nreport\n\nThe scheduler is no longer launched, or nothing reaches Veille any more.";
    assert!(messages[0].body.starts_with(start), "{}", messages[0].body);
    store.now += DAY;
    assert!(store.alerts().is_empty());
    store.schedule(&[(store.now, &[("report", store.now + 60)])]);
    let messages = store.messages(0);
    assert_eq!(messages[0].subject, "the scheduler is running again");
    let start = "It was stopped for 25 h 05 min.";
    assert!(messages[0].body.starts_with(start), "{}", messages[0].body);
}

/// Laravel for Go and Symfony announce nothing between two tasks.
#[test]
fn a_task_of_every_quarter_is_still_expected_after_ninety_days() {
    let mut store = Store::new();
    let due = NOW + 92 * DAY;
    store.schedule(&[(NOW, &[("report", due)])]);
    for now in [NOW, due] {
        store.now = now;
        store.track();
        assert!(store.alerts().is_empty());
    }
    store.now = due + 300;
    store.track();
    assert_eq!(store.messages(0)[0].subject, "the scheduler is stopped");
}

#[test]
fn an_alert_that_comes_and_goes_starts_once_in_five_minutes() {
    let mut store = Store::new();
    let mut told = Vec::new();
    for turn in 0..60 {
        store.now = NOW + turn * 10;
        // Stopped, then running again, at each turn.
        let run = store.now - HOUR + turn;
        let due = store.now + if turn % 2 == 0 { 0 } else { HOUR } - HOUR / 2;
        store.schedule(&[(run, &[("report", due)])]);
        told.extend(store.alerts());
    }
    told.retain(|subject| subject.contains("scheduler"));
    let (stopped, running) = ("the scheduler is stopped", "the scheduler is running again");
    assert_eq!(told, [stopped, running, stopped, running]);
}

#[test]
fn a_task_missed_days_ago_is_told_when_the_scheduler_returns() {
    let mut store = Store::new();
    store.schedule(&[(NOW, &[("report", NOW + 60)])]);
    store.track();
    store.now += 3 * DAY;
    store.schedule(&[(store.now, &[("report", store.now + WEEK)])]);
    let messages = store.messages(0);
    let mut messages = messages.iter();
    let issue = messages.find(|m| m.subject == "an issue needs your attention");
    let start = "Task not launched\nreport\n\
                 It was due on 2024-10-04 10:31 UTC. Its next run is on 2024-10-14 10:30 UTC.\n\
                 Missed once, on 2024-10-04 10:31 UTC\n";
    let body = &issue.unwrap().body;
    assert!(body.starts_with(start), "{body}");
}

#[test]
fn a_scheduler_without_any_task_or_just_met_is_not_late() {
    let mut store = Store::new();
    store.now += DAY;
    assert!(store.alerts().is_empty());
    store.schedule(&[(NOW, &[])]);
    assert!(store.alerts().is_empty());
    // Veille has just started again: it may have missed the expected run.
    store.schedule(&[(NOW + 1, &[("report", NOW + 60)])]);
    assert!(store.messages(store.now - 299).is_empty());
    assert_eq!(store.messages(store.now - 300).len(), 1);
}

#[test]
fn a_usual_silence_is_not_told() {
    // No week of history.
    let mut store = Store::new();
    store.insert(vec![entry(NOW - 60, 7)]);
    store.now += 2 * HOUR;
    assert!(store.alerts().is_empty());

    // Too little traffic at this hour to be surprised: sixteen expected in two hours.
    let mut store = Store::new();
    store.usual(1, 8, visit);
    store.insert(vec![entry(NOW - 60, 7)]);
    store.now += 2 * HOUR;
    assert!(store.alerts().is_empty());

    // Two weeks earlier, this hour was quiet too.
    let mut store = Store::new();
    store.usual(2, 1, visit);
    store.usual(1, 100, visit);
    store.insert(vec![entry(NOW - 60, 7)]);
    store.now += HOUR;
    assert!(store.alerts().is_empty());

    // Veille itself has just started again.
    let mut store = Store::new();
    store.usual(1, 100, visit);
    store.now += HOUR;
    assert!(store.messages(store.now - 899).is_empty());
    assert_eq!(store.messages(store.now - 900).len(), 1);
}

#[test]
fn every_channel_has_its_own_copy() {
    let mut store = Store::new();
    store.insert(vec![refusal(NOW)]);
    store.track();
    alert_rules::write_alerts(&store.files, NOW, 0, &["one", "two"], &Subject::default()).unwrap();
    let next = |channel| outbox::next(&store.files, 1, channel, Place::default()).unwrap();
    let first = next("one").unwrap();
    outbox::remove(&store.files, first.id).unwrap();
    assert_eq!(next("one"), None);
    let second = next("two").unwrap();
    assert_eq!((second.subject, second.created_at), (first.subject, NOW));
}

#[test]
fn an_erased_issue_leaves_the_messages_that_wait() {
    let mut store = Store::new();
    let named = error(NOW, ["Refused", "Invoice of Ana Smith", "app/A.php:1"]);
    // A relay can keep an error for hours before it reaches Veille.
    store.receive(vec![named, error(NOW - 5 * HOUR, ["Other", "", ""])]);
    let about = Subject::default();
    let write = |store: &Store| {
        alert_rules::write_alerts(&store.files, store.now, 0, &["sent", "removed"], &about).unwrap()
    };
    assert!(write(&store));
    store.erase("Refused");
    assert_eq!(store.files_with("Ana Smith"), [""; 0].map(PathBuf::from));
    // Not before the pause between two messages.
    assert!(!write(&store));
    store.now += 300;
    let messages = store.messages(0);
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].subject, "an issue needs your attention");
    assert!(
        messages[0].body.starts_with("Other"),
        "{}",
        messages[0].body
    );
}

#[test]
fn an_erased_user_leaves_the_messages_that_wait() {
    let mut store = Store::new();
    let named = Event {
        user: 9,
        ..error(NOW, ["Refused", "Ana Smith", "app/A.php:1"])
    };
    store.receive(vec![named]);
    let about = Subject::default();
    assert!(alert_rules::write_alerts(&store.files, store.now, 0, &["test"], &about).unwrap());
    assert!(!store.files_with("Ana Smith").is_empty());
    assert!(erase_user(&store.files, store.now, 9).unwrap());
    store.files.clean().unwrap();
    assert!(store.files_with("Ana Smith").is_empty());
}

#[test]
fn an_erasure_tells_nothing_again_when_no_message_waits() {
    let mut store = Store::new();
    store.receive(vec![refusal(NOW), error(NOW, ["Other", "", ""])]);
    assert_eq!(store.alerts().len(), 1);
    store.erase("Refused");
    store.now += 300;
    assert!(store.alerts().is_empty());
}

#[test]
fn the_messages_of_a_removed_channel_leave_after_two_days() {
    let mut store = Store::new();
    store.insert(vec![refusal(NOW)]);
    store.track();
    alert_rules::write_alerts(&store.files, NOW, 0, &["test"], &Subject::default()).unwrap();
    for (elapsed, is_kept) in [(2 * DAY, true), (2 * DAY + 1, false)] {
        store.now = NOW + elapsed;
        store.track();
        let message = outbox::next(&store.files, 1, "test", Place::default()).unwrap();
        assert_eq!(message.is_some(), is_kept, "{elapsed}");
    }
}

#[test]
fn a_clock_that_was_ahead_does_not_silence_the_alerts() {
    let mut store = Store::new();
    store.now = NOW + 30 * DAY;
    store.insert([vec![numbered(store.now, 0)], vec![refusal(store.now); 10]].concat());
    assert_eq!(store.alerts().len(), 2);
    store.now = NOW;
    let healthy = vec![entry(NOW, 7); 300];
    store.insert([vec![numbered(NOW, 1)], healthy].concat());
    let told = store.alerts();
    let expected = [
        "an issue needs your attention",
        "the HTTP requests are back to normal",
    ];
    assert_eq!(told, expected);
}

#[test]
fn the_oldest_message_leaves_first_even_if_the_clock_went_back() {
    let store = Store::new();
    let db = store.files.write_durable().unwrap();
    for at in [NOW, NOW - 1] {
        let insert = "INSERT INTO alert_message VALUES (NULL, 'test', ?1, '', '')";
        db.execute(insert, [at]).unwrap();
    }
    let next = |after| outbox::next(&store.files, 1, "test", after).unwrap();
    let first = next(Place::default()).unwrap();
    assert_eq!(first.created_at, NOW - 1);
    assert_eq!(next(first.place()).unwrap().created_at, NOW);
}
