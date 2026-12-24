//! The trace that a scheduled task shares with its command, which Laravel starts in another process.
//!
//! Laravel tells this process nothing of its task. Each side thus draws the trace from what both know: the process
//! of the scheduler, and what the command runs. If a task runs its command several times in one `schedule:run`, all
//! these runs share a trace. This reads `/proc`: on another system than Linux, each side keeps a trace of its own.
use crate::trace::Trace;
use hmac::{Hmac, KeyInit, Mac};
use laravel::{context::Context, schedule::TaskInfo};
use sha2::Sha256;
use std::{env, fs};

const SCHEDULER: &[u8] = b"schedule:run";
/// What the scheduler writes before the name of each command.
const FIRST_ARGUMENT: &str = "--no-interaction";

/// On the side of the scheduler. `None` for a task that starts no process.
pub(super) fn trace_of(task: &TaskInfo, sample_percent: u8) -> Option<Trace> {
    let command = task.command.as_ref()?;
    draw(
        &Process::read("self")?,
        command,
        &task.arguments,
        sample_percent,
    )
}

/// On the side of the command. `None` when something else than a scheduler started this process.
pub(super) fn trace_of_this_process(sample_percent: u8) -> Option<Trace> {
    let mut arguments = env::args_os()
        .skip(1)
        .map(|argument| argument.to_string_lossy().into_owned());
    if arguments.next()? != FIRST_ARGUMENT {
        return None;
    }
    let command = arguments.next()?;
    let parent = Process::read(&Process::read("self")?.parent)?;
    let is_scheduler = fs::read(format!("/proc/{}/cmdline", parent.id))
        .ok()?
        .split(|byte| *byte == 0)
        .any(|argument| argument == SCHEDULER);
    let arguments: Vec<_> = arguments.collect();
    is_scheduler
        .then(|| draw(&parent, &command, &arguments, sample_percent))
        .flatten()
}

struct Process {
    id: String,
    parent: String,
    /// The system gives the same number again, but not at the same time.
    started_at: String,
}

impl Process {
    fn read(id: &str) -> Option<Self> {
        let status = fs::read(format!("/proc/{id}/stat")).ok()?;
        Self::parse(&String::from_utf8_lossy(&status))
    }

    /// The fields 1, 4 and 22 of `proc_pid_stat(5)`. The second one is the name of the program, which may hold spaces
    /// and parentheses.
    fn parse(status: &str) -> Option<Self> {
        let (start, end) = status.rsplit_once(')')?;
        let mut fields = end.split_whitespace().map(str::to_owned);
        Some(Self {
            id: start.split_whitespace().next()?.to_owned(),
            parent: fields.nth(1)?,
            started_at: fields.nth(17)?,
        })
    }
}

/// Two containers may start a process with the same number at the same time, and two machines too: this start of the
/// machine, then the namespace of the numbers, which a scheduler and its commands share.
fn system() -> String {
    let boot = fs::read_to_string("/proc/sys/kernel/random/boot_id").unwrap_or_default();
    let namespace = fs::read_link("/proc/self/ns/pid").unwrap_or_default();
    format!("{} {}", boot.trim_end(), namespace.display())
}

/// Veille receives this number. The arguments, which may hold a password, thus only count under the key of the
/// application: without this key, trying every password would find it.
fn draw(
    scheduler: &Process,
    command: &str,
    arguments: &[String],
    sample_percent: u8,
) -> Option<Trace> {
    Context::current()?;
    let config = laravel::config();
    let key = config.app.key.as_deref();
    let mut hmac = Hmac::<Sha256>::new_from_slice(key.unwrap_or_default().as_bytes()).ok()?;
    let arguments = arguments.iter().filter(|_| key.is_some());
    let system = system();
    for part in [&system, &scheduler.id, &scheduler.started_at, command]
        .into_iter()
        .chain(arguments.map(String::as_str))
    {
        hmac.update(part.as_bytes());
        hmac.update(&[0]);
    }
    let hash = hmac.finalize().into_bytes();
    let id = u64::from_be_bytes(*hash.first_chunk()?);
    Some(Trace::new(id.max(1), sample_percent))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_process_is_read_whatever_the_name_of_its_program() {
        let status =
            "42 (my (app) 1 2) S 7 42 42 0 -1 4194560 100 0 0 0 1 2 0 0 20 0 5 0 123456 1000 200";
        let process = Process::parse(status).unwrap();
        let read = (&*process.id, &*process.parent, &*process.started_at);
        assert_eq!(read, ("42", "7", "123456"));
        assert!(Process::parse("42 (app) S 7").is_none());
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn a_system_is_told_from_the_others() {
        let system = system();
        let (boot, namespace) = system.split_once(' ').unwrap();
        assert_eq!(boot.len(), 36, "{system}");
        assert!(namespace.starts_with("pid:["), "{system}");
    }
}
