//! Where each relay stands. The batch numbers arrive in order, so one integer is enough to recognize a batch
//! that was already received.
use std::{
    collections::HashMap,
    sync::{Mutex, MutexGuard, PoisonError},
};

const MAX_SENDERS: usize = 1024;

struct Progress {
    admitted: u64,
    /// Stored, or counted as lost: the relay no longer has to keep it.
    settled: u64,
    /// Order of the last visit, to forget the oldest ones.
    used: u64,
}

#[derive(Default)]
struct Table {
    senders: HashMap<u64, Progress>,
    clock: u64,
}

#[derive(Default)]
pub struct Senders(Mutex<Table>);

impl Senders {
    fn table(&self) -> MutexGuard<'_, Table> {
        // Nothing under this lock can panic halfway.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn admitted(&self, sender: u64) -> Option<u64> {
        let mut table = self.table();
        table.clock += 1;
        let clock = table.clock;
        table.senders.get_mut(&sender).map(|progress| {
            progress.used = clock;
            progress.admitted
        })
    }

    pub fn stored(&self, sender: u64) -> Option<u64> {
        Some(self.table().senders.get(&sender)?.settled)
    }

    /// False without any room left: every known sender waits for a write.
    pub fn register(&self, sender: u64, stored: u64) -> bool {
        let mut table = self.table();
        if table.senders.contains_key(&sender) {
            return true;
        }
        if table.senders.len() >= MAX_SENDERS {
            let idle = table
                .senders
                .iter()
                .filter(|(_, p)| p.settled == p.admitted);
            let Some(oldest) = idle.min_by_key(|(_, p)| p.used).map(|(id, _)| *id) else {
                return false;
            };
            table.senders.remove(&oldest);
        }
        table.clock += 1;
        let progress = Progress {
            admitted: stored,
            settled: stored,
            used: table.clock,
        };
        table.senders.insert(sender, progress);
        true
    }

    pub fn admit(&self, sender: u64, sequence: u64) {
        if let Some(progress) = self.table().senders.get_mut(&sender) {
            progress.admitted = sequence;
        }
    }

    pub fn settle(&self, sender: u64, sequence: u64) {
        if let Some(progress) = self.table().senders.get_mut(&sender) {
            progress.settled = progress.settled.max(sequence);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_oldest_idle_sender_is_forgotten_first() {
        let senders = Senders::default();
        let last = MAX_SENDERS as u64 + 1;
        for id in 1..last {
            assert!(senders.register(id, 0));
        }
        senders.admit(1, 1); // waits for a write
        assert!(senders.register(last, 0));
        assert_eq!(senders.stored(2), None);
        // Used in the other order: the last one becomes the oldest.
        for id in (3..=last).rev() {
            assert_eq!(senders.admitted(id), Some(0));
        }
        assert!(senders.register(5000, 7));
        assert_eq!(
            (senders.stored(last), senders.stored(5000)),
            (None, Some(7))
        );
        assert!((3..last).chain([1]).all(|id| senders.stored(id).is_some()));
        // A second registration never goes back.
        senders.admit(5000, 9);
        assert!(senders.register(5000, 7));
        assert_eq!(senders.admitted(5000), Some(9));
        for id in (3..last).chain([5000]) {
            senders.admit(id, 10);
        }
        assert!(!senders.register(6000, 0));
    }
}
