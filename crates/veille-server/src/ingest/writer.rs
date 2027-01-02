//! The single writer. During an outage, the batches it holds are tried again together, and each one is only
//! abandoned at its own age limit.
use super::{
    BatchStore, Counters, Group, QueuedBatch,
    queue::{Batches, gather},
    senders::Senders,
};
use crate::{
    protocol::{Envelope, Loss, Losses, STORAGE_RETRY},
    shutdown::LAST_WRITE,
};
use std::{mem, sync::Arc, time::Duration};
use tokio::{
    sync::watch,
    time::{Instant, sleep, timeout},
};
use tokio_util::sync::CancellationToken;
use tracing::error;

const FIRST_WAIT: Duration = Duration::from_millis(250);
const LONGEST_WAIT: Duration = Duration::from_secs(5);
/// How long losses wait for events to be written with.
const LOSS_WAIT: Duration = Duration::from_secs(5);

fn event_count(batches: &[Arc<QueuedBatch>]) -> u64 {
    let counts = batches.iter().map(|batch| batch.envelope.event_count());
    counts.sum::<usize>() as u64
}

/// `instance`: identity of this start, for the losses counted here. Once `given_up`, stops and gives the number of
/// events that nobody else will count. A write still blocked after its last second counts among them.
pub async fn write_batches(
    mut waiting: Batches,
    store: Arc<dyn BatchStore>,
    counters: watch::Sender<Counters>,
    senders: Arc<Senders>,
    instance: u64,
    given_up: CancellationToken,
) -> u64 {
    let mut held = Group::new();
    let mut abandoned = Abandoned {
        counters,
        senders,
        instance,
        times: 0,
        unreported: Group::new(),
    };
    tokio::select! {
        () = write(&mut waiting, &mut held, &mut abandoned, &*store, &given_up) => {}
        () = async {
            given_up.cancelled().await;
            sleep(LAST_WRITE).await;
        } => {}
    }
    held.append(&mut abandoned.unreported);
    while let Ok(batch) = waiting.try_recv() {
        held.push(Arc::new(batch));
    }
    let envelopes = held.iter().map(|batch| &batch.envelope);
    // A relay sends again what is not settled.
    let gone = envelopes.filter(|envelope| {
        let settled = abandoned.senders.stored(envelope.sender);
        settled.is_none_or(|last| envelope.sequence <= last)
    });
    let lost = gone.flat_map(|envelope| {
        let losses = envelope.losses.iter().map(|(_, events)| *events);
        losses.chain([envelope.event_count() as u64])
    });
    lost.fold(0, u64::saturating_add)
}

/// `held`: the batches out of the queue that are neither written nor abandoned. Once `given_up`, only the write in
/// progress goes on: SQLite would end it anyway.
async fn write(
    waiting: &mut Batches,
    held: &mut Group,
    abandoned: &mut Abandoned,
    store: &dyn BatchStore,
    given_up: &CancellationToken,
) {
    let mut wait = FIRST_WAIT;
    let mut failures = 0_u64;
    loop {
        if held.is_empty() {
            // Without new events, only an attempt tells that an application no longer fails.
            let is_urgent =
                !abandoned.unreported.is_empty() || abandoned.counters.borrow().is_failing;
            let next = receive(waiting, held, is_urgent);
            let Some(Some(())) = given_up.run_until_cancelled(next).await else {
                return;
            };
        }
        let before = event_count(held);
        abandoned.keep_young(held, Instant::now());
        if before > 0 && event_count(held) == 0 {
            // An attempt for the losses alone would delay the next batches, which are as old.
            abandoned.keep_losses(held);
            continue;
        }
        held.append(&mut abandoned.unreported);
        match store.insert(held.clone()).await {
            Ok(left_out) => {
                (failures, wait) = (0, FIRST_WAIT);
                let stored = event_count(held) - left_out.refused - left_out.abandoned;
                abandoned.counters.send_modify(|totals| {
                    totals.stored += stored;
                    totals.failed += left_out.refused;
                    totals.is_failing = left_out.is_failing;
                });
                if left_out.losses {
                    abandoned.keep_losses(held);
                } else {
                    settle(&abandoned.senders, held);
                    held.clear();
                }
                if left_out.abandoned > 0 {
                    abandoned.report(left_out.abandoned);
                }
            }
            Err(error) => {
                let fails = |totals: &mut Counters| !mem::replace(&mut totals.is_failing, true);
                abandoned.counters.send_if_modified(fails);
                failures += 1;
                if failures.is_power_of_two() {
                    error!(failures, "events not written: {error:#}");
                }
                abandoned.keep_young(held, Instant::now() + wait);
                if event_count(held) == 0 {
                    // Losses alone only get one attempt. They leave again with the rest of the queue.
                    abandoned.keep_losses(held);
                    continue;
                }
                if given_up.run_until_cancelled(sleep(wait)).await.is_none() {
                    return;
                }
                wait = (wait * 2).min(LONGEST_WAIT);
            }
        }
    }
}

