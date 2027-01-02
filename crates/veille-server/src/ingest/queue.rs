//! The admitted batches that are not written yet.
use crate::protocol::{Envelope, Event, MAX_EVENTS, Schedule, Share};
use std::{sync::Arc, time::Duration};
use tokio::{
    sync::{OwnedSemaphorePermit, Semaphore, mpsc},
    time::{Instant, timeout_at},
};

/// Beyond, a relay keeps its batches and tries again.
const QUEUE_BYTES: u32 = 32 << 20;
/// Rows of one write.
const MAX_ROWS: usize = 4096;
/// One write each second at most: each one waits for the disk.
const WRITE_INTERVAL: Duration = Duration::from_secs(1);

/// Batches shared with the write in progress.
pub type Group = Vec<Arc<QueuedBatch>>;
pub(super) type Batches = mpsc::UnboundedReceiver<QueuedBatch>;

pub struct QueuedBatch {
    pub envelope: Envelope,
    pub(super) arrived: Instant,
    /// Its place in the queue, given back when it disappears.
    _room: Option<OwnedSemaphorePermit>,
}

impl QueuedBatch {
    pub fn new(envelope: Envelope) -> Self {
        Self {
            envelope,
            arrived: Instant::now(),
            _room: None,
        }
    }

    /// Whether its events have waited this long at this instant. Losses alone have no age.
    pub fn is_late(&self, limit: Duration, at: Instant) -> bool {
        self.envelope.event_count() > 0 && at >= self.arrived + limit
    }
}

/// Bounded in bytes: a batch can hold one small request or a thousand long stacks.
pub struct Queue {
    batches: mpsc::UnboundedSender<QueuedBatch>,
    room: Arc<Semaphore>,
    capacity: u32,
}

/// Memory used by a batch, more or less.
pub(super) fn weight(envelope: &Envelope) -> u32 {
    let event = |event: &Event| {
        let texts = [
            &event.label,
            &event.exception_class,
            &event.message,
            &event.stack,
            &event.queue,
            &event.server,
            &event.release,
            &event.repeat_location,
        ];
        texts.map(String::len).into_iter().sum::<usize>()
    };
    let schedule = |schedule: &Schedule| {
        let names = schedule.tasks.iter().map(|(task, _)| task.len());
        size_of_val(&*schedule.tasks) + names.sum::<usize>()
    };
    let share = |share: &Share| {
        size_of_val(share)
            + share.application.len()
            + size_of_val(&*share.events)
            + share.events.iter().map(event).sum::<usize>()
            + size_of_val(&*share.schedules)
            + share.schedules.iter().map(schedule).sum::<usize>()
    };
    let bytes = size_of::<QueuedBatch>() + envelope.shares.iter().map(share).sum::<usize>();
    u32::try_from(bytes).unwrap_or(u32::MAX)
}

impl Queue {
    pub fn new() -> (Self, Batches) {
        Self::bounded(QUEUE_BYTES)
    }

    pub(super) fn bounded(capacity: u32) -> (Self, Batches) {
        let (batches, waiting) = mpsc::unbounded_channel();
        let queue = Self {
            batches,
            room: Arc::new(Semaphore::new(capacity as usize)),
            capacity,
        };
        (queue, waiting)
    }

    pub(super) fn is_half_full(&self) -> bool {
        self.room.available_permits() < self.capacity as usize / 2
    }

    /// Gives the batch back when it does not fit.
    pub(super) fn push(&self, envelope: Envelope) -> Result<(), Envelope> {
        let room = self.room.clone();
        let Ok(room) = room.try_acquire_many_owned(weight(&envelope)) else {
            return Err(envelope);
        };
        let batch = QueuedBatch {
            _room: Some(room),
            ..QueuedBatch::new(envelope)
        };
        let sent = self.batches.send(batch);
        sent.map_err(|refused| refused.0.envelope)
    }

    /// Waits until every batch is written, or counted as lost. No other one is admitted from now on.
    pub async fn emptied(&self) {
        if let Ok(room) = self.room.acquire_many(self.capacity).await {
            room.forget();
        }
    }
}

