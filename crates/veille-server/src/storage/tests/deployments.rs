//! The issues resolved at the next deployment, and the versions that bring them back or not.
use super::{super::issues::MAX_DEPLOYMENTS, issues::repeated, *};

impl Store {
    /// Another entry of an issue known in `v1`, then resolved at the next deployment.
    fn waiting(event: fn(u64) -> Event) -> Self {
        let mut store = Self::new();
        store.receive(vec![released("v1", event(NOW - 60)); 5]);
        assert_eq!(store.todo().len(), 1);
        store.choose(Choice::NextDeployment);
        store.now += 60;
        store
    }

    /// These data come from Veille 0.4.
    fn update(&mut self) {
        self.downgrade(3);
        self.files = Files::open(self.folder.path().into()).unwrap();
        self.track();
    }

    /// Its issue, whatever its state.
    fn standing(&self) -> Value {
        let mut issues = [State::Todo, State::Resolved]
            .into_iter()
            .flat_map(|state| self.issues(state));
        pick(&issues.next().unwrap(), ["state", "reopened", "hits"])
    }
}

#[test]
fn an_error_only_comes_back_with_a_version_met_after_the_choice() {
    let mut store = Store::waiting(refusal);
    let at = store.now;
    store.receive(vec![released("v1", refusal(at))]);
    assert_eq!(store.standing(), json!(["next_deployment", false, 6]));
    // The deployment is seen from any entry, a healthy one here. A server of the version before still answers.
    store.receive(vec![
        released("v2", entry(at, 7)),
        released("v1", refusal(at)),
    ]);
    assert_eq!(store.standing(), json!(["resolved", false, 7]));
    store.now += DAY;
    store.receive(vec![released("v1", refusal(store.now))]);
    assert_eq!(store.standing(), json!(["resolved", false, 8]));
    store.receive(vec![released("v2", refusal(store.now))]);
    assert_eq!(store.standing(), json!(["todo", true, 9]));
}

#[test]
fn an_issue_that_waits_holds_back_no_other_one() {
    let mut store = Store::waiting(refusal);
    let elsewhere = error(store.now, ["Refused", "no", "app/B.php:1"]);
    store.receive(vec![released("v1", elsewhere)]);
    assert_eq!(store.todo().len(), 1);
}

#[test]
fn going_back_to_a_former_version_is_not_a_deployment() {
    let mut store = Store::new();
    store.receive(vec![released("v1", entry(NOW, 7))]);
    // Its file is gone.
    store.now += 30 * DAY;
    store.refresh();
    store.receive(vec![released("v2", refusal(store.now))]);
    store.choose(Choice::NextDeployment);
    store.now += 60;
    store.receive(vec![released("v1", refusal(store.now))]);
    assert_eq!(store.standing(), json!(["next_deployment", false, 2]));
    // The version to replace is the last one met, not the last one that failed.
    let waiting = &store.issues(State::Resolved)[0];
    assert_eq!(
        pick(waiting, ["newest_release", "last_release"]),
        json!(["v2", "v1"])
    );
}

#[test]
fn the_version_to_replace_is_the_last_to_appear() {
    let mut store = Store::new();
    // A gradual deployment: another server of the version before starts to answer last.
    let sources = [
        ("web-1", "v3"),
        ("web-1", "v1"),
        ("web-1", "v2"),
        ("web-2", "v1"),
    ];
    let answer = |(server, version)| from_source(refusal(NOW), ["", server, version]);
    store.receive(sources.map(answer).into());
    store.choose(Choice::NextDeployment);
    assert_eq!(store.issues(State::Resolved)[0]["newest_release"], "v2");
}

#[test]
fn an_error_of_the_new_version_is_found_among_later_ones_of_the_former() {
    let mut store = Store::waiting(refusal);
    let at = store.now;
    let mut events = vec![released("v1", refusal(at)); 9];
    events.push(released("v2", refusal(at - 30)));
    store.receive(events);
    assert_eq!(store.standing(), json!(["todo", true, 15]));
}

#[test]
fn a_version_is_met_in_a_day_that_started_without_any_entry() {
    let mut store = Store::waiting(refusal);
    store.now += DAY;
    store.receive(vec![logged(store.now, 9, level::INFO, "Import started")]);
    store.receive(vec![released("v2", entry(store.now, 7))]);
    assert_eq!(store.standing(), json!(["resolved", false, 5]));
}

#[test]
fn an_error_of_an_unknown_version_comes_back_at_once() {
    let mut store = Store::waiting(refusal);
    store.receive(vec![refusal(store.now)]);
    assert_eq!(store.standing(), json!(["todo", true, 6]));
    // Nor is there anything to wait for when no version was ever known.
    let mut store = Store::new();
    store.receive(vec![refusal(NOW)]);
    store.choose(Choice::NextDeployment);
    assert_eq!(store.standing(), json!(["resolved", false, 1]));
}

#[test]
fn a_plain_resolution_stops_the_wait() {
    let mut store = Store::waiting(refusal);
    store.choose(Choice::Resolved);
    assert_eq!(store.standing(), json!(["resolved", false, 5]));
    store.now += 60;
    store.receive(vec![released("v1", refusal(store.now))]);
    assert_eq!(store.standing(), json!(["todo", true, 6]));
}

#[test]
fn five_repeated_queries_of_the_new_version_bring_an_n_plus_one_back() {
    let mut store = Store::waiting(repeated);
    let at = store.now;
    store.receive(vec![released("v1", repeated(at)); 5]);
    store.receive(vec![released("v2", repeated(at)); 4]);
    assert_eq!(store.standing(), json!(["resolved", false, 14]));
    store.receive(vec![released("v2", repeated(at))]);
    assert_eq!(store.standing(), json!(["todo", true, 15]));
}

