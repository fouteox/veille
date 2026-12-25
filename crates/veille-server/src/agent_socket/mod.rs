//! The Unix socket where the agents of this machine hand over their events.
mod clients;
mod files;
mod reader;

pub use files::{AgentSocket, check, listen, lock};

use crate::protocol::{Loss, Push};
use reader::Reader;
use std::{
    fs::File,
    io::{self, Write},
    sync::Arc,
    time::Duration,
};
use tokio::{
    net::UnixListener,
    sync::{mpsc, watch},
};

/// Frames that wait to join a batch. Beyond, the streams are no longer read.
const FRAMES: usize = 256;
/// How often the losses noted by the agents are read.
const AGENT_LOSSES: Duration = Duration::from_secs(2);

/// A frame of an application.
struct RawFrame {
    /// The name that the stream gave before, empty without any.
    application: Arc<str>,
    /// Without its prefix, not checked yet. Empty, it stands for a stream that can no longer be read.
    data: Vec<u8>,
}

/// Events gathered before they move on.
pub trait Gather: Default {
    fn push(&mut self, application: &Arc<str>, frame: &[u8]) -> Push;
    fn is_empty(&self) -> bool;
}

/// What comes next: the queue of the server, or the outbox of the relay.
pub trait Sink<B> {
    fn offer(&self, batch: B);
    fn lose(&self, loss: Loss, events: u64);
    /// At a regular interval, then once every stream is closed: the losses that no batch took can leave alone.
    fn flush(&self) {}
}

/// The losses of a stop, told at the next start.
pub struct Leftovers(File);

impl Leftovers {
    /// Counts events as an agent does.
    pub fn leave(&self, events: u64) -> io::Result<()> {
        let events = u32::try_from(events).unwrap_or(u32::MAX);
        (&self.0).write_all(&events.to_be_bytes())
    }
}

impl AgentSocket {
    pub fn leftovers(&self) -> io::Result<Leftovers> {
        self.losses.try_clone().map(Leftovers)
    }

    /// Reads the agents until the sender of `stopped` disappears, then all they had already handed to the kernel.
    pub async fn read<B: Gather>(
        self,
        sink: &impl Sink<B>,
        stopped: watch::Receiver<()>,
    ) -> io::Result<()> {
        let listener = UnixListener::from_std(self.listener)?;
        let (sender, frames) = mpsc::channel(FRAMES);
        tokio::spawn(clients::accept(listener, sender, stopped));
        let mut reader = Reader::new(frames);
        let batches = async {
            while let Some(batch) = reader.next(sink).await {
                sink.offer(batch);
            }
            sink.flush();
        };
        let losses = async {
            loop {
                // Busy or unreadable: the next round takes them.
                let events = files::take_losses(&self.losses).unwrap_or(0);
                sink.lose(Loss::Agent, events);
                sink.flush();
                tokio::time::sleep(AGENT_LOSSES).await;
            }
        };
        tokio::select! {
            () = batches => Ok(()),
            () = losses => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::Batch;
    use std::{cell::RefCell, mem, os::unix::net::UnixStream};
    use tokio::time::timeout;

    /// The losses that wait, and those that left. The first invalid frame stops the reading.
    struct Losses {
        waiting: RefCell<u64>,
        gone: RefCell<u64>,
        stop: RefCell<Option<watch::Sender<()>>>,
    }

    impl Sink<Batch> for Losses {
        fn offer(&self, _: Batch) {
            panic!("nothing valid is sent")
        }
        fn lose(&self, _: Loss, events: u64) {
            *self.waiting.borrow_mut() += events;
            if events > 0 {
                self.stop.take();
            }
        }
        fn flush(&self) {
            *self.gone.borrow_mut() += mem::take(&mut *self.waiting.borrow_mut());
        }
    }

    #[tokio::test]
    async fn the_last_losses_leave_before_the_stop() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("events.sock");
        let socket = listen(&path).unwrap();
        let mut agent = UnixStream::connect(&path).unwrap();
        // An empty array is not an event.
        agent.write_all(&[0, 1, 0x90]).unwrap();
        drop(agent);
        let (stop, stopped) = watch::channel(());
        let losses = Losses {
            waiting: RefCell::default(),
            gone: RefCell::default(),
            stop: RefCell::new(Some(stop)),
        };
        let read = timeout(Duration::from_secs(10), socket.read(&losses, stopped));
        read.await.unwrap().unwrap();
        assert_eq!(losses.gone.take(), 1);
    }
}
