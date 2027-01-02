//! The storage: SQLite files, without any other program.
mod alert_rules;
mod applications;
mod chart;
mod details;
mod erase;
mod files;
mod functions;
mod hours;
mod issues;
mod lists;
mod log;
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

pub use applications::{Application, Applications, FIRST};
pub use chart::{Chart, Curve};
pub use files::keep_temporary_files_here;
pub use issues::{Choice, IssueList, IssuePage, LogLine, State};
pub use lists::{List, Order, RunKind};
pub use log::{LogPage, Search};
pub use period::Period;
pub use trace::TraceEvent;
pub use traffic::Traffic;
pub use window::Rows;

use crate::{
    alerts::{Message, Place},
    clock::{now, now_us},
    ingest::Group,
};
use alert_rules::Subject;
use anyhow::{Context, Result};
use files::Files;
use std::{
    path::{self, PathBuf},
    sync::{
        Arc, Mutex, OnceLock, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::{sync::Semaphore, task::spawn_blocking};
use tracing::{error, info};
use window::Reader;
use writer::{Part, Writer};

/// Days kept for the hours and the issues. The events and the minutes go earlier.
const HOURS_KEPT_DAYS: u64 = 90;
const READ_TIMEOUT: Duration = Duration::from_secs(5);

struct Inner {
    files: Files,
    /// The name of the application, once it has given one. It never changes.
    name: OnceLock<Arc<str>>,
    writer: Mutex<Writer>,
    /// Held by what erases, or ends an erasure.
    erasure: Mutex<()>,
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

    /// An erased issue has left the screens: what fails here is no failure for the reader, and is tried again.
    fn end_erasures(&self) {
        if let Err(error) = self.files.without_damage(now(), || self.files.clean()) {
            error!("an erasure is not over: {error:#}");
        }
    }
}

/// The files of one application.
pub struct Storage {
    pub id: u32,
    inner: Arc<Inner>,
    readers: Arc<Semaphore>,
}

/// At the start: draws the issues from the files that expired during the stop, before their removal.
fn catch_up(files: &Files, now_us: u64, retention_days: u64) -> Result<u64> {
    let now = now_us / 1_000_000;
    // First the hours, which set the damaged days aside.
    let caught_up = files
        .without_damage(now, || hours::close_hours(files, now))
        // While Veille was stopped, it may have missed a run of the scheduler: draw no conclusion.
        .and_then(|closed| files.without_damage(now, || issues::track(files, now_us, now, closed)));
    // Even after a failure: on a full disk, the removal gives back the room that is missing to start.
    let closed = hours::refresh(files, now, retention_days);
    caught_up.and(closed)
}

impl Storage {
    /// `readers`: the places that the reads of every application share.
    pub fn open(
        id: u32,
        folder: PathBuf,
        retention_days: u64,
        readers: Arc<Semaphore>,
    ) -> Result<Self> {
        let files = Files::open(folder)?;
        // Neither a full disk nor an unreadable file stops Veille: `refresh` soon tries again.
        let closed = catch_up(&files, now_us(), retention_days).unwrap_or_else(|error| {
            error!("the storage did not catch up: {error:#}");
            0
        });
        let writer = Mutex::new(Writer::open(&files, now())?);
        let name = files.name()?.map(|name| OnceLock::from(Arc::from(name)));
        Ok(Self {
            id,
            inner: Arc::new(Inner {
                files,
                name: name.unwrap_or_default(),
                writer,
                erasure: Mutex::default(),
                closed: AtomicU64::new(closed),
                retention_days,
                launched: Instant::now(),
            }),
            readers,
        })
    }

    /// Empty before the application gives one.
    pub fn name(&self) -> Arc<str> {
        self.inner.name.get().cloned().unwrap_or_default()
    }

    async fn rename(&self, name: Arc<str>) -> Result<()> {
        self.run(move |inner| {
            inner.files.rename(&name)?;
            inner.name.get_or_init(|| name);
            Ok(())
        })
        .await
    }

    /// Nothing is left of what this application sent.
    fn is_unused(&self) -> Result<bool> {
        self.inner.files.is_unused()
    }

    /// SQLite blocks: away from the thread that serves the connections.
    async fn run<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Inner) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let inner = self.inner.clone();
        // The errors of the system name no file, and each application has its own.
        let folder = || {
            let folder = &self.inner.files.folder;
            let folder = path::absolute(folder).unwrap_or_else(|_| folder.clone());
            folder.display().to_string()
        };
        spawn_blocking(move || work(&inner))
            .await?
            .with_context(folder)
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

    /// Computes the finished hours, removes what is too old and ends the erasures.
    pub async fn refresh(&self) -> Result<()> {
        self.run(|inner| {
            let closed = hours::refresh(&inner.files, now(), inner.retention_days)?;
            inner.closed.store(closed, Ordering::Relaxed);
            // After an interruption, or once a full disk has room again.
            if let Ok(_alone) = inner.erasure.try_lock() {
                inner.end_erasures();
            }
            Ok(())
        })
        .await
    }

    /// Draws the issues from the entries written since the last call.
    pub async fn track_issues(&self) -> Result<()> {
        self.run(|inner| {
            let started = inner.started();
            let closed = inner.closed.load(Ordering::Relaxed);
            let track = || issues::track(&inner.files, now_us(), started, closed);
            inner.files.without_damage(now(), track)
        })
        .await
    }

    /// Writes the alerts to send on these channels. True when there are some. `among_others`: they say which
    /// application they are about. `dashboard`: they lead to it.
    pub async fn write_alerts(
        &self,
        channels: Vec<&'static str>,
        among_others: bool,
        dashboard: Option<String>,
    ) -> Result<bool> {
        let subject = Subject {
            id: self.id,
            application: self.name().to_string(),
            among_others,
            dashboard,
        };
        self.run(move |inner| {
            alert_rules::write_alerts(&inner.files, now(), inner.started(), &channels, &subject)
        })
        .await
    }

    /// The oldest message beyond this place that this channel has not sent yet.
    async fn next_alert(&self, channel: &'static str, after: Place) -> Result<Option<Message>> {
        let id = self.id;
        self.run(move |inner| outbox::next(&inner.files, id, channel, after))
            .await
    }

    async fn alert_sent(&self, id: i64) -> Result<()> {
        self.run(move |inner| outbox::remove(&inner.files, id))
            .await
    }

    /// False when this issue does not exist.
    pub async fn choose(&self, id: u32, choice: Choice) -> Result<bool> {
        self.run(move |inner| issues::choose(&inner.files, now_us(), id, choice))
            .await
    }

    /// Erases an issue and its occurrences. False when it does not exist.
    pub async fn erase_issue(&self, id: u32) -> Result<bool> {
        self.erase(format!("issue {id}"), move |files, now| {
            erase::erase_issue(files, now, id)
        })
        .await
    }

    /// Erases what a user did, known by their fingerprint. False when nothing is known of them.
    pub async fn erase_user(&self, user: u64) -> Result<bool> {
        // The log must not keep what was just erased.
        self.erase("a user".into(), move |files, now| {
            erase::erase_user(files, now, user)
        })
        .await
    }

    async fn erase(
        &self,
        what: String,
        erase: impl Fn(&Files, u64) -> Result<bool> + Send + 'static,
    ) -> Result<bool> {
        // An occurrence can report other issues, which must know it before it goes. This also keeps the number of the last
        // issue, for no other one to take it.
        self.track_issues().await?;
        let application = self.id;
        self.run(move |inner| {
            let _alone = inner.erasure.lock().unwrap_or_else(PoisonError::into_inner);
            let erase = || erase(&inner.files, now());
            let erased = inner.files.without_damage(now(), erase);
            if let Ok(true) = erased {
                info!(application, "erased {what}");
            }
            inner.end_erasures();
            erased
        })
        .await
    }

    pub async fn issues(&self, state: State) -> Result<IssueList> {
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

    pub async fn trace(&self, id: u64, every_line: bool) -> Result<Vec<TraceEvent>> {
        self.read(move |reader| reader.trace(id, every_line)).await
    }

    pub fn has_room_for_lines(&self) -> bool {
        self.inner.files.has_room_for_lines()
    }

    pub async fn log(&self, search: Search) -> Result<LogPage> {
        self.read(move |reader| reader.log(&search, log::SEARCH_TIME))
            .await
    }

    #[expect(
        clippy::redundant_closure_for_method_calls,
        reason = "the method alone is not general enough over the lifetime of the reader"
    )]
    pub async fn traffic(&self) -> Result<Traffic> {
        self.read(|reader| reader.traffic()).await
    }
}

impl Storage {
    async fn write(&self, batches: Group, part: Part) -> Result<()> {
        self.run(move |inner| {
            let writer = inner.writer.lock();
            let mut writer = writer.unwrap_or_else(PoisonError::into_inner);
            writer.insert(&inner.files, now(), &batches, &part)
        })
        .await
    }

    async fn last_batch(&self, sender: u64) -> Result<u64> {
        self.run(move |inner| writer::last_batch(&inner.files, now(), sender))
            .await
    }
}
