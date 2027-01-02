//! A storage that fails on demand, and batches to send to it.
use super::{BatchStore, Group, Intake, LeftOut, queue::Queue};
use crate::protocol::{Envelope, Event, Losses, SLOW_WRITE, testing::sample_event};
use anyhow::{Result, bail};
use futures_util::{FutureExt, TryFutureExt, future::BoxFuture};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};
use tokio::time::{Instant, sleep};

/// Identity of the server itself.
pub const INSTANCE: u64 = 1;

/// Fails its first attempts, then writes. Keeps all it has received.
pub struct FragileStore {
    /// Until this instant, each write is slow, then fails.
    frozen_until: Instant,
    /// How long each successful write lasts.
    duration: Duration,
    /// The volume is almost full.
    is_filling: bool,
    pub failures: Mutex<u32>,
    pub attempts: Mutex<usize>,
    /// Sender, number, losses and events of each batch.
    pub written: Mutex<Vec<(u64, u64, Losses, usize)>>,
}

impl FragileStore {
    pub fn new(failures: u32) -> Arc<Self> {
        Arc::new(Self {
            failures: failures.into(),
            ..Self::empty(Duration::ZERO)
        })
    }

    pub fn frozen(outage: Duration) -> Arc<Self> {
        Arc::new(Self::empty(outage))
    }

    pub fn slow(duration: Duration) -> Arc<Self> {
        Arc::new(Self {
            duration,
            ..Self::empty(Duration::ZERO)
        })
    }

    pub fn filling() -> Arc<Self> {
        Arc::new(Self {
            is_filling: true,
            ..Self::empty(Duration::ZERO)
        })
    }

    fn empty(outage: Duration) -> Self {
        Self {
            frozen_until: Instant::now() + outage,
            duration: Duration::ZERO,
            is_filling: false,
            failures: Mutex::default(),
            attempts: Mutex::default(),
            written: Mutex::default(),
        }
    }

    async fn write(&self, batches: Group) -> Result<()> {
        if Instant::now() < self.frozen_until {
            sleep(SLOW_WRITE).await;
            bail!("frozen");
        }
        *self.attempts.lock().unwrap() += 1;
        {
            let mut failures = self.failures.lock().unwrap();
            if *failures > 0 {
                *failures -= 1;
                bail!("unavailable");
            }
        }
        sleep(self.duration).await;
        let rows = batches.iter().map(|batch| {
            let envelope = &batch.envelope;
            let losses = envelope.losses.clone();
            let events = envelope.event_count();
            (envelope.sender, envelope.sequence, losses, events)
        });
        self.written.lock().unwrap().extend(rows);
        Ok(())
    }
}

impl BatchStore for FragileStore {
    fn insert(&self, batches: Group) -> BoxFuture<'_, Result<LeftOut>> {
        self.write(batches).map_ok(|()| LeftOut::default()).boxed()
    }
    fn last_batch(&self, _: u64) -> BoxFuture<'_, Result<u64>> {
        async { Ok(40) }.boxed()
    }
    fn has_room_for_lines(&self) -> bool {
        !self.is_filling
    }
}

/// The next batch of sender 3.
pub fn envelope(events: Vec<Event>) -> Envelope {
    static SEQUENCE: AtomicU64 = AtomicU64::new(1);
    Envelope {
        sender: 3,
        sequence: SEQUENCE.fetch_add(1, Ordering::Relaxed),
        shares: vec![events.into()],
        ..Envelope::default()
    }
}

pub fn sample() -> Envelope {
    envelope(vec![sample_event(200, 100), sample_event(503, 300)])
}

pub fn numbered(sequence: u64, losses: Losses) -> Envelope {
    Envelope {
        sequence,
        losses,
        ..sample()
    }
}

/// Sender 3 is already known, and nothing is written.
pub(super) fn intake(queue: Queue) -> Intake {
    let intake = Intake::new(FragileStore::new(0), queue);
    assert!(intake.senders.register(3, 0));
    intake
}

/// With its writer.
pub fn start(store: &Arc<FragileStore>) -> Intake {
    let (intake, writer) = Intake::with_writer(store.clone(), INSTANCE);
    tokio::spawn(writer);
    intake
}
