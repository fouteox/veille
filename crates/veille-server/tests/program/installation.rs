//! A new installation, stopped and deleted with its test.
use crate::agent::Agent;
use nix::{
    sys::signal::{Signal, kill},
    unistd::Pid,
};
use reqwest::{
    Method, StatusCode,
    blocking::{Client, ClientBuilder, RequestBuilder, Response},
};
use rustls::crypto::aws_lc_rs;
use serde_json::Value;
use std::{
    fs::{self, File, Permissions},
    iter,
    net::TcpStream,
    os::unix::{fs::PermissionsExt, process::CommandExt},
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Output, Stdio},
    sync::atomic::{AtomicU16, Ordering},
    thread,
    time::{Duration, Instant},
};
use tempfile::TempDir;

pub const PASSWORD: &str = "a password for the tests";

/// A free port, that no other test gets, nor the connections of this machine: they take theirs above 32,767.
pub fn free_address() -> String {
    static NEXT: AtomicU16 = AtomicU16::new(20_000);
    let mut addresses =
        iter::repeat_with(|| format!("127.0.0.1:{}", NEXT.fetch_add(1, Ordering::Relaxed)));
    // Opening it to know would hold it longer on macOS, where a program started at this moment inherits the socket.
    let is_free = |address: &String| TcpStream::connect(address).is_err();
    addresses.find(is_free).unwrap()
}

/// Asks again until it is true.
pub fn wait(what: &str, seconds: u64, mut ready: impl FnMut() -> bool) {
    let start = Instant::now();
    while !ready() {
        assert!(start.elapsed().as_secs() < seconds, "{what}");
        thread::sleep(Duration::from_millis(100));
    }
}

pub fn client() -> ClientBuilder {
    // The first test installs it for all.
    let _ = aws_lc_rs::default_provider().install_default();
    // Without the authorities of the system: a machine can have none.
    Client::builder()
        .tls_certs_only([])
        .no_proxy()
        .timeout(Duration::from_secs(8))
}

pub struct Installation {
    folder: TempDir,
    settings: Vec<(String, String)>,
    /// Another account than that of the tests.
    account: Option<u32>,
}

impl Installation {
    /// Without any setting, except its two paths.
    pub fn bare() -> Self {
        let mut bare = Self {
            folder: tempfile::tempdir().unwrap(),
            settings: vec![],
            account: None,
        };
        for (name, path) in [
            ("VEILLE_DATA", "data"),
            ("VEILLE_SOCKET", "run/events.sock"),
        ] {
            let path = bare.path(path).display().to_string();
            bare = bare.with(name, &path);
        }
        bare
    }

    /// With a dashboard and an entry for the relays.
    pub fn new() -> Self {
        Self::bare()
            .with("VEILLE_LISTEN", &free_address())
            .with("VEILLE_RELAY_LISTEN", &free_address())
            .with("VEILLE_PASSWORD", PASSWORD)
    }

    pub fn with(mut self, name: &str, value: &str) -> Self {
        self.settings.push((name.into(), value.into()));
        self
    }

    /// Started by root under another account, which can write in this folder.
    pub fn without_rights(mut self) -> Self {
        self.account = Some(10001);
        let open = Permissions::from_mode(0o777);
        fs::set_permissions(self.folder.path(), open).unwrap();
        self
    }

    pub fn setting(&self, name: &str) -> &str {
        let mut settings = self.settings.iter();
        &settings.find(|(known, _)| known == name).unwrap().1
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.folder.path().join(name)
    }

    pub fn read(&self, name: &str) -> String {
        fs::read_to_string(self.path(name)).unwrap()
    }

    pub fn command(&self, arguments: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_veille"));
        command
            .args(arguments)
            .env_clear()
            .envs(self.settings.clone());
        // Even with the same account, `uid` would take away the groups of root, that Veille has to give up itself.
        if let Some(account) = self.account {
            command.uid(account);
        }
        command
    }

    pub fn run(&self, arguments: &[&str]) -> Output {
        self.command(arguments).output().unwrap()
    }

