//! Counts the batches and lets them into the queue, once each.
use super::{BatchStore, queue::Queue, senders::Senders, writer::write_batches};
use crate::protocol::Envelope;
use anyhow::Result;
use serde::Serialize;
use std::sync::Arc;
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

/// The totals of the live screen, since Veille started.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
pub struct Counters {
    /// Admitted into the queue, then stored or abandoned.
    pub accepted: u64,
    pub stored: u64,
    pub failed: u64,
    /// Lost before the admission, as reported by the agent or the relay.
    pub lost: u64,
    /// The last attempt to write failed. Another one always follows, even without new events.
    #[serde(skip)]
    pub is_failing: bool,
}

#[derive(Debug, PartialEq)]
pub enum Admission {
    /// In the queue, now or since an earlier attempt whose answer got lost.
    Admitted,
    /// Only the storage knows what this sender has already stored.
    UnknownSender,
}

/// Try again later: the queue is full, or the storage does not answer.
#[derive(Debug, PartialEq)]
pub struct Unavailable;

pub struct Intake {
    store: Arc<dyn BatchStore>,
    pub counters: watch::Sender<Counters>,
    pub(super) senders: Arc<Senders>,
    queue: Queue,
    given_up: CancellationToken,
}

impl Intake {
    /// With its writer, to run as long as Veille does. `instance`: identity of this start.
    pub fn with_writer(
        store: Arc<dyn BatchStore>,
        instance: u64,
    ) -> (Self, impl Future<Output = u64> + Send) {
        let (queue, waiting) = Queue::new();
        let intake = Self::new(store.clone(), queue);
        let (counters, senders) = (intake.counters.clone(), intake.senders.clone());
        let given_up = intake.given_up.clone();
        let writer = write_batches(waiting, store, counters, senders, instance, given_up);
        (intake, writer)
    }

    pub(super) fn new(store: Arc<dyn BatchStore>, queue: Queue) -> Self {
        Self {
            store,
            counters: watch::Sender::default(),
            senders: Arc::default(),
            queue,
            given_up: CancellationToken::new(),
        }
    }

    /// Counts a batch and queues it, or gives it back when the queue is full.
    pub(super) fn accept(&self, mut envelope: Envelope) -> Result<(), Envelope> {
        // An application that logs without end must hide neither its errors nor those of the others.
        let is_short = || self.queue.is_half_full() || !self.store.has_room_for_lines();
        if envelope.has_lines() && is_short() {
            envelope.drop_lines();
        }
        let events = envelope.event_count() as u64;
        let losses = envelope.losses.iter().map(|(_, n)| *n);
        let lost = losses.fold(0, u64::saturating_add);
        self.queue.push(envelope)?;
        self.counters.send_modify(|totals| {
            totals.accepted += events;
            totals.lost = totals.lost.saturating_add(lost);
        });
        Ok(())
    }

    /// Without any wait: two copies of the same batch cannot cross each other.
    pub fn admit(&self, envelope: Envelope) -> Result<Admission, Unavailable> {
        let (sender, sequence) = (envelope.sender, envelope.sequence);
        let Some(last) = self.senders.admitted(sender) else {
            return Ok(Admission::UnknownSender);
        };
        if sequence > last {
            self.accept(envelope).map_err(|_| Unavailable)?;
            self.senders.admit(sender, sequence);
        }
        Ok(Admission::Admitted)
    }

    /// Last batch stored or counted as lost for this sender, when it is known since the start.
    pub fn stored(&self, sender: u64) -> Option<u64> {
        self.senders.stored(sender)
    }

    /// After a restart, only the storage knows what was written.
    pub async fn recognize(&self, sender: u64) -> Result<(), Unavailable> {
        let stored = self.store.last_batch(sender).await;
        let stored = stored.map_err(|_| Unavailable)?;
        let known = self.senders.register(sender, stored);
        known.ok_or(Unavailable)
    }

    /// Everything admitted is written or counted as lost, and nothing else will be admitted.
    pub async fn emptied(&self) {
        self.queue.emptied().await;
    }

    /// The writer stops after its write in progress, and gives the number of events that are lost with it.
    pub fn give_up(&self) {
        self.given_up.cancel();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        ingest::{
            queue::weight,
            testing::{FragileStore, envelope, intake, numbered, sample},
        },
        protocol::{Kind, Loss, testing::sample_event},
    };

    #[tokio::test]
    async fn a_full_queue_refuses_whole_batches_until_the_write() {
        let (queue, mut waiting) = Queue::bounded(weight(&sample()));
        let intake = intake(queue);
        assert_eq!(intake.admit(sample()), Ok(Admission::Admitted));
        assert_eq!(intake.admit(sample()), Err(Unavailable));
        assert_eq!(intake.counters.borrow().accepted, 2);
        let first = waiting.recv().await.unwrap();
        assert_eq!(first.envelope.shares, sample().shares);
        assert!(waiting.try_recv().is_err());
        // A batch gives its room back once written, not as soon as it leaves the queue.
        assert_eq!(intake.admit(sample()), Err(Unavailable));
        drop(first);
        assert_eq!(intake.admit(sample()), Ok(Admission::Admitted));
    }

    #[tokio::test]
    async fn the_log_leaves_the_last_room_to_the_rest() {
        let mut line = sample_event(200, 0);
        line.kind = Kind::Line;
        let logged = || envelope(vec![sample_event(503, 1), line.clone(), line.clone()]);
        let accepted = |intake: &Intake| {
            intake.accept(logged()).unwrap();
            let counters = *intake.counters.borrow();
            (counters.accepted, counters.lost)
        };
        let (queue, _waiting) = Queue::bounded(3 * weight(&logged()));
        let calm = intake(queue);
        assert_eq!(accepted(&calm), (3, 0));
        assert_eq!(accepted(&calm), (6, 0));
        // Half of the queue is taken.
        assert_eq!(accepted(&calm), (7, 2));
        let (queue, mut waiting) = Queue::new();
        assert_eq!(
            accepted(&Intake::new(FragileStore::filling(), queue)),
            (1, 2)
        );
        let written = waiting.recv().await.unwrap().envelope;
        assert_eq!(written.losses, [(Loss::Storage, 2)]);
        assert!(!written.has_lines());
        // Its weight in the queue only counts what is left.
        assert_eq!(written.shares[0].events.capacity(), 1);
    }

    #[tokio::test]
    async fn a_full_queue_does_not_use_up_the_batch_number() {
        let (queue, mut waiting) = Queue::bounded(weight(&sample()));
        let intake = intake(queue);
        assert!(intake.admit(numbered(1, vec![])).is_ok());
        assert!(intake.admit(numbered(2, vec![])).is_err());
        waiting.recv().await.unwrap();
        assert!(intake.admit(numbered(2, vec![])).is_ok());
        assert_eq!(waiting.recv().await.unwrap().envelope.sequence, 2);
    }

    #[tokio::test]
    async fn the_largest_losses_of_the_protocol_do_not_overflow_their_total() {
        let (queue, _waiting) = Queue::new();
        let intake = intake(queue);
        let largest = i64::MAX.cast_unsigned();
        let losses = [Loss::Agent, Loss::Invalid, Loss::Relay].map(|loss| (loss, largest));
        for sequence in [1, 2] {
            assert!(intake.admit(numbered(sequence, losses.to_vec())).is_ok());
        }
        assert_eq!(intake.counters.borrow().lost, u64::MAX);
    }
}
