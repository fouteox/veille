//! The stop asked by Docker, systemd or a terminal.
use std::{io, time::Duration};
use tokio::signal::unix::{Signal, SignalKind, signal};

/// Time left to the last batches. Docker kills the process after 10 s.
pub const DRAIN: Duration = Duration::from_secs(8);
/// Then, time left to the write in progress: a write that ends is not a loss.
pub const LAST_WRITE: Duration = Duration::from_secs(1);

/// Without it, process 1 of a container ignores SIGTERM.
pub struct Requests {
    terminate: Signal,
    interrupt: Signal,
}

impl Requests {
    /// To call before the socket exists: from then on, a stop has something to write.
    pub fn listen() -> io::Result<Self> {
        Ok(Self {
            terminate: signal(SignalKind::terminate())?,
            interrupt: signal(SignalKind::interrupt())?,
        })
    }

    pub async fn next(&mut self) {
        tokio::select! {
            _ = self.terminate.recv() => {}
            _ = self.interrupt.recv() => {}
        }
    }
}
