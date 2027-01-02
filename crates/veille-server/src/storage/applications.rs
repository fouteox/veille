//! The applications that this Veille follows. Each one has a folder of its own, with the same files: nothing that
//! reads or computes ever meets the events of another one.
//!
//! The first one is in the data folder itself, where it was when Veille only followed one. It keeps the events of the
//! applications that give no name, and the first name it hears becomes its own. Its files also hold what does not
//! belong to any application: the losses, and where each relay stands.
use super::{Storage, issues, writer::Part};
use crate::{
    alerts::{Message, Outbox, Place},
    ingest::{BatchStore, Group, LeftOut},
    protocol::{SLOW_WRITE, STORAGE_RETRY},
};
use anyhow::{Context, Error, Result};
use futures_util::{
    FutureExt,
    future::{BoxFuture, join_all},
};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    fs, io, mem,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, Once, PoisonError, RwLock},
    time::Duration,
};
use tokio::{sync::Semaphore, task::spawn_blocking, time::Instant};
use tracing::error;

const FOLDER: &str = "applications";
/// Next to their folders.
const LAST: &str = "last";
pub const FIRST: u32 = 1;
/// Any account of the machine can send a new name, and each one takes some memory and some files.
const MAX_APPLICATIONS: usize = 50;
/// Reads at the same time, all applications together. A read that its client gave up keeps its place until its end.
const READERS: usize = 2;
/// How long the others wait for an application that cannot be written.
const APPLICATION_RETRY: Duration = Duration::from_secs(180);
/// The age at which a batch waits for no application any more: one attempt at least remains before it is abandoned.
const LAST_CHANCE: Duration = STORAGE_RETRY.saturating_sub(SLOW_WRITE.saturating_mul(3));

/// An application, as the dashboard offers it.
#[derive(Debug, PartialEq, Serialize)]
pub struct Application {
    pub id: u32,
    /// Empty when it gives none.
    pub name: String,
    /// Issues to handle.
    pub todo: usize,
    /// False as long as nothing arrived from it.
    pub received: bool,
}

/// An application that a write could not reach.
struct Failure {
    id: u32,
    names: Vec<Arc<str>>,
    error: Error,
}

/// An application that fails while the others work.
struct Failing {
    since: Instant,
    last: Instant,
}

pub struct Applications {
    folder: PathBuf,
    retention_days: u64,
    readers: Arc<Semaphore>,
    first: Arc<Storage>,
    /// By number, which is the name of their folder.
    others: RwLock<BTreeMap<u32, Arc<Storage>>>,
    /// Said once: the dashboard counts what is refused.
    refusal: Once,
    /// By number. All those that cannot be created share the next one.
    failing: Mutex<BTreeMap<u32, Failing>>,
    /// Sender, number and application of what is already written from the batches that wait for another application.
    ahead: Mutex<HashSet<(u64, u64, Arc<str>)>>,
}

impl Applications {
    pub fn open(folder: PathBuf, retention_days: u64) -> Result<Self> {
        let readers = Arc::new(Semaphore::new(READERS));
        let first = Storage::open(FIRST, folder.clone(), retention_days, readers.clone())?;
        let mut others = BTreeMap::new();
        let numbers = numbers(&folder.join(FOLDER))?;
        // Like those of an older Veille, a number that was not kept yet. A full disk does not stop the start.
        if let Some(id) = numbers.last().filter(|id| **id > last_number(&folder))
            && let Err(error) = keep_last_number(&folder, *id)
        {
            error!("the number of the last application was not kept: {error}");
        }
        for id in numbers {
            let path = path(&folder, id);
            let storage = Storage::open(id, path.clone(), retention_days, readers.clone());
            let storage = storage.with_context(|| path.display().to_string())?;
            // Its creation was interrupted, or everything it had received is now too old.
            // An unreadable file proves nothing: the application stays.
            if storage.is_unused().unwrap_or_default() {
                drop(storage);
                fs::remove_dir_all(path)?;
            } else {
                others.insert(id, Arc::new(storage));
            }
        }
        Ok(Self {
            folder,
            retention_days,
            readers,
            first: Arc::new(first),
            others: RwLock::new(others),
            refusal: Once::new(),
            failing: Mutex::default(),
            ahead: Mutex::default(),
        })
    }

    pub fn first(&self) -> &Arc<Storage> {
        &self.first
    }

    pub fn all(&self) -> Vec<Arc<Storage>> {
        let others = self.others.read().unwrap_or_else(PoisonError::into_inner);
        let others = others.values().cloned();
        [self.first.clone()].into_iter().chain(others).collect()
    }

    pub fn get(&self, id: u32) -> Option<Arc<Storage>> {
        self.all().into_iter().find(|storage| storage.id == id)
    }

    pub async fn list(&self) -> Vec<Application> {
        let applications = self.all().into_iter().map(async |storage| {
            let read = storage.read(|reader| {
                let todo = issues::todo(&reader.files.read_durable()?)?;
                Ok((todo.len(), !reader.files.is_unused()?))
            });
            // An unreadable one does not hide the others: its own screens say that it is.
            let (todo, received) = read.await.unwrap_or_else(|error| {
                error!("{}: {error:#}", storage.name());
                (0, true)
            });
            Application {
                id: storage.id,
                name: storage.name().to_string(),
                todo,
                received,
            }
        });
        join_all(applications).await
    }

