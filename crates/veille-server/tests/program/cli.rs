//! The command line, the log and the files.
use crate::installation::{Installation, PASSWORD, Running, client, free_address, wait};
use nix::{
    sys::{signal::Signal, stat::Mode},
    unistd::{getuid, mkfifo},
};
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use std::{
    fs::{self, Permissions},
    io::Read,
    net::TcpListener,
    os::unix::{
        fs::{MetadataExt, PermissionsExt, chown, symlink},
        net::UnixStream,
    },
    path::{Path, PathBuf},
    process::Stdio,
    thread::{self, JoinHandle},
    time::Duration,
};

fn port(address: &str) -> &str {
    address.trim_end_matches("/\n").rsplit_once(':').unwrap().1
}

/// What it says when it refuses to start.
fn refusal(veille: &Installation) -> String {
    let mut running = veille.launch();
    wait("Veille starts", 15, || {
        running.0.try_wait().unwrap().is_some()
    });
    assert!(!running.wait().success());
    veille.read("log")
}

#[test]
fn a_first_start_needs_no_setting() {
    let veille = Installation::bare();
    assert!(!veille.run(&["health"]).status.success());
    // Asked too early, the address waits for Veille.
    fs::create_dir(veille.path("data")).unwrap();
    let mut asked = veille.command(&["url"]);
    let asked = asked.stdout(Stdio::piped()).spawn().unwrap();
    let first = veille.start();
    let url = String::from_utf8(asked.wait_with_output().unwrap().stdout).unwrap();
    let page = client().build().unwrap().get(url.trim()).send().unwrap();
    assert!(page.status().is_success());
    // The next application of the machine gets another port, and each one keeps its own.
    let neighbor = Installation::bare();
    let _running = neighbor.start();
    assert_ne!(neighbor.print(&["url"]), url);
    assert_eq!(port(&veille.read("data/address")), port(&url));
    let (status, _) = first.stop();
    assert!(status.success());
    let kept = free_address();
    fs::write(veille.path("data/address"), &kept).unwrap();
    let _again = veille.start();
    assert_eq!(port(&veille.print(&["url"])), port(&kept));
    for name in ["data", "data/password", "data/relay.key", "data/ca-key.pem"] {
        let meta = fs::metadata(veille.path(name)).unwrap();
        assert_eq!(meta.permissions().mode() & 0o077, 0, "{name}");
    }
}

#[test]
fn an_image_without_any_certificate_answers() {
    let veille = Installation::new()
        .with("SSL_CERT_FILE", "/dev/null")
        .with("SSL_CERT_DIR", "/nonexistent");
    // Ready means that "veille health" succeeds.
    let _running = veille.start();
    assert!(veille.print(&["url"]).starts_with("http://"));
}