/// Holds the next batches. None when something else has waited long enough. Gives nothing when the queue is closed.
async fn receive(waiting: &mut Batches, held: &mut Group, is_urgent: bool) -> Option<()> {
    let first = if is_urgent {
        match timeout(LOSS_WAIT, waiting.recv()).await {
            Ok(first) => first?,
            Err(_) => return Some(()),
        }
    } else {
        waiting.recv().await?
    };
    gather(first, held, waiting).await;
    Some(())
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
    /// count them as lost.
    fn keep_young(&mut self, batches: &mut Group, at: Instant) {
        let is_late = |batch: &mut Arc<QueuedBatch>| batch.is_late(STORAGE_RETRY, at);
        let mut late = batches.extract_if(.., is_late).collect::<Group>();
        if !late.is_empty() {
            let lost = event_count(&late);
            self.keep_losses(&mut late);
            self.report(lost);
        }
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
    fn keep_losses(&mut self, batches: &mut Group) {
        settle(&self.senders, batches);
        for batch in batches.drain(..) {
            let Envelope {
                sender,
                sequence,
                losses,
                ..
            } = &batch.envelope;
            if !losses.is_empty() {
                let losses = losses_only(*sender, *sequence, losses.clone());
                self.unreported.push(losses);
            }
        }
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

    async fn wait_for_write(store: &FragileStore) {
        while *store.attempts.lock().unwrap() == 0 {
            sleep(Duration::from_millis(1)).await;
        }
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
    async fn a_writer_that_gives_up_counts_what_no_relay_will_send_again() {
        let store = FragileStore::new(1000);
        let (intake, writer) = Intake::with_writer(store, INSTANCE);
        let writer = tokio::spawn(writer);
        intake.recognize(3).await.unwrap();
        // Abandoned after four minutes: the relay has forgotten it, with its two events.
        intake.admit(numbered(41, vec![(Loss::Agent, 7)])).unwrap();
        wait(&intake, |totals| totals.failed == 2).await;
        // The relay still holds this one, but the events of this machine are nowhere else.
        intake
            .admit(numbered(42, vec![(Loss::Agent, 100)]))
            .unwrap();
        let ours = Envelope {
            sender: 9,
            losses: vec![(Loss::Agent, 20)],
            ..envelope(vec![sample_event(200, 1); 3])
        };
        assert!(intake.accept(ours).is_ok());
        sleep(Duration::from_secs(8)).await;
        intake.give_up();
        assert_eq!(writer.await.unwrap(), 2 + 7 + 3 + 20);
    }

    #[tokio::test(start_paused = true)]
    async fn a_writer_that_gives_up_counts_the_batches_that_it_was_gathering() {
        let (intake, writer) = Intake::with_writer(FragileStore::new(0), INSTANCE);
        let writer = tokio::spawn(writer);
        assert!(intake.accept(numbered(1, vec![(Loss::Agent, 7)])).is_ok());
        // Out of the queue, it waits for others.
        sleep(Duration::from_millis(500)).await;
        intake.give_up();
        assert_eq!(writer.await.unwrap(), 2 + 7);
    }

    #[tokio::test(start_paused = true)]
    async fn a_write_that_ends_just_after_the_limit_is_not_a_loss() {
        for (left, lost) in [(500, 0), (1500, 2)] {
            let store = FragileStore::slow(Duration::from_secs(5));
            let (intake, writer) = Intake::with_writer(store.clone(), INSTANCE);
            let writer = tokio::spawn(writer);
            assert!(intake.accept(numbered(1, vec![])).is_ok());
            wait_for_write(&store).await;
            sleep(Duration::from_millis(5000 - left)).await;
            let began = Instant::now();
            // Behind the write in progress, this one has no time left.
            assert!(intake.accept(numbered(2, vec![])).is_ok());
            intake.give_up();
            assert_eq!(writer.await.unwrap(), lost + 2, "{left} ms");
            assert!(began.elapsed() <= LAST_WRITE + Duration::from_millis(1));
            let written = store.written.lock().unwrap().len();
            assert_eq!(written == 1, lost == 0);
        }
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
