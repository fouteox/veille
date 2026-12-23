//! The storage: SQLite files, without any other program.
mod alert_rules;
mod chart;
mod details;
mod files;
mod functions;
mod hours;
mod issues;
mod lists;
mod minutes;
mod outbox;
mod period;
mod recent;
mod sketch;
mod stack;
#[cfg(test)]
mod tests;
mod trace;
mod traffic;
mod window;
mod writer;

pub use chart::{Chart, Curve};
pub use issues::{IssuePage, State};
pub use lists::{List, Order, RunKind};
pub use period::Period;
pub use trace::TraceEvent;
pub use traffic::Traffic;
pub use window::Rows;

use crate::{
    clock::now,
    ingest::{BatchStore, Group},
};
use anyhow::Result;
use files::Files;
use futures_util::{FutureExt, future::BoxFuture};
use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::{sync::Semaphore, task::spawn_blocking};
use tracing::error;
use window::Reader;
use writer::Writer;

/// Days kept for the hours and the issues. The events and the minutes go earlier.
const HOURS_KEPT_DAYS: u64 = 90;
/// Reads at the same time. A read that its client gave up keeps its place until its end.
const READERS: usize = 2;
const READ_TIMEOUT: Duration = Duration::from_secs(5);

struct Inner {
    files: Files,
    writer: Mutex<Writer>,
    /// End of the last computed hour.
    closed: AtomicU64,
    retention_days: u64,
    launched: Instant,
}

impl Inner {
    /// Start of Veille, for the present clock: it may have been wrong at that time. Or the end of a full disk.
    fn started(&self) -> u64 {
        let now = now();
        let started = now.saturating_sub(self.launched.elapsed().as_secs());
        self.files.attentive_since(now, started)
    }
}

pub struct Storage {
    inner: Arc<Inner>,
    readers: Arc<Semaphore>,
}

/// At the start: draws the issues from the files that expired during the stop, before their removal.
fn catch_up(files: &Files, now: u64, retention_days: u64) -> Result<u64> {
    // First the hours, which set the damaged days aside.
    let caught_up = files
        .without_damage(now, || hours::close_hours(files, now))
        // While Veille was stopped, it may have missed a run of the scheduler: draw no conclusion.
        .and_then(|closed| files.without_damage(now, || issues::track(files, now, now, closed)));
    // Even after a failure: on a full disk, the removal gives back the room that is missing to start.
    let closed = hours::refresh(files, now, retention_days);
    caught_up.and(closed)
}

impl Storage {
    pub fn open(folder: PathBuf, retention_days: u64) -> Result<Self> {
        let files = Files::open(folder)?;
        // Neither a full disk nor an unreadable file stops Veille: `refresh` soon tries again.
        let closed = catch_up(&files, now(), retention_days).unwrap_or_else(|error| {
            error!("the storage did not catch up: {error:#}");
            0
        });
        let writer = Mutex::new(Writer::open(&files, now())?);
        Ok(Self {
            inner: Arc::new(Inner {
                files,
                writer,
                closed: AtomicU64::new(closed),
                retention_days,
                launched: Instant::now(),
            }),
            readers: Arc::new(Semaphore::new(READERS)),
        })
    }

    /// SQLite blocks: away from the thread that serves the connections.
    async fn run<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Inner) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let inner = self.inner.clone();
        spawn_blocking(move || work(&inner)).await?
    }

    async fn read<T: Send + 'static>(
        &self,
        work: impl Fn(&Reader) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let place = self.readers.clone().acquire_owned().await?;
        self.run(move |inner| {
            let _place = place;
            let reader = Reader {
                files: &inner.files,
                now: now(),
                closed: inner.closed.load(Ordering::Relaxed),
                started: inner.started(),
                retention_days: inner.retention_days,
                time_limit: READ_TIMEOUT,
            };
            inner.files.without_damage(reader.now, || work(&reader))
        })
        .await
    }

    /// Computes the finished hours and removes what is too old.
    pub async fn refresh(&self) -> Result<()> {
        self.run(|inner| {
            let closed = hours::refresh(&inner.files, now(), inner.retention_days)?;
            inner.closed.store(closed, Ordering::Relaxed);
            Ok(())
        })
        .await
    }

    /// Draws the issues from the entries written since the last call.
    pub async fn track_issues(&self) -> Result<()> {
        self.run(|inner| {
            let (now, started) = (now(), inner.started());
            let closed = inner.closed.load(Ordering::Relaxed);
            let track = || issues::track(&inner.files, now, started, closed);
            inner.files.without_damage(now, track)
        })
        .await
    }

    /// Writes the alerts to send on these channels. True when there are some.
    pub async fn write_alerts(&self, channels: Vec<&'static str>) -> Result<bool> {
        self.run(move |inner| {
            alert_rules::write_alerts(&inner.files, now(), inner.started(), &channels)
        })
        .await
    }

    /// False when this issue does not exist.
    pub async fn choose(&self, id: u32, state: State) -> Result<bool> {
        self.run(move |inner| issues::choose(&inner.files, now(), id, state))
            .await
    }

    pub async fn issues(&self, state: State) -> Result<Rows> {
        self.read(move |reader| reader.issues(state)).await
    }

    pub async fn issue(&self, id: u32, period: Period) -> Result<Option<IssuePage>> {
        self.read(move |reader| reader.issue(id, period)).await
    }

    pub async fn list(&self, list: List, period: Period) -> Result<Rows> {
        self.read(move |reader| reader.list(list, period)).await
    }

    pub async fn runs(
        &self,
        kind: RunKind,
        key: u64,
        order: Order,
        period: Period,
    ) -> Result<Rows> {
        self.read(move |reader| reader.runs(kind, key, order, period))
            .await
    }

    pub async fn chart(&self, curve: Curve, key: Option<u64>, period: Period) -> Result<Chart> {
        self.read(move |reader| reader.chart(curve, key, period))
            .await
    }

    pub async fn trace(&self, id: u64) -> Result<Vec<TraceEvent>> {
        self.read(move |reader| reader.trace(id)).await
    }

    #[expect(
        clippy::redundant_closure_for_method_calls,
        reason = "the method alone is not general enough over the lifetime of the reader"
    )]
    pub async fn traffic(&self) -> Result<Traffic> {
        self.read(|reader| reader.traffic()).await
    }
}

impl BatchStore for Storage {
    fn insert(&self, batches: Group) -> BoxFuture<'_, Result<()>> {
        self.run(move |inner| {
            let writer = inner.writer.lock();
            let mut writer = writer.unwrap_or_else(PoisonError::into_inner);
            writer.insert(&inner.files, now(), &batches)
        })
        .boxed()
    }

    fn last_batch(&self, sender: u64) -> BoxFuture<'_, Result<u64>> {
        self.run(move |inner| writer::last_batch(&inner.files, now(), sender))
            .boxed()
    }
}