    /// The number that a new application would take.
    fn next(&self) -> u32 {
        let others = self.others.read().unwrap_or_else(PoisonError::into_inner);
        let last = others.last_key_value().map_or(FIRST, |(id, _)| *id);
        last.max(last_number(&self.folder)) + 1
    }

    /// The one that receives the events under this name. The first one also keeps those without any name.
    fn find(&self, name: &str) -> Option<Arc<Storage>> {
        let known = |storage: &Arc<Storage>| *storage.name() == *name || name.is_empty();
        self.all().into_iter().find(known)
    }

    /// For a name seen for the first time. Nowhere beyond the limit.
    /// Only the writer calls it, so two calls never create the same one.
    async fn create(&self, name: &Arc<str>) -> Result<Option<Arc<Storage>>> {
        if self.first.name().is_empty() {
            self.first.rename(name.clone()).await?;
            return Ok(Some(self.first.clone()));
        }
        if self.all().len() >= MAX_APPLICATIONS {
            return Ok(None);
        }
        let id = self.next();
        let (path, days, readers) = (
            path(&self.folder, id),
            self.retention_days,
            self.readers.clone(),
        );
        let storage = spawn_blocking(move || Storage::open(id, path, days, readers)).await??;
        storage.rename(name.clone()).await?;
        keep_last_number(&self.folder, id)?;
        let storage = Arc::new(storage);
        let mut others = self.others.write().unwrap_or_else(PoisonError::into_inner);
        others.insert(id, storage.clone());
        Ok(Some(storage))
    }

    /// What each application keeps of these batches: the first one, the others, then those that cannot be created.
    async fn distribute(
        &self,
        batches: &Group,
    ) -> (Part, BTreeMap<u32, (Arc<Storage>, Part)>, Vec<Failure>) {
        let mut names = Vec::new();
        for share in batches.iter().flat_map(|batch| &batch.envelope.shares) {
            if !names.contains(&share.application) {
                names.push(share.application.clone());
            }
        }
        let mut first = Part {
            is_first: true,
            ..Part::default()
        };
        let mut others = BTreeMap::<u32, (Arc<Storage>, Part)>::new();
        let mut failures = Vec::<Failure>::new();
        for name in names {
            let storage = match self.find(&name) {
                // What stops one creation stops the next ones, and each attempt can be slow.
                None if let Some(failure) = failures.first_mut() => {
                    failure.names.push(name);
                    continue;
                }
                None => self.create(&name).await,
                known => Ok(known),
            };
            match storage {
                Ok(Some(storage)) if storage.id == FIRST => first.names.push(name),
                Ok(Some(storage)) => {
                    let (_, part) = others
                        .entry(storage.id)
                        .or_insert_with(|| (storage, Part::default()));
                    part.names.push(name);
                }
                Ok(None) => {
                    self.refusal.call_once(|| {
                        error!(
                            "events refused: Veille already follows {MAX_APPLICATIONS} applications"
                        );
                    });
                    first.refused.push(name);
                }
                Err(error) => failures.push(Failure {
                    id: self.next(),
                    names: vec![name],
                    error,
                }),
            }
        }
        (first, others, failures)
    }

    /// Every application waits for the one that fails, but not for too long: then only its own events are left out.
    async fn write(&self, batches: Group) -> Result<LeftOut> {
        let (first, others, mut failures) = self.distribute(&batches).await;
        let writes = others.into_values().map(async |(storage, part)| {
            let names = part.names.clone();
            let written = storage.write(batches.clone(), part).await;
            (storage.id, names, written)
        });
        let (mut written, mut written_names) = (Vec::new(), Vec::new());
        for (id, names, result) in join_all(writes).await {
            match result {
                Ok(()) => {
                    written.push(id);
                    written_names.extend(names);
                }
                Err(error) => failures.push(Failure { id, names, error }),
            }
        }
        let now = Instant::now();
        let is_last_chance = batches.iter().any(|batch| batch.is_late(LAST_CHANCE, now));
        let broken = self.broken(now);
        let is_broken = |failure: &Failure| broken.contains(&failure.id);
        let waits = |failure: &Failure| !is_last_chance && !is_broken(failure);
        let mut refused = first.refused.clone();
        // The last one: a relay forgets a batch once this file knows it.
        if !failures.iter().any(waits) {
            let mut names = first.names.clone();
            match self.first.write(batches.clone(), first).await {
                Ok(()) => written.push(FIRST),
                Err(error) => {
                    // This file counts them too.
                    names.append(&mut refused);
                    let id = FIRST;
                    failures.push(Failure { id, names, error });
                }
            }
        }
        // When nothing is written, the disk is the cause rather than an application.
        let is_outage = written.is_empty() && !failures.iter().all(is_broken);
        let waits = |failure: &Failure| is_outage || waits(failure);
        let awaited = failures.iter().position(waits);
        let is_failing = self.follow(&written, &failures);
        // What tells each share apart, and its events.
        let shares = |names: &[Arc<str>]| {
            let mut shares = Vec::new();
            for batch in batches.iter().map(|batch| &batch.envelope) {
                for share in &batch.shares {
                    if names.contains(&share.application) {
                        let key = (batch.sender, batch.sequence, share.application.clone());
                        shares.push((key, share.event_count() as u64));
                    }
                }
            }
            shares
        };
        let mut ahead = self.ahead.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(awaited) = awaited {
            ahead.extend(shares(&written_names).into_iter().map(|(key, _)| key));
            return Err(failures.swap_remove(awaited).error);
        }
        let ahead = mem::take(&mut *ahead);
        let count = |names: &[Arc<str>]| {
            let shares = shares(names).into_iter();
            let missing = shares.filter(|(key, _)| !ahead.contains(key));
            missing.map(|(_, events)| events).sum::<u64>()
        };
        Ok(LeftOut {
            refused: count(&refused),
            abandoned: failures.iter().map(|failure| count(&failure.names)).sum(),
            losses: !written.contains(&FIRST),
            is_failing,
        })
    }