/// Adds to the group the first batch, then those that fit in the same write. Stopped, it leaves in the group all that
/// it took from the queue.
pub(super) async fn gather(first: QueuedBatch, group: &mut Group, waiting: &mut Batches) {
    // The time spent in the queue counts in the interval.
    let deadline = first.arrived + WRITE_INTERVAL;
    let mut rows = first.envelope.event_count();
    group.push(Arc::new(first));
    // Leave room for a whole batch: none is ever cut.
    while rows <= MAX_ROWS - MAX_EVENTS {
        // A waiting batch comes first, even after the deadline.
        let batch = timeout_at(deadline, waiting.recv()).await.ok().flatten();
        let Some(batch) = batch else { break };
        rows += batch.envelope.event_count();
        group.push(Arc::new(batch));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        ingest::testing::{envelope, sample},
        protocol::testing::sample_event,
    };
    use tokio::time::advance;

    async fn next_rows(waiting: &mut Batches) -> Option<Vec<Event>> {
        let mut batches = Group::new();
        gather(waiting.recv().await?, &mut batches, waiting).await;
        let events = batches.iter().flat_map(|batch| batch.envelope.events());
        Some(events.cloned().collect())
    }

    fn channel(envelopes: Vec<Envelope>) -> (mpsc::UnboundedSender<QueuedBatch>, Batches) {
        let (sender, waiting) = mpsc::unbounded_channel();
        for envelope in envelopes {
            sender.send(QueuedBatch::new(envelope)).unwrap();
        }
        (sender, waiting)
    }

    fn full_batch() -> Envelope {
        envelope(vec![sample_event(200, 1); MAX_EVENTS])
    }

    /// Four full batches reach the limit of a write.
    fn full_write_and(tail: Envelope) -> Vec<Envelope> {
        vec![full_batch(), full_batch(), full_batch(), full_batch(), tail]
    }

    #[test]
    fn a_batch_weighs_all_its_texts_and_little_more() {
        let text = || "é".repeat(100);
        let bare = Envelope {
            shares: vec![vec![Event::default()].into()],
            ..Envelope::default()
        };
        let full = Share {
            application: text().into(),
            events: vec![Event {
                label: text(),
                exception_class: text(),
                message: text(),
                stack: text(),
                queue: text(),
                server: text(),
                release: text(),
                repeat_location: text(),
                ..Event::default()
            }],
            schedules: vec![Schedule {
                start_us: 1,
                tasks: vec![(text(), 1); 50],
            }],
        };
        let full = Envelope {
            shares: vec![full],
            ..Envelope::default()
        };
        let texts = 59 * 200;
        assert!((texts..texts + 4096).contains(&(weight(&full) - weight(&bare))));
    }

    #[tokio::test]
    async fn waiting_batches_keep_every_event_once_and_in_order() {
        let mut count = 0;
        let mut event = || {
            count += 1;
            sample_event(200, count)
        };
        let envelopes = (1..=32).cycle().take(256);
        let envelopes = envelopes
            .map(|n| envelope((0..n).map(|_| event()).collect()))
            .collect();
        let (sender, mut waiting) = channel(envelopes);
        drop(sender);
        let (mut durations, mut sizes) = (Vec::new(), Vec::new());
        while let Some(rows) = next_rows(&mut waiting).await {
            sizes.push(rows.len());
            durations.extend(rows.into_iter().map(|event| event.duration_us));
        }
        assert_eq!(sizes.len(), 2);
        assert!((MAX_ROWS - MAX_EVENTS..=MAX_ROWS).contains(&sizes[0]));
        assert_eq!(durations, (1..=count).collect::<Vec<_>>());
    }

    #[tokio::test(start_paused = true)]
    async fn batches_gather_until_the_deadline_or_the_limit() {
        let (sender, mut waiting) = channel(vec![sample(), sample()]);
        assert_eq!(next_rows(&mut waiting).await.unwrap().len(), 4);
        drop(sender);
        assert!(next_rows(&mut waiting).await.is_none());

        let (sender, mut waiting) = channel(full_write_and(full_batch()));
        drop(sender);
        assert_eq!(next_rows(&mut waiting).await.unwrap().len(), MAX_ROWS);
        let tail = next_rows(&mut waiting).await.unwrap();
        assert!(full_batch().events().eq(&tail));
        assert!(next_rows(&mut waiting).await.is_none());
    }

    #[tokio::test(start_paused = true)]
    async fn a_batch_keeps_its_own_deadline_after_a_full_write() {
        let start = Instant::now();
        let (_sender, mut waiting) = channel(full_write_and(sample()));
        advance(Duration::from_millis(800)).await;
        assert_eq!(next_rows(&mut waiting).await.unwrap().len(), MAX_ROWS);
        let tail = next_rows(&mut waiting).await.unwrap();
        assert!(sample().events().eq(&tail));
        assert!((1000..=1001).contains(&start.elapsed().as_millis()));
    }

    #[tokio::test(start_paused = true)]
    async fn time_spent_behind_a_write_counts_in_the_interval() {
        for (age, remaining) in [(0, 1000), (850, 150), (1700, 0)] {
            let (queue, mut waiting) = Queue::new();
            queue.push(sample()).unwrap();
            // The writer is still busy with the previous batches.
            advance(Duration::from_millis(age)).await;
            for _ in 0..127 {
                queue.push(sample()).unwrap();
            }
            let ready = Instant::now();
            assert_eq!(next_rows(&mut waiting).await.unwrap().len(), 256);
            assert!(waiting.is_empty());
            let waited = ready.elapsed().as_millis();
            assert!((remaining..=remaining + 1).contains(&waited));
        }
    }
}
