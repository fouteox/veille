//! Gathers the frames of every agent into batches.
use super::{Gather, RawFrame, Sink};
use crate::protocol::{Loss, Push};
use std::time::Duration;
use tokio::{
    sync::mpsc,
    time::{Instant, timeout_at},
};

/// Longest wait of an incomplete batch, from its first frame.
const FLUSH: Duration = Duration::from_millis(20);

pub(super) struct Reader {
    frames: mpsc::Receiver<RawFrame>,
    /// The frame that did not fit in the previous batch.
    carry: Option<RawFrame>,
}

impl Reader {
    pub fn new(frames: mpsc::Receiver<RawFrame>) -> Self {
        Self {
            frames,
            carry: None,
        }
    }

    /// Waits for a first valid frame, then completes the batch until its deadline. Nothing once every stream is
    /// closed and the queue is empty.
    pub async fn next<B: Gather>(&mut self, sink: &impl Sink<B>) -> Option<B> {
        let mut batch = B::default();
        let mut deadline = None;
        loop {
            let next = match (self.carry.take(), deadline) {
                (Some(frame), _) => Some(frame),
                (None, None) => self.frames.recv().await,
                (None, Some(end)) => match timeout_at(end, self.frames.recv()).await {
                    Ok(next) => next,
                    Err(_) => return Some(batch),
                },
            };
            let Some(frame) = next else {
                return (!batch.is_empty()).then_some(batch);
            };
            match batch.push(&frame.application, &frame.data) {
                Push::Added => {
                    deadline.get_or_insert_with(|| Instant::now() + FLUSH);
                }
                Push::Invalid => sink.lose(Loss::Invalid, 1),
                Push::Full => {
                    self.carry = Some(frame);
                    return Some(batch);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{
        Batch, MAX_EVENTS, decode_wire,
        testing::{largest_event, sample_event},
    };
    use std::{cell::RefCell, sync::Arc};

    /// Keeps the reported losses. The batches are read one by one.
    #[derive(Default)]
    struct Losses(RefCell<Vec<(Loss, u64)>>);

    impl Sink<Batch> for Losses {
        fn offer(&self, _: Batch) {
            panic!("not called here")
        }
        fn lose(&self, loss: Loss, events: u64) {
            self.0.borrow_mut().push((loss, events));
        }
    }

    fn raw(data: Vec<u8>) -> RawFrame {
        RawFrame {
            application: Arc::default(),
            data,
        }
    }

    fn frame(duration_us: u32) -> RawFrame {
        raw(sample_event(200, duration_us).encode().unwrap())
    }

    fn invalid() -> RawFrame {
        raw(vec![0x91])
    }

    fn channel(capacity: usize) -> (mpsc::Sender<RawFrame>, Reader) {
        let (sender, frames) = mpsc::channel(capacity);
        (sender, Reader::new(frames))
    }

    fn durations(batch: Batch) -> Vec<u32> {
        let wire = batch.into_wire(1, 1, &[]).unwrap();
        let envelope = decode_wire(&wire.body, wire.zstd).unwrap();
        envelope.events().map(|e| e.duration_us).collect()
    }

    #[tokio::test(start_paused = true)]
    async fn a_full_batch_leaves_at_once_and_the_next_one_keeps_the_order() {
        let losses = Losses::default();
        let (sender, mut reader) = channel(MAX_EVENTS + 1);
        let extra = u32::try_from(MAX_EVENTS).unwrap() + 1;
        for n in 1..=extra {
            sender.try_send(frame(n)).unwrap();
        }
        let start = Instant::now();
        let first = reader.next(&losses).await.unwrap();
        assert_eq!(start.elapsed(), Duration::ZERO);
        assert_eq!(durations(first), (1..extra).collect::<Vec<_>>());
        assert_eq!(durations(reader.next(&losses).await.unwrap()), [extra]);
        assert!((20..=21).contains(&start.elapsed().as_millis()));
        drop(sender);
        assert!(reader.next(&losses).await.is_none());
    }

    #[tokio::test(start_paused = true)]
    async fn large_texts_cut_the_batch_on_bytes_without_losing_a_frame() {
        let losses = Losses::default();
        let (sender, mut reader) = channel(64);
        for n in 0..64 {
            let frame = raw(largest_event(n).encode().unwrap());
            sender.try_send(frame).unwrap();
        }
        drop(sender);
        let mut seen = Vec::new();
        while let Some(batch) = reader.next(&losses).await {
            seen.extend(durations(batch));
        }
        assert_eq!(seen, (0..64).collect::<Vec<_>>());
    }

    #[tokio::test(start_paused = true)]
    async fn invalid_frames_do_not_move_the_deadline() {
        let losses = Losses::default();
        let (sender, mut reader) = channel(8);
        sender.try_send(invalid()).unwrap();
        let start = Instant::now();
        let (batch, ()) = tokio::join!(reader.next(&losses), async {
            tokio::time::sleep(Duration::from_millis(10)).await;
            sender.try_send(frame(2)).unwrap();
            tokio::time::sleep(Duration::from_millis(14)).await;
            sender.try_send(invalid()).unwrap();
            sender.try_send(frame(4)).unwrap();
        });
        assert!((30..=31).contains(&start.elapsed().as_millis()));
        assert_eq!(durations(batch.unwrap()), [2, 4]);
        assert_eq!(*losses.0.borrow(), [(Loss::Invalid, 1); 2]);
    }
}
