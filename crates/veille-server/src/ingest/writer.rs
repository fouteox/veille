//! The single writer. During an outage, the batches it holds are tried again together, and each one is only
//! abandoned at its own age limit.
use super::{
    BatchStore, Counters, Group, QueuedBatch,
    queue::{Batches, complete},
    senders::Senders,
};
use crate::protocol::{Envelope, Loss, Losses, STORAGE_RETRY};
use std::{mem, sync::Arc, time::Duration};
use tokio::{
    sync::watch,
    time::{Instant, sleep, timeout},
};
use tracing::error;

const FIRST_WAIT: Duration = Duration::from_millis(250);
const LONGEST_WAIT: Duration = Duration::from_secs(5);
/// How long losses wait for events to be written with.
const LOSS_WAIT: Duration = Duration::from_secs(5);

fn event_count(batches: &[Arc<QueuedBatch>]) -> u64 {
    let counts = batches.iter().map(|batch| batch.envelope.event_count());
    counts.sum::<usize>() as u64
}

/// `instance`: identity of this start, for the losses counted here.
pub async fn write_batches(
    mut waiting: Batches,
    store: Arc<dyn BatchStore>,
    counters: watch::Sender<Counters>,
    senders: Arc<Senders>,
    instance: u64,
) {
    let mut abandoned = Abandoned {
        counters,
        senders,
        instance,
        times: 0,
        unreported: Group::new(),
    };
    let mut to_retry = Group::new();
    let mut wait = FIRST_WAIT;
    let mut failures = 0_u64;
    loop {
        let batches = match mem::take(&mut to_retry) {
            batches if !batches.is_empty() => batches,
            _ => match receive(&mut waiting, !abandoned.unreported.is_empty()).await {
                Some(batches) => batches,
                None => return,
            },
        };
        let before = event_count(&batches);
        let mut batches = abandoned.keep_young(batches, Instant::now());
        if before > 0 && event_count(&batches) == 0 {
            // An attempt for the losses alone would delay the next batches, which are as old.
            abandoned.keep_losses(&batches);
            continue;
        }
        batches.append(&mut abandoned.unreported);
        match store.insert(batches.clone()).await {
            Ok(refused) => {
                (failures, wait) = (0, FIRST_WAIT);
                settle(&abandoned.senders, &batches);
                let stored = event_count(&batches) - refused;
                abandoned.counters.send_modify(|totals| {
                    totals.stored += stored;
                    totals.failed += refused;
                    totals.is_failing = false;
                });
            }
            Err(error) => {
                let fails = |totals: &mut Counters| !mem::replace(&mut totals.is_failing, true);
                abandoned.counters.send_if_modified(fails);
                failures += 1;
                if failures.is_power_of_two() {
                    error!(failures, "events not written: {error:#}");
                }
                let batches = abandoned.keep_young(batches, Instant::now() + wait);
                if event_count(&batches) == 0 {
                    // Losses alone only get one attempt. They leave again with the rest of the queue.
                    abandoned.keep_losses(&batches);
                    continue;
                }
                to_retry = batches;
                sleep(wait).await;
                wait = (wait * 2).min(LONGEST_WAIT);
            }
        }
    }
}

/// The next batches. Empty when losses have waited long enough, nothing when the queue is closed.
async fn receive(waiting: &mut Batches, losses: bool) -> Option<Group> {
    let first = if losses {
        match timeout(LOSS_WAIT, waiting.recv()).await {
            Ok(first) => first?,
            Err(_) => return Some(Group::new()),
        }
    } else {
        waiting.recv().await?
    };
    let batches = complete(first, waiting).await;
    Some(batches.into_iter().map(Arc::new).collect())
}

/// Tells the relays that these batches, and all those before, are settled: stored or lost.
fn settle(senders: &Senders, batches: &[Arc<QueuedBatch>]) {
    for batch in batches {
        senders.settle(batch.envelope.sender, batch.envelope.sequence);
    }
}

fn losses_only(sender: u64, sequence: u64, losses: Losses) -> Arc<QueuedBatch> {
    Arc::new(QueuedBatch::new(Envelope {
        sender,
        sequence,
        losses,
        ..Envelope::default()
    }))
}

/// What Veille gives up writing. Its losses are written as soon as the storage answers, even without new events.
struct Abandoned {
    counters: watch::Sender<Counters>,
    senders: Arc<Senders>,
    instance: u64,
    times: u64,
    unreported: Group,
}