    /// The standard output of a command that succeeds.
    pub fn print(&self, arguments: &[&str]) -> String {
        let output = self.run(arguments);
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stdout).unwrap()
    }

    /// Its log is in the file "log".
    pub fn launch(&self) -> Running {
        self.spawn(self.command(&[]))
    }

    fn spawn(&self, mut command: Command) -> Running {
        let log = File::options()
            .create(true)
            .append(true)
            .open(self.path("log"));
        let child = command.stderr(log.unwrap()).stdout(Stdio::null()).spawn();
        Running(child.unwrap())
    }

    /// Ready to receive, and to answer unless it is a relay.
    pub fn start(&self) -> Running {
        self.wait_until_ready(self.launch())
    }

    pub fn start_in(&self, folder: &Path) -> Running {
        let mut command = self.command(&[]);
        command.current_dir(folder);
        self.wait_until_ready(self.spawn(command))
    }

    /// From a session that lets each program open this number of files, unless the program asks for more.
    pub fn start_with_files(&self, count: u32) -> Running {
        let mut command = Command::new("sh");
        command
            .args(["-c", &format!("ulimit -Sn {count}; exec \"$0\"")])
            .arg(env!("CARGO_BIN_EXE_veille"))
            .env_clear()
            .envs(self.settings.clone());
        self.wait_until_ready(self.spawn(command))
    }

    fn wait_until_ready(&self, mut running: Running) -> Running {
        wait("Veille is not ready", 15, || {
            let ended = running.0.try_wait().unwrap();
            assert_eq!(ended, None, "{}", self.read("log"));
            self.run(&["health"]).status.success()
        });
        running
    }

    /// The relay of another machine, which sends to this installation.
    pub fn relay(&self) -> Self {
        let address = self.setting("VEILLE_RELAY_LISTEN");
        let access = self.print(&["relay-env", address]);
        let lines = access.lines().filter_map(|line| line.split_once('='));
        lines.fold(Self::bare(), |relay, (name, value)| relay.with(name, value))
    }

    pub fn agent(&self) -> Agent {
        Agent {
            socket: self.setting("VEILLE_SOCKET").into(),
        }
    }

    /// A request to the dashboard, without its password.
    pub fn anonymous(&self, method: Method, path: &str) -> RequestBuilder {
        let address = self.setting("VEILLE_LISTEN");
        client()
            .build()
            .unwrap()
            .request(method, format!("http://{address}{path}"))
    }

    pub fn request(&self, method: Method, path: &str) -> RequestBuilder {
        self.anonymous(method, path)
            .basic_auth("veille", Some(PASSWORD))
    }

    pub fn get(&self, path: &str) -> Response {
        self.request(Method::GET, path).send().unwrap()
    }

    pub fn json(&self, path: &str) -> Value {
        let response = self.get(path);
        assert_eq!(response.status(), StatusCode::OK, "{path}");
        response.json().unwrap()
    }

    /// How many entries this route has received.
    pub fn hits(&self, route: &str) -> u64 {
        let routes = self.json("/api/routes?period=1h");
        let mut routes = routes.as_array().unwrap().iter();
        let found = routes.find(|found| found["label"] == route);
        found.map_or(0, |found| found["hits"].as_u64().unwrap())
    }

    /// The events lost for this reason.
    pub fn losses(&self, reason: &str) -> u64 {
        let losses = self.json("/api/losses?period=1h");
        let losses = losses.as_array().unwrap().iter();
        let ours = losses.filter(|loss| loss["reason"] == reason);
        ours.map(|loss| loss["events"].as_u64().unwrap()).sum()
    }
}

/// Killed with its test.
pub struct Running(pub Child);

impl Running {
    pub fn id(&self) -> u32 {
        self.0.id()
    }

    pub fn signal(&self, signal: Signal) {
        kill(Pid::from_raw(self.0.id().cast_signed()), signal).unwrap();
    }

    pub fn wait(&mut self) -> ExitStatus {
        self.0.wait().unwrap()
    }

    /// As `systemctl stop` or `docker stop`.
    pub fn stop(mut self) -> (ExitStatus, Duration) {
        let start = Instant::now();
        self.signal(Signal::SIGTERM);
        (self.wait(), start.elapsed())
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
