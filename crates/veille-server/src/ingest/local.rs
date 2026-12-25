//! The agents of this machine enter the queue directly.
use super::Intake;
use crate::{
    agent_socket::{Gather, Sink},
    losses::LossCounter,
    protocol::{Envelope, Loss, MAX_EVENTS, MAX_PLAIN, Push, parse_frame},
    secret_file::random_id,
};
use anyhow::Result;
use std::{cell::Cell, sync::Arc};

/// Already decoded, unlike the batches of a relay.
#[derive(Default)]
pub struct DecodedBatch {
    envelope: Envelope,
    bytes: usize,
}

impl Gather for DecodedBatch {
    fn push(&mut self, application: &Arc<str>, data: &[u8]) -> Push {
        let Some(frame) = parse_frame(data) else {
            return Push::Invalid;
        };
        if self.envelope.event_count() == MAX_EVENTS || self.bytes + data.len() > MAX_PLAIN {
            return Push::Full;
        }
        self.envelope.push(application, frame);
        self.bytes += data.len();
        Push::Added
    }

    fn is_empty(&self) -> bool {
        self.envelope.event_count() == 0
    }
}

pub struct LocalAgents<'a> {
    intake: &'a Intake,
    /// One identity for each start. Nothing is ever sent again: it only tells the losses apart.
    sender: u64,
    sequence: Cell<u64>,
    losses: LossCounter,
}

impl<'a> LocalAgents<'a> {
    pub fn new(intake: &'a Intake) -> Result<Self> {
        Ok(Self {
            intake,
            sender: random_id()?,
            sequence: Cell::new(1),
            losses: LossCounter::default(),
        })
    }

    /// A full queue does not make the application wait: its events are counted as lost.
    fn send(&self, content: Envelope) {
        let sequence = self.sequence.get();
        let envelope = Envelope {
            sender: self.sender,
            sequence,
            losses: self.losses.take(),
            ..content
        };
        match self.intake.accept(envelope) {
            Ok(()) => self.sequence.set(sequence + 1),
            Err(refused) => {
                let events = refused.event_count() as u64;
                self.losses.put_back(refused.losses);
                self.losses.lose(Loss::Storage, events);
            }
        }
    }
}

impl Sink<DecodedBatch> for LocalAgents<'_> {
    fn offer(&self, batch: DecodedBatch) {
        self.send(batch.envelope);
    }

    /// Waits for the next batch: a stream can break the protocol a million times a second.
    fn lose(&self, loss: Loss, events: u64) {
        self.losses.lose(loss, events);
    }

    fn flush(&self) {
        if !self.losses.is_empty() {
            self.send(Envelope::default());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        ingest::{
            queue::Queue,
            testing::{envelope, intake},
        },
        protocol::testing::{largest_event, sample_event},
    };

    #[test]
    fn a_batch_is_bounded_in_events_and_in_bytes() {
        let unnamed = Arc::default();
        let small = sample_event(200, 1);
        let large = largest_event(1);
        for (event, limit) in [
            (&small, MAX_EVENTS),
            (&large, MAX_PLAIN / large.encode().unwrap().len()),
        ] {
            let mut batch = DecodedBatch::default();
            assert_eq!(batch.push(&unnamed, b"something else"), Push::Invalid);
            assert!(batch.is_empty());
            for _ in 0..limit {
                assert_eq!(batch.push(&unnamed, &event.encode().unwrap()), Push::Added);
            }
            assert_eq!(batch.push(&unnamed, &event.encode().unwrap()), Push::Full);
            assert!(!batch.is_empty());
            assert!(batch.envelope.events().eq(&vec![event.clone(); limit]));
        }
    }

    #[tokio::test]
    async fn a_full_queue_loses_events_but_never_their_count() {
        let batch = |events| DecodedBatch {
            envelope: envelope(vec![sample_event(200, 1); events]),
            bytes: 0,
        };
        let (queue, mut waiting) = Queue::bounded(3000);
        let intake = intake(queue);
        let agents = LocalAgents::new(&intake).unwrap();
        agents.offer(batch(2));
        // Too large for the room that is left.
        agents.offer(batch(20));
        agents.lose(Loss::Agent, 5);
        agents.flush();
        let mut next = || waiting.try_recv().unwrap().envelope;
        assert_eq!((next().sequence, intake.counters.borrow().accepted), (1, 2));
        let report = next();
        assert_eq!((report.sequence, report.event_count()), (2, 0));
        assert_eq!(report.losses, [(Loss::Storage, 20), (Loss::Agent, 5)]);
        assert_eq!(intake.counters.borrow().lost, 25);
        // Without any loss, nothing leaves.
        agents.flush();
        assert!(waiting.try_recv().is_err());
        // A loss alone does not make a batch.
        agents.lose(Loss::Invalid, 1);
        agents.lose(Loss::Invalid, 1);
        assert!(waiting.try_recv().is_err());
        // The numbers start again after a restart: the same identity would make them known batches.
        let mut started = || {
            LocalAgents::new(&intake).unwrap().offer(batch(1));
            waiting.try_recv().unwrap().envelope.sender
        };
        assert_ne!(started(), started());
        agents.offer(batch(1));
        let next = waiting.try_recv().unwrap().envelope;
        assert_eq!(
            (next.event_count(), next.losses),
            (1, vec![(Loss::Invalid, 2)])
        );
    }
}
