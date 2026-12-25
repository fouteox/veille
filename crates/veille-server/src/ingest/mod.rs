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

/// Where the batches are written.
pub trait BatchStore: Send + Sync {
    /// Writes each batch once, even when called again after a doubt. Gives the number of events that it refuses.
    fn insert(&self, batches: Group) -> BoxFuture<'_, Result<u64>>;
    /// Last batch stored for this sender, zero without any.
    fn last_batch(&self, sender: u64) -> BoxFuture<'_, Result<u64>>;
    /// Whether the volume can take more than what matters most.
    fn has_room_for_lines(&self) -> bool;
}