    fn failing(&self) -> MutexGuard<'_, BTreeMap<u32, Failing>> {
        self.failing.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The others have waited long enough for these ones.
    fn broken(&self, now: Instant) -> Vec<u32> {
        let mut failing = self.failing();
        // One that sends nothing any more loses nothing either. Later, it deserves a new wait.
        failing.retain(|_, failing| now < failing.last + STORAGE_RETRY);
        let long = failing
            .iter()
            .filter(|(_, failing)| now >= failing.since + APPLICATION_RETRY);
        long.map(|(id, _)| *id).collect()
    }

    /// Remembers which applications fail while another one is written. True when there are some.
    fn follow(&self, written: &[u32], failures: &[Failure]) -> bool {
        let now = Instant::now();
        let mut failing = self.failing();
        failing.retain(|id, _| !written.contains(id));
        for Failure { id, .. } in failures {
            if let Some(known) = failing.get_mut(id) {
                known.last = now;
            } else if !written.is_empty() {
                let alone = Failing {
                    since: now,
                    last: now,
                };
                failing.insert(*id, alone);
            }
        }
        // Tried last, the first one joins them: they fail together, and can recover one after the other.
        if failures.iter().any(|failure| failure.id == FIRST) && !failing.contains_key(&FIRST) {
            failing.clear();
        }
        !failing.is_empty()
    }
}

fn path(folder: &Path, id: u32) -> PathBuf {
    folder.join(FOLDER).join(id.to_string())
}

/// The number of the last application, even once it is gone: an old link, or a screen left open, would reach the one
/// that takes it. Without this file, the folders tell enough to start.
fn last_number(folder: &Path) -> u32 {
    let last = fs::read_to_string(folder.join(FOLDER).join(LAST));
    last.ok().and_then(|id| id.parse().ok()).unwrap_or(FIRST)
}

/// The previous number stays until this one is written.
fn keep_last_number(folder: &Path, id: u32) -> io::Result<()> {
    let last = folder.join(FOLDER).join(LAST);
    let draft = last.with_extension("tmp");
    fs::write(&draft, id.to_string())?;
    fs::rename(draft, last)
}

/// The folders of the other applications.
fn numbers(folder: &Path) -> Result<BTreeSet<u32>> {
    if !folder.exists() {
        return Ok(BTreeSet::new());
    }
    let mut numbers = BTreeSet::new();
    for entry in fs::read_dir(folder)? {
        let name = entry?.file_name();
        numbers.extend(name.to_str().and_then(|name| name.parse::<u32>().ok()));
    }
    Ok(numbers)
}

impl BatchStore for Applications {
    fn insert(&self, batches: Group) -> BoxFuture<'_, Result<LeftOut>> {
        self.write(batches).boxed()
    }

    fn last_batch(&self, sender: u64) -> BoxFuture<'_, Result<u64>> {
        self.first.last_batch(sender).boxed()
    }

    fn has_room_for_lines(&self) -> bool {
        self.first.has_room_for_lines()
    }
}

impl Outbox for Applications {
    fn next_alert(
        &self,
        channel: &'static str,
        after: Place,
    ) -> BoxFuture<'_, Result<Option<Message>>> {
        async move {
            let waiting = self.all().into_iter();
            let waiting = waiting.map(async |storage| storage.next_alert(channel, after).await);
            let (read, unread): (Vec<_>, Vec<_>) =
                join_all(waiting).await.into_iter().partition(Result::is_ok);
            let oldest = read.into_iter().flatten().flatten();
            let oldest = oldest.min_by_key(Message::place);
            // An unreadable application does not hold back the messages of the others.
            match unread.into_iter().next() {
                Some(error) if oldest.is_none() => error,
                _ => Ok(oldest),
            }
        }
        .boxed()
    }

    fn alert_sent<'a>(&'a self, message: &'a Message) -> BoxFuture<'a, Result<()>> {
        async move {
            match self.get(message.application) {
                Some(storage) => storage.alert_sent(message.id).await,
                None => Ok(()),
            }
        }
        .boxed()
    }
}
