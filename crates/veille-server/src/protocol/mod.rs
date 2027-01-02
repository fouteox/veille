//! The protocol between the agent, the relay and the server. Its schema is `protocol/v1.json`.
//!
//! What the agent sends is in `veille-protocol`, which the agents written in Rust share. The batches of a relay
//! are here.
mod batch;
#[cfg(test)]
mod tests;

pub use batch::{Batch, Envelope, Push, Share, Wire, decode_wire};
pub use veille_protocol::{
    DEFAULT_SOCKET, Event, FAILED, Frame, Kind, LOSSES_EXTENSION, MASKED_MESSAGE, MAX_EVENT,
    MAX_LOG_LINES, NO_ANSWER, Schedule, encode_application, flag, is_application, key, level,
    next_frame, parse_application, parse_frame, stack,
};
#[cfg(test)]
pub use veille_protocol::{ERROR_ONLY, MAX_NAME, testing};

use std::time::Duration;

pub const MAX_EVENTS: usize = 1024;
/// A decompressed batch with its envelope. The compressed form is always shorter.
pub const MAX_PLAIN: usize = 256 << 10;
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
