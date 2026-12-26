//! The batches that wait, kept until the server confirms that they are stored.
use crate::{
    agent_socket::Sink,
    losses::LossCounter,
    protocol::{Batch, Loss, Losses, REPLAY, Wire},
};
use anyhow::Result;
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    time::Duration,
};
use tokio::{sync::Notify, time::Instant};

/// Memory of all the batches together.
const MAX_BYTES: usize = 32 << 20;
/// A batch that is older leaves alone, so that the next ones do not age with it.
const MAX_MERGE_AGE: Duration = Duration::from_secs(1);
/// Without anything to send, time before asking what is stored.
const PROBE: Duration = Duration::from_secs(2);

struct Pending {
    start: Instant,
    batch: Batch,
}

/// A numbered batch. Its content no longer changes: a replay sends the same bytes.
struct Sealed {
    sequence: u64,
    wire: Wire,
    events: u64,
    losses: Losses,
    /// Start of the replay delay, moved by the admission.
    since: Instant,
    admitted: bool,
}

pub(super) enum Job {
    Send {
        sequence: u64,
        wire: Wire,
    },
    /// Everything is admitted, but nothing says yet that everything is stored.
    Probe,
}

// The branches of one select! share the outbox on a single thread. No borrow is held across an await.
pub(super) struct Outbox {
    sender: u64,
    max_bytes: usize,
    next_sequence: Cell<u64>,
    pending: RefCell<VecDeque<Pending>>,
    sealed: RefCell<VecDeque<Sealed>>,
    losses: LossCounter,
    ready: Notify,
}

impl Sink<Batch> for Outbox {
    /// Without enough room, the new batch is counted as lost. The oldest ones stay. The log leaves the second half to
    /// the rest: it must not hide the errors.
    fn offer(&self, mut batch: Batch) {
        let start = Instant::now();
        let waiting = self.bytes();
        if waiting + batch.bytes() > self.max_bytes / 2 {
            self.lose(Loss::Relay, batch.drop_lines().into());
            if batch.is_empty() {
                return;
            }
        }
        if waiting + batch.bytes() > self.max_bytes {
            self.lose(Loss::Relay, batch.event_count().into());
            return;
        }
        let mut pending = self.pending.borrow_mut();
        let merged = pending.back_mut().is_some_and(|tail| {
            start - tail.start <= MAX_MERGE_AGE && tail.batch.append_if_fits(&batch)
        });
        if !merged {
            pending.push_back(Pending { start, batch });
            self.ready.notify_one();
        }
    }

    /// Losses that join the next batch.
    fn lose(&self, loss: Loss, events: u64) {
        self.losses.lose(loss, events);
        if events > 0 {
            self.ready.notify_one();
        }
    }
}

impl Outbox {
    pub fn new(sender: u64) -> Self {
        Self::bounded(sender, MAX_BYTES)
    }

    fn bounded(sender: u64, max_bytes: usize) -> Self {
        Self {
            sender,
            max_bytes,
            next_sequence: Cell::new(1),
            pending: RefCell::default(),
            sealed: RefCell::default(),
            losses: LossCounter::default(),
            ready: Notify::new(),
        }
    }

    /// The losses of an abandoned batch wait for the next one.
    fn put_back(&self, losses: Losses) {
        if !losses.is_empty() {
            self.losses.put_back(losses);
            self.ready.notify_one();
        }
    }

    fn bytes(&self) -> usize {
        let pending = self
            .pending
            .borrow()
            .iter()
            .map(|p| p.batch.bytes())
            .sum::<usize>();
        let sealed = self
            .sealed
            .borrow()
            .iter()
            .map(|s| s.wire.body.len())
            .sum::<usize>();
        pending + sealed
    }

    /// What the server does not have: the events, and the losses that it was never told.
    pub fn unsent(&self) -> u64 {
        let count = |losses: &Losses| losses.iter().map(|(_, events)| events).sum::<u64>();
        let pending = self.pending.borrow();
        let pending = pending
            .iter()
            .map(|waiting| waiting.batch.event_count().into());
        let sealed = self.sealed.borrow();
        let sealed = sealed.iter().filter(|batch| !batch.admitted);
        let sealed = sealed.map(|batch| batch.events + count(&batch.losses));
        pending
            .chain(sealed)
            .chain([count(&self.losses.take())])
            .sum()
    }

