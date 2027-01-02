//! What a monitored application sends to Veille. Its schema is `protocol/v1.json`.
//!
//! The application bounds and masks every text before it encodes an event. The limits are checked again when a
//! frame is read, because any account of the machine can write to the socket.
mod event;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
#[cfg(test)]
mod tests;

pub use event::{
    Event, Frame, Schedule, encode_application, is_application, next_frame, parse_application,
    parse_frame,
};

use serde::{Deserialize, Serialize};
use std::time::Duration;
use twox_hash::XxHash3_64;

/// Where Veille listens, unless the application and Veille both say otherwise.
pub const DEFAULT_SOCKET: &str = "/run/veille/events.sock";
/// Added to the path of the socket, it gives the file where the agents count what they could not send.
pub const LOSSES_EXTENSION: &str = "lost";
/// Largest frame on the Unix stream, after its length on two bytes in network order.
pub const MAX_EVENT: usize = 16 << 10;
pub const MAX_LABEL: usize = 4096;
pub const MAX_EXCEPTION_CLASS: usize = 255;
pub const MAX_MESSAGE: usize = 1024;
pub const MAX_STACK: usize = 8192;
/// Queue, server, release or line of code of an entry, or name of an application or a scheduled task.
pub const MAX_NAME: usize = 255;
/// Label of a detail. An ORM can name every column before the WHERE clause.
pub const MAX_DETAIL_LABEL: usize = 12 << 10;
/// Queries and outgoing requests sent with an entry.
pub const MAX_DETAILS: usize = 1000;
/// Lines of the log sent with an entry that fails: the last ones before its error.
pub const MAX_LOG_LINES: usize = 20;
/// An entry with its details, each after its length.
pub const MAX_ENTRY: usize = 128 << 10;

/// An entry that lasts longer is slow.
pub const SLOW: Duration = Duration::from_secs(1);
/// From this many executions in an entry, a query is repeated.
pub const REPEATED: u32 = 5;
/// From this status, an entry failed.
pub const FAILED: u16 = 500;
/// Label of a request that no route answers.
pub const UNMATCHED_ROUTE: &str = "HTTP (unmatched route)";
/// Message of an error that must not be read.
pub const MASKED_MESSAGE: &str = "[masked]";

/// Class of an error that the application logs without reporting it.
pub const LOGGED_ERROR: &str = "Log::error";

/// What an agent writes in a stack in place of a call.
pub mod stack {
    /// Before the class and the place of a cause, or its first call in the application.
    pub const CAUSE: &str = "caused by: ";
    /// A call without a file.
    pub const INTERNAL: &str = "[internal]";
    /// Before the name of a file outside the application and its dependencies.
    pub const EXTERNAL: &str = "[external]/";

    /// The calls removed from a stack that is too long.
    #[must_use]
    pub fn omitted(count: usize) -> String {
        match count {
            1 => "[1 frame omitted]".to_owned(),
            _ => format!("[{count} frames omitted]"),
        }
    }
}

/// Status of an outgoing request without an answer. No server sends it.
pub const NO_ANSWER: u16 = 599;
/// Status of an error sent on its own: another entry tells how the execution ended.
pub const ERROR_ONLY: u16 = 100;

pub mod flag {
    pub const KEPT: u8 = 1;
    pub const DETAIL: u8 = 2;
    pub const EXCEPTION: u8 = 4;
    pub const MISSING_DETAILS: u8 = 8;
    pub const CUT_TEXT: u8 = 16;
    /// The job goes back to its queue, after an error or because it asked for it.
    pub const REQUEUED: u8 = 32;
    /// A task launched apart. Only its end is seen, so its duration means nothing.
    pub const BACKGROUND: u8 = 64;
    /// Another entry of the same trace already counts this execution: the scheduled task of a command, or the
    /// entry that this error belongs to.
    pub const COUNTED: u8 = 128;
}

/// The levels of a line of the log. Those of PHP have these numbers, except the last one.
pub mod level {
    pub const DEBUG: u16 = 100;
    pub const INFO: u16 = 200;
    pub const NOTICE: u16 = 250;
    pub const WARNING: u16 = 300;
    pub const ERROR: u16 = 400;
    pub const CRITICAL: u16 = 500;
    pub const ALERT: u16 = 550;
    pub const EMERGENCY: u16 = 599;

    /// From the least to the most serious.
    pub const ALL: [(&str, u16); 8] = [
        ("debug", DEBUG),
        ("info", INFO),
        ("notice", NOTICE),
        ("warning", WARNING),
        ("error", ERROR),
        ("critical", CRITICAL),
        ("alert", ALERT),
        ("emergency", EMERGENCY),
    ];

    /// The name of this level, or of the nearest one below for a level that the application added.
    #[must_use]
    pub fn name(level: u16) -> &'static str {
        let mut known = ALL.into_iter().rev();
        known
            .find(|(_, known)| *known <= level)
            .map_or("debug", |(name, _)| name)
    }
}

/// The key of a label, never zero.
#[must_use]
pub fn key(label: &str) -> u64 {
    XxHash3_64::oneshot(label.as_bytes()).max(1)
}

/// What an event measures.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(into = "u8", try_from = "u8")]
pub enum Kind {
    #[default]
    Request = 1,
    Job = 2,
    Command = 3,
    Query = 4,
    /// An outgoing HTTP request.
    Http = 5,
    /// A scheduled task.
    Task = 6,
    /// One of the last lines of the log before an error. Its status is its [`level`].
    Log = 7,
    /// A line of the log, sent whatever happens to its entry. Its status is its [`level`].
    Line = 8,
}

impl Kind {
    pub const ALL: [Self; 8] = [
        Self::Request,
        Self::Job,
        Self::Command,
        Self::Query,
        Self::Http,
        Self::Task,
        Self::Log,
        Self::Line,
    ];

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Request => "request",
            Self::Job => "job",
            Self::Command => "command",
            Self::Query => "query",
            Self::Http => "http",
            Self::Task => "task",
            Self::Log => "log",
            Self::Line => "line",
        }
    }

    /// Whether the status is a [`level`], which never tells a failure.
    #[must_use]
    pub const fn is_of_log(self) -> bool {
        matches!(self, Self::Log | Self::Line)
    }
}

impl From<Kind> for u8 {
    fn from(kind: Kind) -> Self {
        kind as Self
    }
}

impl TryFrom<u8> for Kind {
    type Error = &'static str;

    fn try_from(code: u8) -> Result<Self, Self::Error> {
        let mut kinds = Self::ALL.into_iter();
        kinds.find(|kind| *kind as u8 == code).ok_or("unknown kind")
    }
}