impl Abandoned {
    /// Abandons the batches that will have passed their age limit at this instant, because the relay will soon
    /// count them as lost. Gives the others back. Losses alone have no age.
    fn keep_young(&mut self, batches: Group, at: Instant) -> Group {
        let (late, young) = batches.into_iter().partition::<Group, _>(|batch| {
            batch.envelope.event_count() > 0 && at >= batch.arrived + STORAGE_RETRY
        });
        if !late.is_empty() {
            self.keep_losses(&late);
            self.report(event_count(&late));
        }
        young
    }

    /// A single line for each outage, replaced as long as it is not written.
    fn report(&mut self, mut lost: u64) {
        self.counters.send_modify(|totals| totals.failed += lost);
        self.times += 1;
        if self.times.is_power_of_two() {
            let total = self.counters.borrow().failed;
            error!(total, "events abandoned, the storage refused them too long");
        }
        let mut sequence = self.times;
        let ours = |batch: &Arc<QueuedBatch>| batch.envelope.sender == self.instance;
        if let Some(known) = self.unreported.iter().position(ours) {
            let known = self.unreported.swap_remove(known);
            sequence = known.envelope.sequence;
            lost += known.envelope.losses.iter().map(|(_, n)| n).sum::<u64>();
        }
        let losses = vec![(Loss::Storage, lost)];
        let report = losses_only(self.instance, sequence, losses);
        self.unreported.push(report);
    }