#[test]
fn a_slow_route_is_judged_from_the_deployment_it_waits_for() {
    let mut store = Store::waiting(slow);
    store.receive(vec![released("v1", slow(store.now)); 50]);
    store.now += HOUR + 30;
    // Five slow ones among a hundred requests: fine, despite the fifty of the version before. The next version does not
    // hide the quick ones.
    let quick = vec![released("v2", entry(store.now, 7)); 100];
    store.now += MINUTE;
    let late = vec![released("v2", slow(store.now)); 5];
    store.now += MINUTE;
    let next = released("v3", entry(store.now, 8));
    store.receive([quick, late, vec![next]].concat());
    assert_eq!(store.standing(), json!(["resolved", false, 60]));
    store.receive(vec![released("v2", slow(store.now)); 5]);
    assert_eq!(store.standing(), json!(["todo", true, 65]));
}

#[test]
fn a_slow_route_examined_in_the_next_minute_still_comes_back() {
    let mut store = Store::waiting(slow);
    let at = store.now + 50;
    store.now += 65;
    store.receive(vec![released("v2", slow(at)); 5]);
    assert_eq!(store.standing(), json!(["todo", true, 10]));
}

#[test]
fn slow_requests_of_an_unknown_version_count_even_before_a_deployment() {
    let mut store = Store::waiting(slow);
    let at = store.now;
    store.now += 5 * MINUTE;
    let deployed = released("v2", entry(store.now, 8));
    store.receive([vec![released("", slow(at)); 5], vec![deployed]].concat());
    assert_eq!(store.standing(), json!(["todo", true, 10]));
}

#[test]
fn a_version_is_known_among_many_servers_of_the_next_one() {
    let mut store = Store::new();
    let server = |n| from_source(refusal(NOW), ["", &format!("web-{n}"), "v2"]);
    let servers = (0..MAX_DEPLOYMENTS).map(server);
    store.receive(
        iter::once(released("v1", entry(NOW, 7)))
            .chain(servers)
            .collect(),
    );
    store.choose(Choice::NextDeployment);
    store.now += 60;
    store.receive(vec![released("v1", refusal(store.now))]);
    assert_eq!(store.standing(), json!(["next_deployment", false, 1001]));
}

#[test]
fn the_versions_of_the_kept_days_are_known_after_an_update_of_veille() {
    let mut store = Store::new();
    // Only known by an issue: its file is gone.
    store.now = NOW - 30 * DAY;
    store.receive(vec![released("oldest", refusal(store.now))]);
    // Healthy, and replaced days ago.
    store.now = NOW - 3 * DAY;
    store.refresh();
    store.receive(vec![released("old", entry(store.now, 7))]);
    store.now = NOW;
    // Healthy today, this one is in no issue.
    store.receive(vec![released("v0", entry(NOW, 7))]);
    store.receive(vec![
        released("v2", refusal(NOW - 60)),
        released("v1", refusal(NOW)),
    ]);
    store.update();
    store.choose(Choice::NextDeployment);
    assert_eq!(store.issues(State::Resolved)[0]["newest_release"], "v1");
    store.now += DAY;
    for release in ["oldest", "old", "v0", "v1", "v2"] {
        store.receive(vec![released(release, refusal(store.now))]);
    }
    assert_eq!(store.standing(), json!(["next_deployment", false, 8]));
    store.receive(vec![released("v3", refusal(store.now))]);
    assert_eq!(store.standing(), json!(["todo", true, 9]));
}

#[test]
fn a_version_keeps_the_place_of_its_first_day_after_an_update_of_veille() {
    let mut store = Store::new();
    store.now = NOW - DAY;
    store.receive(vec![
        released("v1", refusal(store.now)),
        released("v2", entry(store.now, 7)),
    ]);
    // A server of the version before still answers.
    store.now = NOW;
    store.receive(vec![released("v1", refusal(NOW))]);
    store.update();
    store.choose(Choice::NextDeployment);
    assert_eq!(store.issues(State::Resolved)[0]["newest_release"], "v2");
}

#[test]
fn an_error_of_the_new_version_that_started_before_the_choice_brings_nothing_back() {
    let mut store = Store::waiting(refusal);
    store.receive(vec![
        released("v2", refusal(NOW - 1)),
        released("v1", refusal(store.now)),
    ]);
    assert_eq!(store.standing(), json!(["resolved", false, 7]));
}

#[test]
fn only_the_last_thousand_versions_are_known() {
    let mut store = Store::new();
    let release = |n| released(&format!("v{n}"), entry(NOW, 7));
    let known = |store: &Store| -> (u64, u64) {
        let db = store.files.read_durable().unwrap();
        let known = "SELECT count(*), max(id) FROM deployment";
        db.query_row(known, [], |row| row.try_into()).unwrap()
    };
    store.receive((0..999).map(release).collect());
    store.receive(vec![release(998), release(999), release(1000)]);
    assert_eq!(known(&store), (1000, 1001));
    // Someone invents them: neither more work, nor a new number each time.
    store.receive((2000..5000).map(release).collect());
    assert_eq!(known(&store), (1000, 2001));
    store.receive(vec![release(1)]);
    assert_eq!(known(&store), (1000, 2001));
    // One of those left out may be new.
    store.receive(vec![released("v4999", refusal(NOW))]);
    store.choose(Choice::NextDeployment);
    store.now += 60;
    store.receive(vec![released("v2500", refusal(store.now))]);
    assert_eq!(store.standing(), json!(["todo", true, 2]));
}