    /// Only for the stop, so it polls rather than being notified at each batch.
    pub async fn emptied(&self) {
        let empty = || {
            self.pending.borrow().is_empty()
                && self.sealed.borrow().is_empty()
                && self.losses.is_empty()
        };
        while !empty() {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    /// Only between two requests: the server may still admit the batch that travels.
    fn expire(&self, now: Instant) {
        let mut lost = 0;
        let mut returned = Losses::new();
        self.sealed.borrow_mut().retain(|batch| {
            let keep = now - batch.since < REPLAY;
            if !keep {
                lost += batch.events;
                returned.extend(&batch.losses);
            }
            keep
        });
        self.pending.borrow_mut().retain(|waiting| {
            let keep = now - waiting.start < REPLAY;
            if !keep {
                lost += u64::from(waiting.batch.event_count());
            }
            keep
        });
        self.lose(Loss::Relay, lost);
        self.put_back(returned);
    }

    /// The oldest batch to send, or to send again, in the order of the numbers.
    pub async fn next(&self) -> Result<Job> {
        loop {
            self.expire(Instant::now());
            if let Some(batch) = self.sealed.borrow().iter().find(|batch| !batch.admitted) {
                return Ok(Job::Send {
                    sequence: batch.sequence,
                    wire: batch.wire.clone(),
                });
            }
            let next = self.pending.borrow_mut().pop_front();
            if next.is_some() || !self.losses.is_empty() {
                self.seal(next)?;
                continue;
            }
            if self.sealed.borrow().is_empty() {
                self.ready.notified().await;
            } else if tokio::time::timeout(PROBE, self.ready.notified())
                .await
                .is_err()
            {
                return Ok(Job::Probe);
            }
        }
    }

    fn seal(&self, next: Option<Pending>) -> Result<()> {
        let next = next.unwrap_or_else(|| Pending {
            start: Instant::now(),
            batch: Batch::default(),
        });
        let sequence = self.next_sequence.get();
        self.next_sequence.set(sequence + 1);
        let losses = self.losses.take();
        let events = next.batch.event_count().into();
        self.sealed.borrow_mut().push_back(Sealed {
            sequence,
            wire: next.batch.into_wire(self.sender, sequence, &losses)?,
            events,
            losses,
            since: next.start,
            admitted: false,
        });
        Ok(())
    }

    /// The server holds the batch. It will confirm it with `stored`.
    pub fn admitted(&self, sequence: u64) {
        let mut sealed = self.sealed.borrow_mut();
        if let Some(batch) = sealed.iter_mut().find(|batch| batch.sequence == sequence) {
            batch.admitted = true;
            batch.since = Instant::now();
        }
    }

    /// Every batch up to this number is stored, or counted as lost by the server.
    pub fn stored(&self, sequence: u64) {
        self.sealed
            .borrow_mut()
            .retain(|batch| batch.sequence > sequence);
    }

    /// The server forgot the admitted batches that were not stored: send them again.
    pub fn rewind(&self) {
        for batch in self.sealed.borrow_mut().iter_mut() {
            batch.admitted = false;
        }
    }

    /// Another attempt would get the same answer.
    pub fn refused(&self, sequence: u64) {
        let mut sealed = self.sealed.borrow_mut();
        let index = sealed.iter().position(|batch| batch.sequence == sequence);
        let Some(batch) = index.and_then(|index| sealed.remove(index)) else {
            return;
        };
        drop(sealed);
        self.lose(Loss::Refused, batch.events);
        self.put_back(batch.losses);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{
        Envelope, Event, Kind, MAX_EVENTS, Push, decode_wire, flag, testing::sample_event,
    };
    use std::sync::Arc;

    /// The next batch, or nothing after a second.
    async fn sent(queue: &Outbox) -> Option<Envelope> {
        let job = tokio::time::timeout(Duration::from_secs(1), queue.next()).await;
        match job.ok()?.unwrap() {
            Job::Send { sequence, wire } => {
                let envelope = decode_wire(&wire.body, wire.zstd).unwrap();
                assert_eq!((envelope.sender, envelope.sequence), (9, sequence));
                Some(envelope)
            }
            Job::Probe => panic!("probe too early"),
        }
    }

    fn durations(envelope: &Envelope) -> Vec<u32> {
        envelope.events().map(|e| e.duration_us).collect()
    }

    #[tokio::test(start_paused = true)]
    async fn stopping_waits_for_batches_and_loss_reports_to_be_stored() {
        let queue = Outbox::new(9);
        let emptied = async || {
            let wait = Duration::from_millis(100);
            tokio::time::timeout(wait, queue.emptied()).await.is_ok()
        };
        assert!(emptied().await);
        queue.lose(Loss::Invalid, 1);
        assert!(!emptied().await);
        sent(&queue).await.unwrap();
        queue.admitted(1);
        assert!(!emptied().await);
        queue.stored(1);
        assert!(emptied().await);
        queue.offer(Batch::of(1, 1));
        assert!(!emptied().await);
    }

    #[tokio::test(start_paused = true)]
    async fn a_batch_is_replayed_identically_until_it_is_stored() {
        let queue = Outbox::new(9);
        queue.lose(Loss::Agent, 4);
        queue.lose(Loss::Agent, 1);
        queue.offer(Batch::of(2, 1));
        let first = sent(&queue).await.unwrap();
        assert_eq!(
            (first.sequence, &first.losses),
            (1, &vec![(Loss::Agent, 5)])
        );
        queue.lose(Loss::Invalid, 1);
        queue.offer(Batch::of(1, 2));
        // Without a usable answer, the same batch leaves again before the next one.
        assert_eq!(sent(&queue).await.unwrap(), first);
        queue.admitted(1);
        let second = sent(&queue).await.unwrap();
        assert_eq!((second.sequence, durations(&second)), (2, vec![2]));
        assert_eq!(second.losses, [(Loss::Invalid, 1)]);
        queue.admitted(2);
        assert_eq!(sent(&queue).await, None);
        // The server restarted before writing: everything leaves again, in order.
        queue.rewind();
        assert_eq!(sent(&queue).await.unwrap(), first);
        queue.admitted(1);
        assert_eq!(sent(&queue).await.unwrap(), second);
        queue.admitted(2);
        queue.stored(1);
        assert!(matches!(queue.next().await.unwrap(), Job::Probe));
        queue.stored(2);
        assert_eq!((sent(&queue).await, queue.bytes()), (None, 0));
    }

    #[tokio::test(start_paused = true)]
    async fn waiting_batches_merge_without_reordering() {
        let queue = Outbox::new(9);
        for i in 0..7 {
            queue.offer(Batch::of(320, i));
        }
        for expected in [[0, 1, 2], [3, 4, 5]] {
            let envelope = sent(&queue).await.unwrap();
            let expected = expected.into_iter().flat_map(|n| [n; 320]);
            assert!(durations(&envelope).into_iter().eq(expected));
            queue.admitted(envelope.sequence);
        }
        tokio::time::advance(Duration::from_millis(1001)).await;
        queue.offer(Batch::of(1, 7));
        for expected in [320, 1] {
            let envelope = sent(&queue).await.unwrap();
            assert_eq!(envelope.event_count(), expected);
            queue.admitted(envelope.sequence);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_single_event_or_loss_wakes_the_sender() {
        let queue = Outbox::new(9);
        let (envelope, ()) =
            tokio::join!(biased; sent(&queue), async { queue.offer(Batch::of(1, 7)) });
        assert_eq!(durations(&envelope.unwrap()), [7]);
        queue.admitted(1);
        let (envelope, ()) =
            tokio::join!(biased; sent(&queue), async { queue.lose(Loss::Agent, 1) });
        assert_eq!(envelope.unwrap().losses, [(Loss::Agent, 1)]);
    }

    #[tokio::test(start_paused = true)]
    async fn memory_is_bounded_and_the_overflow_is_reported() {
        let size = Batch::of(MAX_EVENTS, 1).bytes();
        let queue = Outbox::bounded(9, 2 * size);
        for n in 0..5 {
            queue.offer(Batch::of(MAX_EVENTS, n));
        }
        assert!(queue.bytes() <= 2 * size);
        let first = sent(&queue).await.unwrap();
        assert_eq!(first.losses, [(Loss::Relay, 3 * MAX_EVENTS as u64)]);
        assert_eq!(durations(&first)[0], 0);
        // The server has not received anything.
        assert_eq!(queue.unsent(), 5 * MAX_EVENTS as u64);
    }

    #[tokio::test(start_paused = true)]
    async fn an_outage_beyond_the_limit_is_reported_once() {
        let queue = Outbox::new(9);
        queue.lose(Loss::Agent, 5);
        queue.offer(Batch::of(3, 1));
        let first = sent(&queue).await.unwrap();
        tokio::time::advance(REPLAY.saturating_sub(Duration::from_secs(10))).await;
        queue.offer(Batch::of(4, 2));
        assert_eq!(sent(&queue).await.unwrap(), first);
        tokio::time::advance(Duration::from_secs(10)).await;
        // The expired batch also gives back the losses it carried.
        let envelope = sent(&queue).await.unwrap();
        assert_eq!((envelope.sequence, durations(&envelope)), (2, vec![2; 4]));
        assert_eq!(envelope.losses, [(Loss::Relay, 3), (Loss::Agent, 5)]);
        queue.admitted(2);
        assert_eq!(sent(&queue).await, None);
        // The admission moved the deadline. The write is still to be confirmed.
        tokio::time::advance(REPLAY.saturating_sub(Duration::from_secs(5))).await;
        assert!(matches!(queue.next().await.unwrap(), Job::Probe));
    }

    #[tokio::test(start_paused = true)]
    async fn the_log_leaves_half_of_the_memory_to_the_rest() {
        let line = Event {
            kind: Kind::Line,
            flags: flag::KEPT | flag::DETAIL,
            ..sample_event(200, 0)
        };
        let logged = |events| {
            let mut batch = Batch::of(events, 1);
            let line = line.encode().unwrap();
            assert_eq!(batch.push(&Arc::default(), &line), Push::Added);
            batch
        };
        let queue = Outbox::bounded(9, 3 * logged(1).bytes());
        // The third one only holds a line.
        for events in [1, 1, 0] {
            queue.offer(logged(events));
        }
        let envelope = sent(&queue).await.unwrap();
        assert_eq!((envelope.event_count(), envelope.has_lines()), (3, true));
        assert_eq!(envelope.losses, [(Loss::Relay, 2)]);
        queue.admitted(1);
        queue.stored(1);
        // Once the server has everything, the log passes again.
        queue.offer(logged(0));
        assert_eq!(sent(&queue).await.unwrap().event_count(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn a_batch_is_not_lost_while_it_travels() {
        let queue = Outbox::new(9);
        queue.offer(Batch::of(3, 1));
        tokio::time::advance(REPLAY.saturating_sub(Duration::from_secs(1))).await;
        sent(&queue).await.unwrap();
        // It passes its limit during the request, and the server admits it.
        tokio::time::advance(Duration::from_secs(1)).await;
        queue.offer(Batch::of(1, 2));
        queue.admitted(1);
        let next = sent(&queue).await.unwrap();
        assert_eq!((durations(&next), next.losses), (vec![2], vec![]));
    }

    #[tokio::test(start_paused = true)]
    async fn batches_that_never_left_are_all_counted_when_they_expire() {
        let queue = Outbox::new(9);
        queue.offer(Batch::of(2, 1));
        tokio::time::advance(MAX_MERGE_AGE + Duration::from_millis(1)).await;
        queue.offer(Batch::of(3, 2));
        assert_eq!(queue.pending.borrow().len(), 2);
        tokio::time::advance(REPLAY).await;
        let report = sent(&queue).await.unwrap();
        assert_eq!((report.sequence, report.event_count()), (1, 0));
        assert_eq!(report.losses, [(Loss::Relay, 5)]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_refused_batch_leaves_the_queue_and_is_reported() {
        let queue = Outbox::new(9);
        queue.lose(Loss::Agent, 5);
        queue.offer(Batch::of(3, 1));
        assert_eq!(sent(&queue).await.unwrap().sequence, 1);
        queue.refused(1);
        let report = sent(&queue).await.unwrap();
        assert_eq!((report.sequence, report.event_count()), (2, 0));
        assert_eq!(report.losses, [(Loss::Refused, 3), (Loss::Agent, 5)]);
    }
}
