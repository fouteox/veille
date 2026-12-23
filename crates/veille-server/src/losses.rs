//! The lost events, counted by reason until the next batch.
use crate::protocol::{Loss, Losses};
use std::{cell::RefCell, collections::HashMap};
use tracing::warn;

#[derive(Default)]
pub struct LossCounter {
    waiting: RefCell<Losses>,
    /// Total by reason, for the log.
    totals: RefCell<HashMap<Loss, u64>>,
}

impl LossCounter {
    pub fn lose(&self, loss: Loss, events: u64) {
        if events == 0 {
            return;
        }
        self.put_back(vec![(loss, events)]);
        let mut totals = self.totals.borrow_mut();
        let total = totals.entry(loss).or_default();
        let before = *total;
        *total = before.saturating_add(events);
        // One line each time the total doubles, not at each loss.
        if before.checked_ilog2() != total.checked_ilog2() {
            warn!(total = *total, reason = loss.name(), "events lost");
        }
    }

    pub fn is_empty(&self) -> bool {
        self.waiting.borrow().is_empty()
    }

    pub fn take(&self) -> Losses {
        self.waiting.take()
    }

    /// A batch did not leave: its losses wait for the next one, and are not logged twice.
    pub fn put_back(&self, losses: Losses) {
        let mut waiting = self.waiting.borrow_mut();
        for (loss, events) in losses {
            match waiting.iter_mut().find(|(known, _)| *known == loss) {
                Some((_, total)) => *total = total.saturating_add(events),
                None => waiting.push((loss, events)),
            }
        }
    }
}
