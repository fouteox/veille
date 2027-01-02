//! The scheduled tasks: their names, and when each must run next.
use super::{launch, running::Running};
use crate::{entry::TaskNames, masking, worker::Queue};
use laravel::{
    event::Event,
    process,
    schedule::{
        TaskInfo,
        events::{ScheduledTaskFailed, ScheduledTaskFinished, ScheduledTaskStarting},
    },
    time::Timestamp,
};
use serde::Deserialize;
use std::time::Duration;
use veille_protocol::{MAX_EVENT, MAX_NAME, Schedule};

/// The task of this package. It is not recorded.
pub(crate) const ANNOUNCEMENT: &str = "veille:announce-schedule";
pub(super) const UNNAMED: &str = "unnamed task";
const SYSTEM_COMMAND: &str = "system command";
/// How Laravel names a callback without a name.
const CLOSURE: &str = "Closure at: ";
/// Room for the rest of the frame, and for what each task takes beside its name.
const HEADER: usize = 32;
const TASK_HEADER: usize = 8;

/// A task, as "schedule:list --json" describes it.
#[derive(Deserialize)]
struct Listed {
    /// The name given by the application.
    description: Option<String>,
    expression: String,
    command: String,
    next_due_date: String,
    environments: Vec<String>,
}

pub(crate) async fn starting(event: Event<ScheduledTaskStarting>) {
    rename(&event.task);
    let Some(running) = Running::current() else {
        return;
    };
    if let Some(trace) = launch::trace_of(&event.task, running.trace().sample_percent) {
        running.update(|entry| entry.trace = trace);
        running.share_trace();
    }
}

/// What the task leaves in the background keeps its span open. The error of a task comes later.
pub(crate) async fn finished(event: Event<ScheduledTaskFinished>) {
    if let Some(running) = Running::current()
        && event.result.error.is_none()
    {
        running.finish(200);
    }
}

/// Without a start when what decides whether the task runs has failed.
pub(crate) async fn failed(event: Event<ScheduledTaskFailed>) {
    rename(&event.result.task);
}

/// Here only, Laravel tells the name of a task from its command.
fn rename(task: &TaskInfo) {
    if let Some(running) = Running::current() {
        running.update(|entry| {
            entry.label = name_of(&task.name, task.command.as_deref());
            entry.schedule.clone_from(&task.expression);
        });
    }
}

fn name_of(name: &str, command: Option<&str>) -> String {
    match command {
        Some(command) if is_command(name, command) => command_name(command),
        _ => given_name(name),
    }
}

/// The name given by the application, which may be empty.
fn given_name(name: &str) -> String {
    let name = masking::message(name, "").value;
    if name.is_empty() {
        return UNNAMED.to_owned();
    }
    name
}

/// Without a name, a task has that of its command, then its arguments.
fn is_command(name: &str, command: &str) -> bool {
    name.strip_prefix(command)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(char::is_whitespace))
}

/// Without its arguments: a password may be among them.
fn command_name(command: &str) -> String {
    let program = command.split_whitespace().next().unwrap_or_default();
    let is_readable = |letter: char| {
        letter.is_ascii_alphanumeric() || matches!(letter, '_' | ':' | '.' | '/' | '-')
    };
    let name = program.rsplit('/').next().unwrap_or_default();
    if name.is_empty() || !program.chars().all(is_readable) {
        return SYSTEM_COMMAND.to_owned();
    }
    name.to_owned()
}

/// Lets Veille notice the task that does not come. A failure must not become one of the scheduler.
pub(crate) async fn announce(queue: Queue) {
    let start_us = crate::entry::now_us();
    let listed = list().await.ok();
    queue.announce(listed.map(|(names, tasks)| (names, Schedule { start_us, tasks })));
}

/// Laravel only lists its tasks through this command.
async fn list() -> laravel::Result<(TaskNames, Vec<(String, u32)>)> {
    let program = std::env::current_exe()?;
    let list = process::Process::new([
        program.as_os_str(),
        "schedule:list".as_ref(),
        "--json".as_ref(),
    ]);
    let result = list
        // What the application logs there would hide the list.
        .env("LOG_STDOUT_LEVEL", "off")
        .timeout(Duration::from_secs(30))
        .run()
        .await?
        .ensure_successful()?;
    next_runs(&result.output(), &laravel::config().app.env.to_string())
}

/// The names of the tasks of this environment. Then the masked name and the next date of each, as many as a frame can
/// hold.
fn next_runs(list: &str, environment: &str) -> laravel::Result<(TaskNames, Vec<(String, u32)>)> {
    let mut listed: Vec<Listed> = serde_json::from_str(list)?;
    listed.retain(|task| {
        task.description.as_deref() != Some(ANNOUNCEMENT)
            && (task.environments.is_empty()
                || task.environments.iter().any(|name| name == environment))
    });
    let mut names = TaskNames::default();
    for task in &listed {
        names.add(task.name(), task.expression.clone());
    }
    let mut size = HEADER;
    let tasks = listed
        .iter()
        .filter_map(|task| {
            let name = names.of(task.name(), &task.expression);
            Some((masking::Text::line(&name, MAX_NAME).value, task.next_run()?))
        })
        .take_while(|(name, _)| {
            size += name.len() + TASK_HEADER;
            size <= MAX_EVENT
        });
    let tasks = tasks.collect();
    Ok((names, tasks))
}