#[test]
fn a_data_folder_already_in_use_is_refused_as_it_is() {
    let folder = |names: &[&str]| {
        let veille = Installation::bare();
        fs::create_dir(veille.path("data")).unwrap();
        for name in names {
            fs::write(veille.path("data").join(name), "").unwrap();
        }
        let mode = Permissions::from_mode(0o755);
        fs::set_permissions(veille.path("data"), mode).unwrap();
        veille
    };
    let veille = folder(&["other"]);
    let error = refusal(&veille);
    assert!(error.contains("VEILLE_DATA"), "{error}");
    assert!(error.contains("no veille.db"), "{error}");
    let owner = |name: &str| fs::metadata(veille.path(name)).unwrap().uid();
    assert_eq!(owner("data/other"), getuid().as_raw());
    let mode = fs::metadata(veille.path("data")).unwrap().permissions();
    assert_eq!(mode.mode() & 0o777, 0o755);
    assert_eq!(fs::read_dir(veille.path("data")).unwrap().count(), 1);

    // Nothing of someone else: what Git, macOS or a former Veille leaves in an empty folder.
    drop(folder(&[".gitkeep", ".gitignore", ".DS_Store"]).start());
    let former = Installation::bare();
    drop(former.start());
    let password = fs::read(former.path("data/password")).unwrap();
    for entry in fs::read_dir(former.path("data")).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            fs::remove_dir_all(path).unwrap();
        } else if path
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("veille.")
        {
            fs::remove_file(path).unwrap();
        }
    }
    drop(former.start());
    assert_eq!(fs::read(former.path("data/password")).unwrap(), password);

    // A new disk has this folder. A wrong setting stops the first start after the keys, before the database.
    let veille = folder(&["lost+found"]);
    let wrong = Installation::bare()
        .with("VEILLE_DATA", veille.setting("VEILLE_DATA"))
        .with("VEILLE_ALERT_WEBHOOK", "wrong");
    refusal(&wrong);
    assert!(veille.path("data/password").exists());
    assert!(!veille.path("data/veille.db").exists());
    drop(veille.start());
    // A restored backup belongs to who copied it.
    let address = free_address();
    fs::write(veille.path("data/address"), &address).unwrap();
    fs::remove_file(veille.path("data/veille.lock")).unwrap();
    let ours = getuid().as_raw();
    let names = || fs::read_dir(veille.path("data")).unwrap();
    for entry in names() {
        chown(entry.unwrap().path(), Some(ours), None).unwrap();
    }
    let _running = veille.start();
    for entry in names() {
        let entry = entry.unwrap();
        let owner = if ours == 0 { 10001 } else { ours };
        assert_eq!(entry.metadata().unwrap().uid(), owner, "{entry:?}");
    }
    // It read them: its address is still that of the last time.
    assert_eq!(veille.read("data/address"), address);
}

#[test]
fn started_as_root_it_becomes_an_account_without_rights() {
    let veille = Installation::new();
    // Its account must go through the folders that are created on the way.
    let folder = veille.path("new/folder");
    let veille = veille.with("VEILLE_DATA", folder.to_str().unwrap());
    // A restored backup belongs to who copied it. A link leads to a file that does not belong to Veille.
    fs::create_dir_all(folder.join("days")).unwrap();
    fs::write(folder.join("veille.lock"), "").unwrap();
    fs::write(folder.join("days/old"), "").unwrap();
    let elsewhere = veille.path("elsewhere");
    let file = elsewhere.join("file");
    fs::create_dir(&elsewhere).unwrap();
    fs::write(&file, "").unwrap();
    symlink(&elsewhere, folder.join("days/folder")).unwrap();
    symlink(&file, folder.join("days/link")).unwrap();
    // Opened as a folder, it would wait for a writer.
    mkfifo(&folder.join("days/pipe"), Mode::S_IRUSR).unwrap();
    let us = getuid().as_raw();
    // Its owner could replace the socket.
    let run = veille.path("run");
    fs::create_dir(&run).unwrap();
    if us == 0 {
        chown(&run, Some(10002), None).unwrap();
    }
    let running = veille.start();
    for ours in [&elsewhere, &file, &run] {
        assert_eq!(fs::metadata(ours).unwrap().uid(), us, "{}", ours.display());
    }
    let expected = if us == 0 { 10001 } else { us };
    for name in ["veille.db", "days", "days/old"] {
        let owner = fs::metadata(folder.join(name)).unwrap().uid();
        assert_eq!(owner, expected, "{name}");
    }
    // Even in a folder that was open to other accounts.
    for name in ["", "veille.db"] {
        let mode = fs::metadata(folder.join(name))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o077, 0, "{name}");
    }
    // Only Linux has this file.
    let status = fs::read_to_string(format!("/proc/{}/status", running.id()));
    let status = status.unwrap_or_default();
    if us == 0 && !status.is_empty() {
        for expected in [
            "Uid:\t10001\t10001\t10001\t10001\n",
            "Gid:\t10001\t10001\t10001\t10001\n",
            "Groups:\t \n",
            "CapPrm:\t0000000000000000\n",
            "CapEff:\t0000000000000000\n",
            "NoNewPrivs:\t1\n",
        ] {
            assert!(status.contains(expected), "{expected}{status}");
        }
    }
}

