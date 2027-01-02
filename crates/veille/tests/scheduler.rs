//! A scheduler and the command it starts in another process: this program, which is then the application.
#![cfg(test)]

mod support;

use laravel::Application;
use std::{
    env,
    os::unix::net::UnixListener,
    path::Path,
    process::{Command, ExitCode},
};
use support::Received;
use veille::laravel::VeilleServiceProvider;
use veille_protocol::{Event, Frame, Kind, flag};

const SOCKET: &str = "VEILLE_SOCKET";
/// Another task runs the same command once a year.
const DUE: &str = "reports:send (* * * * *)";

#[laravel::console::command("reports:send")]
async fn send_reports(#[arg(long)] key: String) -> laravel::Result<()> {
    Err(std::io::Error::other(format!("no reader for {key}")).into())
}

fn application() -> ExitCode {
    Application::configure()
        .with_providers(|providers| {
            providers.add(VeilleServiceProvider::new());
        })
        .with_commands(|commands, _| {
            commands.add::<send_reports>();
        })
        .with_schedule(|schedule, _| {
            schedule.command("reports:send --key='a b'");
            schedule.command("reports:send --key=c");
            schedule.command("reports:send --key=d").yearly();
            schedule.call(async || {}).name("");
        })
        .create()
        .run()
}

/// Laravel starts the commands of its scheduler with the program that runs, so this one has no test harness.
fn main() -> ExitCode {
    if env::var_os(SOCKET).is_some() {
        return application();
    }
    let key = "base64:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=";
    a_scheduled_command_belongs_to_the_trace_of_its_task(key);
    // Without a key, the arguments are left out: both tasks share a trace.
    a_scheduled_command_belongs_to_the_trace_of_its_task("");
    a_command_that_no_scheduler_started_has_its_own_trace();
    ExitCode::SUCCESS
}

/// Runs the application, which fails, in a folder where a Veille listens.
fn run(folder: &Path, key: &str, arguments: &[&str]) -> Received {
    let socket = folder.join("events.sock");
    let received = Received::default();
    received.listen(UnixListener::bind(&socket).unwrap());
    let status = Command::new(env::current_exe().unwrap())
        .args(arguments)
        .current_dir(folder)
        .envs([
            ("APP_ENV", "local"),
            ("APP_KEY", key),
            ("CACHE_STORE", "memory"),
            // As in a container. The list of the tasks goes there too.
            ("LOG_CHANNEL", "stdout"),
            ("LOG_LEVEL", "debug"),
        ])
        .env(SOCKET, &socket)
        .status()
        .unwrap();
    assert!(!status.success());
    received
}

fn a_scheduled_command_belongs_to_the_trace_of_its_task(key: &str) {
    let folder = tempfile::tempdir().unwrap();
    let received = run(folder.path(), key, &["schedule:run"]);
    let traces = ["a b", "c"].map(|argument| {
        let message = format!("no reader for {argument}");
        let command = received.event(|event| event.message == message);
        assert_eq!((command.kind, command.status), (Kind::Command, 500));
        // Laravel does not say it, and only Linux lets a process read what started it.
        let linked = cfg!(target_os = "linux");
        assert_eq!(command.has(flag::COUNTED), linked);
        let is_task =
            |event: &Event| event.kind == Kind::Task && event.trace_id == command.trace_id;
        if linked {
            let task = received.event(is_task);
            assert_eq!((task.status, &*task.exception_class), (500, ""));
            assert_eq!(&*task.label, DUE);
        }
        command.trace_id
    });
    let tasks = received.find(|frame| match frame {
        Frame::Schedule(schedule) => Some(schedule.tasks.clone()),
        Frame::Application(_) | Frame::Event(_) => None,
    });
    let names: Vec<_> = tasks.iter().map(|(name, _)| &**name).collect();
    let later = "reports:send (0 0 1 1 *)";
    assert_eq!(names, [DUE, DUE, later, "unnamed task"]);
    assert_eq!(
        traces[0] == traces[1],
        key.is_empty() && cfg!(target_os = "linux")
    );
}

fn a_command_that_no_scheduler_started_has_its_own_trace() {
    let folder = tempfile::tempdir().unwrap();
    // The arguments are those that a scheduler gives.
    let arguments = ["--no-interaction", "reports:send", "--key=c"];
    let received = run(folder.path(), "", &arguments);
    let command = received.event(|event| event.kind == Kind::Command);
    assert!(!command.has(flag::COUNTED));
}
