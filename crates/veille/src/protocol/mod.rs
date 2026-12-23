//! The protocol between the agent, the relay and the server. Its schema is `protocol/v1.json`.
//!
//! The agent has already bounded and masked every text. The limits are checked again here, because any
//! account of the machine can write to the socket.
mod batch;
mod event;
#[cfg(test)]
pub mod testing;
#[cfg(test)]
mod tests;

pub use batch::{Batch, Envelope, Push, Wire, decode_wire};
pub use event::{Event, Frame, Schedule, parse_frame};

use serde::Deserialize;
use std::{ops::RangeInclusive, time::Duration};

/// Largest frame on the Unix stream, after its length on two bytes in network order.
pub const MAX_EVENT: usize = 16 << 10;
pub const MAX_EVENTS: usize = 1024;
/// A decompressed batch with its envelope. The compressed form is always shorter.
pub const MAX_PLAIN: usize = 256 << 10;
pub const MAX_LABEL: usize = 4096;
pub const MAX_EXCEPTION_CLASS: usize = 255;
pub const MAX_MESSAGE: usize = 1024;
pub const MAX_STACK: usize = 8192;
/// Queue, server, release or line of code of an entry, or name of a scheduled task.
pub const MAX_NAME: usize = 255;
/// Label of a detail. An ORM can name every column before the WHERE clause.
pub const MAX_DETAIL_LABEL: usize = 12 << 10;
pub const MAX_LOSSES: usize = 16;

pub const INGEST_HEADER_TIMEOUT: Duration = Duration::from_secs(10);
pub const CLIENT_TIMEOUT: Duration = Duration::from_secs(2);
/// Name in the certificate of every installation, whatever its address.
pub const SERVER_NAME: &str = "veille";
/// How long a relay keeps a batch before it counts it as lost.
pub const REPLAY: Duration = Duration::from_secs(300);
/// How long the server retries a write, then one write on a very slow disk.
pub const STORAGE_RETRY: Duration = Duration::from_secs(240);
pub const SLOW_WRITE: Duration = Duration::from_secs(10);
// The server gives up before the relay, last attempt included (losses, then events): the same loss is never
// counted on both sides. Ten seconds for the relay to learn it.
const _: () = assert!(STORAGE_RETRY.as_secs() + 2 * SLOW_WRITE.as_secs() + 10 < REPLAY.as_secs());
pub const BATCHES_PATH: &str = "/v1/batches";
pub const CONTENT_TYPE: &str = "application/msgpack";
/// Last batch stored for this sender, in every answer to a relay.
pub const STORED_HEADER: &str = "veille-stored";

/// Microseconds whose seconds fit in 32 bits, until 2106.
const LIFETIME: RangeInclusive<u64> = 1..=u32::MAX as u64 * 1_000_000;

pub mod flag {
    pub const KEPT: u8 = 1;
    pub const DETAIL: u8 = 2;
    pub const EXCEPTION: u8 = 4;
    /// Only the dashboard reads it.
    #[cfg(test)]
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

/// Status of an outgoing request without an answer. No server sends it.
pub const NO_ANSWER: u16 = 599;
/// Status of an error sent on its own: another entry tells how the execution ended. Only the dashboard reads it.
#[cfg(test)]
pub const ERROR_ONLY: u16 = 100;

/// What an event measures.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq)]
#[cfg_attr(test, derive(serde::Serialize), serde(into = "u8"))]
#[serde(try_from = "u8")]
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
}

impl Kind {
    pub const ALL: [Self; 6] = [
        Self::Request,
        Self::Job,
        Self::Command,
        Self::Query,
        Self::Http,
        Self::Task,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Request => "request",
            Self::Job => "job",
            Self::Command => "command",
            Self::Query => "query",
            Self::Http => "http",
            Self::Task => "task",
        }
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

/// Why events were lost, counted along the way.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Loss {
    /// The agent could not hand the entry over.
    Agent = 1,
    /// A frame breaks the protocol.
    Invalid = 2,
    /// A relay reached its limit of memory or time.
    Relay = 3,
    /// The server refused the batch for good.
    Refused = 4,
    /// The disk refused the write for too long. Counted by the server.
    Storage = 5,
}

impl Loss {
    pub const ALL: [Self; 5] = [
        Self::Agent,
        Self::Invalid,
        Self::Relay,
        Self::Refused,
        Self::Storage,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Agent => "agent",
            Self::Invalid => "invalid",
            Self::Relay => "relay",
            Self::Refused => "refused",
            Self::Storage => "storage",
        }
    }

    fn from_code(code: u8) -> Option<Self> {
        Self::ALL.into_iter().find(|loss| *loss as u8 == code)
    }
}

pub type Losses = Vec<(Loss, u64)>;