    /// The relays can forget these batches: their losses are now kept here. Under their first identity, they
    /// replace those that an attempt may have written without telling.
    fn keep_losses(&mut self, batches: &[Arc<QueuedBatch>]) {
        settle(&self.senders, batches);
        let envelopes = batches.iter().map(|batch| &batch.envelope);
        let reported = envelopes.filter(|envelope| !envelope.losses.is_empty());
        self.unreported.extend(reported.map(|envelope| {
            losses_only(envelope.sender, envelope.sequence, envelope.losses.clone())
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        ingest::{
            Admission, Intake,
            testing::{FragileStore, INSTANCE, envelope, numbered, start},
        },
        protocol::{MAX_EVENTS, REPLAY, testing::sample_event},
    };

    async fn wait(intake: &Intake, ready: impl Fn(&Counters) -> bool) {
        let mut counters = intake.counters.subscribe();
        let ready = counters.wait_for(ready);
        timeout(Duration::from_secs(600), ready)
            .await
            .unwrap()
            .unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn an_unknown_sender_learns_what_is_already_stored() {
        let store = FragileStore::new(0);
        let intake = start(&store);
        assert_eq!(
            intake.admit(numbered(41, vec![])),
            Ok(Admission::UnknownSender)
        );
        intake.recognize(3).await.unwrap();
        assert_eq!(intake.stored(3), Some(40));
        // Batch 40 is already stored, batch 41 leaves only once.
        for sequence in [40, 41, 41] {
            let admitted = intake.admit(numbered(sequence, vec![]));
            assert_eq!(admitted, Ok(Admission::Admitted));
        }
        assert_eq!(intake.stored(3), Some(40));
        wait(&intake, |totals| totals.stored == 2).await;
        assert_eq!(intake.counters.borrow().accepted, 2);
        assert_eq!(intake.stored(3), Some(41));
        assert_eq!(*store.written.lock().unwrap(), [(3, 41, vec![], 2)]);
    }

    #[tokio::test(start_paused = true)]
    async fn an_outage_retries_the_same_batches_then_continues() {
        let store = FragileStore::new(5);
        let intake = start(&store);
        intake.recognize(3).await.unwrap();
        intake.admit(numbered(41, vec![(Loss::Agent, 7)])).unwrap();
        wait(&intake, |totals| totals.stored == 2).await;
        assert_eq!(*store.attempts.lock().unwrap(), 6);
        let totals = *intake.counters.borrow();
        assert_eq!((totals.failed, totals.lost), (0, 7));
        let written = [(3, 41, vec![(Loss::Agent, 7)], 2)];
        assert_eq!(*store.written.lock().unwrap(), written);
    }

    #[tokio::test(start_paused = true)]
    async fn an_abandoned_write_is_reported_without_new_traffic() {
        let store = FragileStore::new(1000);
        let intake = start(&store);
        intake.recognize(3).await.unwrap();
        let began = Instant::now();
        intake.admit(numbered(41, vec![(Loss::Agent, 7)])).unwrap();
        // Told from the first attempt.
        wait(&intake, |totals| totals.is_failing).await;
        assert_eq!(*store.attempts.lock().unwrap(), 1);
        wait(&intake, |totals| totals.failed == 2).await;
        let waited = began.elapsed().as_secs();
        assert!((230..=240).contains(&waited), "{waited}");
        assert!(intake.counters.borrow().is_failing);
        // The relay can forget this batch, the server carries its loss.
        assert_eq!(intake.stored(3), Some(41));
        *store.failures.lock().unwrap() = 0;
        sleep(Duration::from_secs(20)).await;
        let expected = [
            (3, 41, vec![(Loss::Agent, 7)], 0),
            (INSTANCE, 1, vec![(Loss::Storage, 2)], 0),
        ];
        assert_eq!(*store.written.lock().unwrap(), expected);
        assert_eq!(intake.counters.borrow().stored, 0);
        assert!(!intake.counters.borrow().is_failing);
    }

    #[tokio::test(start_paused = true)]
    async fn old_losses_do_not_shorten_the_retries_of_new_events() {
        let store = FragileStore::new(1000);
        let intake = start(&store);
        intake.recognize(3).await.unwrap();
        intake.admit(numbered(41, vec![(Loss::Agent, 7)])).unwrap();
        wait(&intake, |totals| totals.failed == 2).await;
        // The outage goes on, and the losses of batch 41 have passed their limit.
        intake.admit(numbered(42, vec![])).unwrap();
        sleep(Duration::from_secs(60)).await;
        *store.failures.lock().unwrap() = 0;
        wait(&intake, |totals| totals.stored == 2).await;
        assert_eq!(intake.counters.borrow().failed, 2);
        assert_eq!(store.written.lock().unwrap().len(), 3);
    }

    #[tokio::test(start_paused = true)]
    async fn a_frozen_database_never_makes_both_sides_count_the_same_loss() {
        const LAST: u64 = 140;
        for outage in [100, 235, 260, 320, 700] {
            let began = Instant::now();
            let store = FragileStore::frozen(Duration::from_secs(outage));
            let intake = start(&store);
            intake.recognize(3).await.unwrap();
            for sequence in 41..=LAST {
                let batch = Envelope {
                    sequence,
                    ..envelope(vec![sample_event(200, 1); MAX_EVENTS])
                };
                intake.admit(batch).unwrap();
                sleep(Duration::from_millis(100)).await;
            }
            // The relay forgets a batch, and counts it as lost, at this age.
            for sequence in 41..=LAST {
                let admitted = began + Duration::from_millis((sequence - 41) * 100);
                tokio::time::sleep_until(admitted + REPLAY).await;
                let settled = intake.stored(3).unwrap();
                assert!(settled >= sequence, "{outage} s, {sequence}: {settled}");
            }
            let totals = *intake.counters.borrow();
            assert_eq!(totals.stored + totals.failed, totals.accepted);
            let written = store.written.lock().unwrap();
            let events = written
                .iter()
                .map(|(_, _, _, events)| *events)
                .sum::<usize>();
            assert_eq!(totals.stored, events as u64);
            // An outage shorter than the limit of the server loses nothing.
            assert!(totals.failed == 0 || outage > 230, "{outage} s");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn an_outage_a_little_too_long_only_loses_its_first_seconds() {
        let store = FragileStore::frozen(Duration::from_secs(245));
        let intake = start(&store);
        intake.recognize(3).await.unwrap();
        for sequence in 41..=300 {
            intake.admit(numbered(sequence, vec![])).unwrap();
            sleep(Duration::from_secs(1)).await;
        }
        wait(&intake, |totals| {
            totals.stored + totals.failed == totals.accepted
        })
        .await;
        let totals = *intake.counters.borrow();
        // Two events each second beyond four minutes, with a slow attempt and its wait.
        assert!((1..=50).contains(&totals.failed), "{}", totals.failed);
        let written = store.written.lock().unwrap();
        let events = written
            .iter()
            .map(|(_, _, _, events)| *events)
            .sum::<usize>();
        assert_eq!(events as u64, totals.stored);
        let losses = written.iter().flat_map(|(_, _, losses, _)| losses);
        assert_eq!(losses.map(|(_, n)| n).sum::<u64>(), totals.failed);
    }
}