#[test]
fn a_folder_that_the_account_of_veille_cannot_reach_is_named() {
    if !getuid().is_root() {
        return;
    }
    let veille = Installation::new();
    let closed = veille.path("closed");
    fs::create_dir(&closed).unwrap();
    fs::set_permissions(&closed, Permissions::from_mode(0o700)).unwrap();
    let data = closed.join("data").display().to_string();
    let error = refusal(&veille.with("VEILLE_DATA", &data));
    assert!(
        error.contains("VEILLE_DATA") && error.contains("10001"),
        "{error}"
    );
}

#[test]
fn a_relay_started_as_root_does_not_need_its_folder() {
    if !getuid().is_root() {
        return;
    }
    let veille = Installation::new();
    let _server = veille.start();
    let relay = veille.relay();
    let closed = relay.path("closed");
    let project = closed.join("project");
    fs::create_dir_all(&project).unwrap();
    fs::set_permissions(&closed, Permissions::from_mode(0o700)).unwrap();
    drop(relay.start_in(&project));
}

#[test]
fn a_command_never_creates_the_data_folder() {
    let veille = Installation::bare();
    for arguments in [
        &["health"][..],
        &["url"],
        &["mcp"],
        &["mcp", "--revoke"],
        &["relay-env", "veille.test"],
    ] {
        let output = veille.run(arguments);
        let error = String::from_utf8(output.stderr).unwrap();
        assert!(error.contains("VEILLE_DATA"), "{error}");
        assert!(!veille.path("data").exists(), "{arguments:?}");
    }
}

#[test]
fn a_relay_says_that_it_is_one() {
    let relay = Installation::bare().with("VEILLE_SERVER", "veille.test");
    for arguments in [
        &["url"][..],
        &["mcp"],
        &["test-alerts"],
        &["relay-env", "veille.test"],
    ] {
        let output = relay.run(arguments);
        let error = String::from_utf8(output.stderr).unwrap();
        assert!(!output.status.success());
        assert!(error.contains("this program is a relay"), "{error}");
    }
    // Except its health: this one does not run.
    let output = relay.run(&["health"]);
    let error = String::from_utf8(output.stderr).unwrap();
    assert!(!output.status.success());
    assert!(error.contains("No such file"), "{error}");
}

#[test]
fn a_damaged_file_of_the_data_folder_is_named() {
    let veille = Installation::bare();
    drop(veille.start());
    // Veille reads the second one first.
    for name in ["veille.db", "ca-key.pem"] {
        fs::write(veille.path("data").join(name), "damaged").unwrap();
        let error = refusal(&veille);
        assert!(error.contains(name), "{error}");
    }
}

