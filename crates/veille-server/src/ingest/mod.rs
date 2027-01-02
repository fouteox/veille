//! From an admitted batch to its write: the queue, its single writer, and where each sender stands.
mod admission;
mod local;
mod queue;
mod senders;
#[cfg(test)]
pub mod testing;
mod writer;

pub use admission::{Admission, Counters, Intake, Unavailable};
pub use local::LocalAgents;
pub use queue::{Group, QueuedBatch};

use anyhow::Result;
use futures_util::future::BoxFuture;

/// What a write leaves out.
#[derive(Debug, Default)]
pub struct LeftOut {
    /// Events that Veille refuses. They are already counted among the losses.
    pub refused: u64,
    /// Events of the applications that could not be written for too long.
    pub abandoned: u64,
    /// The losses of these batches are not written.
    pub losses: bool,
    /// An application cannot be written, even if this write holds none of its events.
    pub is_failing: bool,
}

/// Where the batches are written.
pub trait BatchStore: Send + Sync {
    /// Writes each batch once, even when called again after a doubt.
    fn insert(&self, batches: Group) -> BoxFuture<'_, Result<LeftOut>>;
    /// Last batch stored for this sender, zero without any.
    fn last_batch(&self, sender: u64) -> BoxFuture<'_, Result<u64>>;
    /// Whether the volume can take more than what matters most.
    fn has_room_for_lines(&self) -> bool;
}
