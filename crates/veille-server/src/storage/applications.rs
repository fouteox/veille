//! The applications that this Veille follows. Each one has a folder of its own, with the same files: nothing that
//! reads or computes ever meets the events of another one.
//!
//! The first one is in the data folder itself, where it was when Veille only followed one. It keeps the events of the
//! applications that give no name, and the first name it hears becomes its own. Its files also hold what does not
//! belong to any application: the losses, and where each relay stands.
use super::{Storage, issues, writer::Part};
use crate::{
    alerts::{Message, Outbox, Place},
    ingest::{BatchStore, Group},
    protocol::Share,
};
use anyhow::{Context, Result};
use futures_util::{
    FutureExt,
    future::{BoxFuture, join_all, try_join_all},
};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Once, PoisonError, RwLock},
};
use tokio::{sync::Semaphore, task::spawn_blocking};
use tracing::error;

const FOLDER: &str = "applications";
pub const FIRST: u32 = 1;
/// Any account of the machine can send a new name, and each one takes some memory and some files.
const MAX_APPLICATIONS: usize = 50;
/// Reads at the same time, all applications together. A read that its client gave up keeps its place until its end.
const READERS: usize = 2;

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

pub struct Applications {
    folder: PathBuf,
    retention_days: u64,
    readers: Arc<Semaphore>,
    first: Arc<Storage>,
    /// By number, which is the name of their folder.
    others: RwLock<BTreeMap<u32, Arc<Storage>>>,
    /// Said once: the dashboard counts what is refused.
    refusal: Once,
}

impl Applications {
    pub fn open(folder: PathBuf, retention_days: u64) -> Result<Self> {
        let readers = Arc::new(Semaphore::new(READERS));
        let first = Storage::open(FIRST, folder.clone(), retention_days, readers.clone())?;
        let mut others = BTreeMap::new();
        for id in numbers(&folder.join(FOLDER))? {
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

    /// Where to store the events of this application, seen for the first time or not. Nowhere beyond the limit.
    /// Only the writer calls it, so two calls never create the same one.
    async fn place(&self, name: &Arc<str>) -> Result<Option<Arc<Storage>>> {
        if name.is_empty() {
            return Ok(Some(self.first.clone()));
        }
        let known = self.all();
        if let Some(storage) = known.iter().find(|storage| storage.name() == *name) {
            return Ok(Some(storage.clone()));
        }
        if self.first.name().is_empty() {
            self.first.rename(name.clone()).await?;
            return Ok(Some(self.first.clone()));
        }
        if known.len() >= MAX_APPLICATIONS {
            return Ok(None);
        }
        let last = known.iter().map(|storage| storage.id).max();
        let id = last.unwrap_or(FIRST) + 1;
        let (path, days, readers) = (
            path(&self.folder, id),
            self.retention_days,
            self.readers.clone(),
        );
        let storage = spawn_blocking(move || Storage::open(id, path, days, readers)).await??;
        storage.rename(name.clone()).await?;
        let storage = Arc::new(storage);
        let mut others = self.others.write().unwrap_or_else(PoisonError::into_inner);
        others.insert(id, storage.clone());
        Ok(Some(storage))
    }

    /// Gives the number of events that come from an application beyond the limit.
    async fn write(&self, batches: Group) -> Result<u64> {
        let mut names = Vec::new();
        for share in batches.iter().flat_map(|batch| &batch.envelope.shares) {
            if !names.contains(&share.application) {
                names.push(share.application.clone());
            }
        }
        let mut first = Part::default();
        let mut others = BTreeMap::<u32, (Arc<Storage>, Part)>::new();
        for name in names {
            match self.place(&name).await? {
                Some(storage) if storage.id == FIRST => first.names.push(name),
                Some(storage) => {
                    let (_, part) = others
                        .entry(storage.id)
                        .or_insert_with(|| (storage, Part::default()));
                    part.names.push(name);
                }
                None => {
                    self.refusal.call_once(|| {
                        error!(
                            "events refused: Veille already follows {MAX_APPLICATIONS} applications"
                        );
                    });
                    first.refused.push(name);
                }
            }
        }
        let others = others.into_values();
        try_join_all(
            others.map(async |(storage, part)| storage.write(batches.clone(), part).await),
        )
        .await?;
        // The last one: a relay forgets a batch once this file knows it.
        first.is_first = true;
        let shares = batches.iter().flat_map(|batch| &batch.envelope.shares);
        let refused = shares.filter(|share| first.refused.contains(&share.application));
        let refused = refused.map(Share::event_count).sum::<usize>() as u64;
        self.first.write(batches.clone(), first).await?;
        Ok(refused)
    }
}

fn path(folder: &Path, id: u32) -> PathBuf {
    folder.join(FOLDER).join(id.to_string())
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
    fn insert(&self, batches: Group) -> BoxFuture<'_, Result<u64>> {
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