#[test]
fn a_shared_folder_is_never_taken_for_the_socket() {
    let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o7777;
    let folder = |mode: u32, names: &[&str]| {
        let veille = Installation::bare();
        let folder = veille.path("shared");
        fs::create_dir(&folder).unwrap();
        for name in names {
            fs::write(folder.join(name), "").unwrap();
        }
        fs::set_permissions(&folder, Permissions::from_mode(mode)).unwrap();
        let socket = folder.join("events.sock");
        (
            veille.with("VEILLE_SOCKET", socket.to_str().unwrap()),
            folder,
        )
    };
    // What "php artisan veille" puts next to its socket, opened by a deployment.
    let ours = [
        ".gitignore",
        "data",
        "veille-1.2.3",
        "events.sock.pid",
        ".DS_Store",
    ];
    for (before, names, after) in [
        // Nobody else can write to it.
        (0o755, &["other"][..], 0o755),
        (0o700, &["other"], 0o700),
        (0o775, &ours, 0o711),
        (0o777, &[], 0o711),
        (0o700, &[], 0o711),
    ] {
        let (veille, folder) = folder(before, names);
        let _running = veille.start();
        assert_eq!(mode(&folder), after, "{before:o} {names:?}");
    }
    let refused = |(veille, folder): (Installation, PathBuf)| {
        let before = mode(&folder);
        let error = refusal(&veille);
        assert!(error.contains("VEILLE_SOCKET"), "{error}");
        assert!(error.contains("a folder of its own"), "{error}");
        assert_eq!(mode(&folder), before);
    };
    // A link could lead to the folder of another program.
    let (veille, elsewhere) = folder(0o700, &[]);
    let link = veille.path("link");
    symlink(&elsewhere, &link).unwrap();
    let veille = veille.with("VEILLE_SOCKET", link.join("events.sock").to_str().unwrap());
    refusal(&veille);
    assert_eq!(mode(&elsewhere), 0o700);

    refused(folder(0o775, &["other"]));
    refused(folder(0o1777, &[]));
    if getuid().is_root() {
        let theirs = folder(0o755, &["other"]);
        chown(&theirs.1, Some(10002), None).unwrap();
        refused(theirs);
    }
}

/// As in a pod: the volume belongs to root and is open to all, and nothing runs as root.
#[test]
fn an_account_without_rights_listens_in_the_folder_that_root_opened_for_it() {
    if !getuid().is_root() {
        return;
    }
    let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o7777;
    let opened = |mode: u32| {
        let veille = Installation::new().without_rights();
        let folder = veille.path("run");
        fs::create_dir(&folder).unwrap();
        fs::set_permissions(&folder, Permissions::from_mode(mode)).unwrap();
        (veille, folder)
    };
    // An empty volume of Kubernetes, then one with a group.
    for before in [0o777, 0o2777] {
        let (veille, folder) = opened(before);
        // Started again, it finds its own files.
        for _ in 0..2 {
            let _running = veille.start();
            assert_eq!(mode(&folder), before, "{before:o}");
            assert_eq!(mode(&folder.join("events.sock")), 0o622);
        }
    }
    // An agent that came first noted its losses in a file of its own.
    let (veille, folder) = opened(0o777);
    let losses = folder.join("events.sock.lost");
    fs::write(&losses, "").unwrap();
    let _running = veille.start();
    assert_eq!(mode(&losses), 0o622);

    // As "/tmp", or a volume in memory: an agent that came first would keep the file of its losses for itself.
    let (sticky, _) = opened(0o1777);
    // Its owner is not root, and could replace the socket.
    let (theirs, folder) = opened(0o777);
    chown(&folder, Some(10002), None).unwrap();
    for veille in [sticky, theirs] {
        let error = refusal(&veille);
        assert!(error.contains("a folder of its own"), "{error}");
    }
}

#[test]
fn a_second_program_takes_neither_the_socket_nor_the_data_of_the_first() {
    let veille = Installation::bare();
    let running = veille.start();
    for shared in ["VEILLE_SOCKET", "VEILLE_DATA"] {
        let second = Installation::bare().with(shared, veille.setting(shared));
        let error = refusal(&second);
        assert!(error.contains(shared), "{error}");
        assert!(error.contains("Veille already runs"), "{error}");
    }
    assert!(veille.run(&["health"]).status.success());
    // Killed, it leaves its files, not its locks.
    drop(running);
    let _again = veille.start();
}