impl Listed {
    /// The same as that of its entries.
    fn name(&self) -> String {
        match &self.description {
            Some(name) => given_name(name),
            None if self.command.starts_with(CLOSURE) => given_name(&self.command),
            None => command_name(self.command.strip_prefix("app ").unwrap_or(&self.command)),
        }
    }

    fn next_run(&self) -> Option<u32> {
        let date = Timestamp::strptime("%Y-%m-%d %H:%M:%S %:z", &self.next_due_date);
        date.ok()?.as_second().try_into().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_task_is_announced_with_the_name_of_its_entries_and_its_next_date() {
        let list = r#"[
            {"expression": "* * * * *", "command": "app reports:send '--key=secret'", "description": null, "next_due_date": "2026-12-23 13:00:00 +00:00", "environments": []},
            {"expression": "* * * * *", "command": "app reports:send", "description": "Report of 'Ada'", "next_due_date": "2026-12-23 13:00:01 +00:00", "environments": ["staging", "production"]},
            {"expression": "* * * * *", "command": "Closure at: src/app.rs:12", "description": null, "next_due_date": "2026-12-23 13:00:02 +00:00", "environments": []},
            {"expression": "* * * * *", "command": "/usr/bin/backup --password=secret", "description": null, "next_due_date": "2026-12-23 13:00:03 +00:00", "environments": []},
            {"expression": "* * * * *", "command": "KEY=secret backup", "description": null, "next_due_date": "2026-12-23 13:00:04 +00:00", "environments": []},
            {"expression": "* * * * *", "command": "app other", "description": null, "next_due_date": "2026-12-23 13:00:00 +00:00", "environments": ["staging"]},
            {"expression": "* * * * *", "command": "app other", "description": "veille:announce-schedule", "next_due_date": "2026-12-23 13:00:00 +00:00", "environments": []}
        ]"#;
        let (_, tasks) = next_runs(list, "production").unwrap();
        let first = 1_798_030_800;
        let expected = [
            ("reports:send", first),
            ("Report of ?", first + 1),
            ("Closure at: src/app.rs:12", first + 2),
            ("backup", first + 3),
            (SYSTEM_COMMAND, first + 4),
        ];
        assert_eq!(tasks, expected.map(|(name, date)| (name.to_owned(), date)));
    }

    #[test]
    fn the_tasks_that_have_the_same_name_take_their_schedule() {
        let task = |name, expression, environments| {
            format!(
                r#"{{"expression": "{expression}", "command": "app {name}", "description": null, "next_due_date": "2026-12-23 13:00:00 +00:00", "environments": {environments}}}"#
            )
        };
        let list = [
            task("reports:send --daily", "0 2 * * *", "[]"),
            task("reports:send --monthly", "0 0 1 * *", "[]"),
            task("cache:prune", "0 0 * * *", "[]"),
            task("cache:prune", "0 * * * *", r#"["staging"]"#),
            task("prune --hours=1", "0 0 * * *", "[]"),
            task("prune --hours=2", "0 0 * * *", "[]"),
        ];
        let (names, tasks) = next_runs(&format!("[{}]", list.join(",")), "production").unwrap();
        let announced: Vec<_> = tasks.iter().map(|(name, _)| &**name).collect();
        assert_eq!(
            announced,
            [
                "reports:send (0 2 * * *)",
                "reports:send (0 0 1 * *)",
                "cache:prune",
                "prune",
                "prune"
            ]
        );
        let label = names.of("reports:send".to_owned(), "0 2 * * *");
        assert_eq!(label, announced[0]);
    }

    #[test]
    fn a_name_given_by_the_application_is_not_a_command() {
        for (name, expected) in [
            ("", UNNAMED),
            ("reports:send", "reports:send"),
            ("reports:send --key=secret", "reports:send"),
            ("reports:sender", "reports:sender"),
            ("Report of the night", "Report of the night"),
        ] {
            assert_eq!(name_of(name, Some("reports:send")), expected);
        }
    }

    #[test]
    fn the_announcement_stops_where_a_frame_ends() {
        let task = format!(
            r#"{{"expression": "* * * * *", "command": "app a", "description": "{}", "next_due_date": "2026-12-23 13:00:00 +00:00", "environments": []}}"#,
            "name ".repeat(40)
        );
        let list = format!("[{}]", vec![task; 200].join(","));
        let (_, tasks) = next_runs(&list, "production").unwrap();
        assert!(tasks.len() > 50 && tasks.len() < 200);
        let frame = Schedule { start_us: 1, tasks }.encode().unwrap();
        assert!(frame.len() <= MAX_EVENT);
    }
}