#[test]
fn a_wrong_setting_is_named_without_its_secret() {
    for (name, value) in [
        ("VEILLE_PASSWORD", "hidden-value"),
        ("VEILLE_PUBLIC_URL", "veille:hidden-value@shop.test"),
        ("VEILLE_ALERT_WEBHOOK", "hidden-value"),
        ("VEILLE_HEARTBEAT_URL", "hidden-value"),
        ("VEILLE_REPOSITORY", "https://veille:hidden-value@shop.test"),
        ("VEILLE_ALERT_SMTP", "smtp://me:hidden-value"),
        ("VEILLE_LISTEN", "nowhere"),
        ("VEILLE_RELAY_LISTEN", "nowhere"),
        ("VEILLE_RETENTION_DAYS", "0"),
        ("VEILLE_SOCKET", "relative.sock"),
        ("VEILLE_DATA", "/dev/null/data"),
        ("VEILLE_KEY", "hidden-value"),
        ("VEILLE_CA_KEY", "hidden-value"),
        ("VEILLE_ASSISTANT_KEY", "hidden-value"),
        ("VEILLE_CA", "hidden-value"),
    ] {
        let mut veille = Installation::bare().with(name, value);
        if name == "VEILLE_CA" {
            veille = veille
                .with("VEILLE_SERVER", "127.0.0.1")
                .with("VEILLE_KEY", &"a".repeat(64));
        }
        if name == "VEILLE_ALERT_SMTP" {
            veille = veille.with("VEILLE_ALERT_EMAIL", "a@b.test");
        }
        let error = refusal(&veille);
        assert!(error.contains(name), "{name}: {error}");
        assert!(!error.contains("hidden-value"), "{error}");
    }
}

#[test]
fn a_start_refused_for_a_port_keeps_the_losses_of_the_agents() {
    let taken = TcpListener::bind("localhost:0").unwrap();
    // A name takes a moment to be resolved: the socket would be read meanwhile.
    let address = format!("localhost:{}", taken.local_addr().unwrap().port());
    for port in ["VEILLE_LISTEN", "VEILLE_RELAY_LISTEN"] {
        let veille = Installation::bare().with(port, &address);
        fs::create_dir(veille.path("run")).unwrap();
        let losses = veille.path("run/events.sock.lost");
        fs::write(&losses, 4_u32.to_be_bytes()).unwrap();
        let error = refusal(&veille);
        assert!(error.contains(port), "{error}");
        assert_eq!(fs::read(&losses).unwrap(), 4_u32.to_be_bytes());
    }
}

#[test]
fn an_empty_setting_is_an_absent_one() {
    let veille = Installation::bare()
        .with("VEILLE_LISTEN", "")
        .with("VEILLE_PASSWORD", "")
        .with("VEILLE_RETENTION_DAYS", "")
        .with("VEILLE_ALERT_WEBHOOK", "")
        .with("VEILLE_SERVER", "");
    let _running = veille.start();
    assert_eq!(veille.read("data/password").len(), 64);
}

#[test]
fn the_log_holds_no_secret_and_survives_a_closed_terminal() {
    let veille = Installation::new();
    let child = veille.command(&[]).stderr(Stdio::piped()).spawn();
    let mut running = Running(child.unwrap());
    let mut log = running.0.stderr.take().unwrap();
    wait("Veille is not ready", 15, || {
        veille.run(&["health"]).status.success()
    });
    let mut start = vec![0; 4096];
    let size = log.read(&mut start).unwrap();
    let start = String::from_utf8_lossy(&start[..size]);
    let key = veille.read("data/relay.key");
    assert!(start.contains("Veille is ready"), "{start}");
    assert!(
        !start.contains(PASSWORD) && !start.contains(&key),
        "{start}"
    );
    drop(log);
    // It writes a line, for a loss, without anyone to read it.
    fs::write(veille.path("run/events.sock.lost"), 4_u32.to_be_bytes()).unwrap();
    wait("the loss is not counted", 15, || {
        veille.losses("agent") == 4
    });
    assert_eq!(running.0.try_wait().unwrap(), None);
}

#[test]
fn a_relay_is_configured_by_one_command() {
    let veille = Installation::new();
    let _running = veille.start();
    let access = veille.print(&["relay-env", "veille.test"]);
    let names = access.lines().map(|line| line.split_once('=').unwrap().0);
    assert_eq!(
        names.collect::<Vec<_>>(),
        ["VEILLE_SERVER", "VEILLE_KEY", "VEILLE_CA"]
    );
    assert!(access.starts_with("VEILLE_SERVER=veille.test\n"));
}

/// The address of a webhook, then the only request that it receives.
pub fn webhook() -> (String, JoinHandle<String>) {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}/hidden-value", server.local_addr().unwrap());
    let request = thread::spawn(move || {
        use std::io::Write;
        let (mut stream, _) = server.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut request = Vec::new();
        while !request.ends_with(b"}") {
            let mut part = [0; 1024];
            let size = stream.read(&mut part).unwrap();
            request.extend_from_slice(&part[..size]);
        }
        stream
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n")
            .unwrap();
        String::from_utf8(request).unwrap()
    });
    (address, request)
}

#[test]
fn an_error_becomes_an_issue_and_an_alert() {
    let (address, request) = webhook();
    let veille = Installation::new()
        .with("VEILLE_ALERT_WEBHOOK", &address)
        // As "veille url" prints it.
        .with(
            "VEILLE_PUBLIC_URL",
            "https://veille:hidden-value@veille.test/",
        );
    let _running = veille.start();
    veille.agent().fail_job_from("Shop", "ImportOrders");
    wait("no alert is sent", 30, || request.is_finished());
    let request = request.join().unwrap();
    assert!(request.contains("ImportOrders"), "{request}");
    // The only application needs no name.
    assert!(!request.contains("[Shop]"), "{request}");
    assert!(
        request.contains(r#"\nhttps://veille.test/issues/1?period=7d"}"#),
        "{request}"
    );
    let key = &veille.json("/api/jobs")[0]["key"];
    let runs = veille.json(&format!("/api/runs/job/{}", key.as_str().unwrap()));
    assert_eq!(runs[0]["status"], 500);
    let issues = veille.json("/api/issues?state=todo");
    let path = format!("/api/issues/{}", issues["issues"][0]["id"]);
    assert_eq!(veille.json(&path)["issue"]["label"], "ImportOrders");
    let choice = veille.request(Method::PATCH, &path);
    let answer = choice.json(&json!({"state": "resolved"})).send().unwrap();
    assert_eq!(answer.status(), StatusCode::NO_CONTENT);
    assert_eq!(
        veille.json("/api/issues?state=todo"),
        json!({"issues": [], "more": false})
    );
    let erase = || veille.request(Method::DELETE, &path).send().unwrap();
    assert_eq!(erase().status(), StatusCode::NO_CONTENT);
    assert_eq!(erase().status(), StatusCode::NOT_FOUND);
    assert_eq!(
        veille.json(&format!("/api/runs/job/{}", key.as_str().unwrap())),
        json!([])
    );
}

#[test]
fn a_user_is_erased_by_the_fingerprint_that_their_trace_shows() {
    let veille = Installation::new();
    let _running = veille.start();
    let values = json!({"user": u64::MAX - 1, "trace_id": 7});
    veille.agent().send_with("GET /orders", &values);
    let trace = || veille.json("/api/traces/7");
    wait("no trace is written", 10, || trace() != json!([]));
    let trace_shows = trace();
    let mut entries = trace_shows.as_array().unwrap().iter();
    let user = entries.find_map(|entry| entry["user"].as_str()).unwrap();
    let path = format!("/api/users/{user}");
    let erase = || veille.request(Method::DELETE, &path).send().unwrap();
    assert_eq!(erase().status(), StatusCode::NO_CONTENT);
    assert_eq!(trace(), json!([]));
    assert_eq!(erase().status(), StatusCode::NOT_FOUND);
}

#[test]
fn a_monitoring_service_hears_that_veille_works() {
    let service = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}/ping", service.local_addr().unwrap());
    let veille = Installation::new().with("VEILLE_HEARTBEAT_URL", &address);
    let _running = veille.start();
    let heard = thread::spawn(move || {
        let mut start = [0; 9];
        service.accept().unwrap().0.read_exact(&mut start).unwrap();
        start
    });
    wait("no heartbeat is sent", 30, || heard.is_finished());
    assert_eq!(&heard.join().unwrap(), b"GET /ping");
}

#[test]
fn test_alerts_reach_the_channel_or_fail() {
    let (address, request) = webhook();
    let veille = Installation::bare().with("VEILLE_ALERT_WEBHOOK", &address);
    assert_eq!(veille.print(&["test-alerts"]).trim(), "webhook: sent");
    assert!(request.join().unwrap().contains(r#"{"text":"Veille: "#));
    // Nobody listens any more.
    let mail = Installation::bare()
        .with("VEILLE_ALERT_EMAIL", "a@b.test")
        .with("VEILLE_ALERT_SMTP", "smtp://me:hidden-value@127.0.0.1:1");
    for (broken, told) in [
        (veille, "webhook: failed"),
        (mail, "email: failed"),
        (Installation::bare(), "no channel"),
    ] {
        let output = broken.run(&["test-alerts"]);
        assert!(!output.status.success());
        let error = String::from_utf8(output.stderr).unwrap();
        assert!(error.contains(told), "{error}");
        assert!(!error.contains("hidden-value"), "{error}");
    }
}

#[test]
fn an_application_of_another_account_reaches_the_socket() {
    let veille = Installation::bare();
    let socket = veille.path("new/folder/events.sock");
    let veille = veille.with("VEILLE_SOCKET", socket.to_str().unwrap());
    let _running = veille.start();
    for folder in socket.ancestors().skip(1).take(2) {
        let mode = fs::metadata(folder).unwrap().permissions().mode();
        assert_eq!(mode & 0o011, 0o011, "{}", folder.display());
    }
}

#[test]
fn a_frozen_program_is_not_healthy() {
    let veille = Installation::new();
    let running = veille.start();
    running.signal(Signal::SIGSTOP);
    assert!(!veille.run(&["health"]).status.success());
    running.signal(Signal::SIGCONT);
    assert!(veille.run(&["health"]).status.success());
}

#[test]
fn a_stop_during_the_start_is_clean() {
    let veille = Installation::new();
    let _server = veille.start();
    let relay = veille.relay();
    for _ in 0..10 {
        let running = relay.launch();
        while UnixStream::connect(relay.setting("VEILLE_SOCKET")).is_err() {
            thread::yield_now();
        }
        assert!(running.stop().0.success());
    }
}

#[test]
fn a_stop_is_fast_and_clean() {
    let veille = Installation::new();
    for signal in [Signal::SIGTERM, Signal::SIGINT] {
        let mut running = veille.start();
        running.signal(signal);
        assert!(running.wait().success(), "{signal}");
    }
}

#[test]
fn the_log_is_searched_as_soon_as_it_is_written_and_after_a_new_start() {
    let veille = Installation::new();
    let running = veille.start();
    assert_eq!(veille.json("/api/log")["any"], false);
    let agent = veille.agent();
    agent.log(&json!({"trace_id": 9, "status": 200, "label": "Order 290255 received"}));
    agent
        .log(&json!({"trace_id": 9, "status": 400, "label": "Order 290255 refused, 50% of stock"}));
    let messages = |search: &str| -> Vec<Value> {
        let page = veille.json(&format!("/api/log?{search}"));
        let lines = page["lines"].as_array().unwrap().iter();
        lines.map(|line| line["message"].clone()).collect()
    };
    wait("the lines are not stored", 15, || messages("").len() == 2);
    running.stop();
    let _running = veille.start();
    assert_eq!(
        messages("q=ORDER+290255"),
        [
            "Order 290255 refused, 50% of stock",
            "Order 290255 received"
        ]
    );
    assert_eq!(messages("q=50%25&level=400").len(), 1);
    assert!(messages("q=290").is_empty());
    assert_eq!(veille.json("/api/traces/9").as_array().unwrap().len(), 2);
}
