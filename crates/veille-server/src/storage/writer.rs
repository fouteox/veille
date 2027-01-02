//! Writes the admitted batches in the file of the day.
use super::{
    details::Block,
    files::{Files, damaged},
    log,
    minutes::{INSERT_LABEL, Minutes, is_counted, name_key},
    stack::location,
};
use crate::{
    clock::DAY,
    ingest::QueuedBatch,
    protocol::{Envelope, Event, Kind, Loss, Schedule, Share},
};
use anyhow::Result;
use rusqlite::{CachedStatement, Connection, MAIN_DB, OptionalExtension, Transaction, params};
use std::{
    collections::{HashMap, hash_map::Entry},
    hash::{DefaultHasher, Hash, Hasher},
    sync::Arc,
};

/// What the files of an application keep of the batches.
#[derive(Default)]
pub struct Part {
    /// The names of this application.
    pub names: Vec<Arc<str>>,
    /// Whether it also keeps the losses, and the progress of the relays.
    pub is_first: bool,
    /// Those that no file keeps: their events are lost.
    pub refused: Vec<Arc<str>>,
}

/// The last batch of each relay in a file.
type Senders = HashMap<i64, i64>;

/// The error that Laravel makes from the last words of PHP.
const FATAL_ERROR: &str = "Symfony\\Component\\ErrorHandler\\Error\\FatalError";

const EXHAUSTED: [&str; 2] = ["Allowed memory size", "Maximum execution time"];

/// The file of the day, kept open.
pub struct Writer {
    /// With what the day before knows: a batch is sometimes tried again after midnight.
    today: Option<(u64, Connection, Senders)>,
    /// It stays open: the first one to open a file creates two small files next to it, even to read it. On a full
    /// disk, no screen would work any more.
    durable: Connection,
}

impl Writer {
    pub fn open(files: &Files, now: u64) -> Result<Self> {
        let durable = files.write_durable()?;
        let day = now / DAY;
        Ok(Self {
            today: Some(open_day(files, &durable, day)?),
            durable,
        })
    }

    /// Everything or nothing, in the file of the day.
    pub fn insert(
        &mut self,
        files: &Files,
        now: u64,
        batches: &[Arc<QueuedBatch>],
        part: &Part,
    ) -> Result<()> {
        let day = now / DAY;
        files.repair_today(day)?;
        files.ensure_room(now)?;
        // Removed or set aside, an open file would still accept writes that nobody could read.
        let open = self.today.take();
        // A file whose rights were wrong stays read-only for this connection, even once they are repaired.
        let usable = |(known, db, _): &(u64, Connection, Senders)| {
            *known == day && files.has(day) && db.is_readonly(MAIN_DB) == Ok(false)
        };
        let today = match open.filter(usable) {
            Some(today) => today,
            None => open_day(files, &self.durable, day)?,
        };
        let (_, db, before) = self.today.insert(today);
        let written = save(db, before, now, batches, part);
        if written.as_ref().is_err_and(damaged) {
            files.set_aside(day)?;
        }
        written
    }
}

fn open_day(files: &Files, durable: &Connection, day: u64) -> Result<(u64, Connection, Senders)> {
    // The table that a relay reads before its first write. Unreadable, it would refuse them all.
    let known = || last_sequence(&files.write_day(day)?, 0);
    if files.has(day) && known().as_ref().is_err_and(damaged) {
        files.set_aside(day)?;
    }
    if !files.has(day) {
        // A new file starts its numbers again: the last entry examined in the old one would hide its errors.
        let forgotten = durable.execute("DELETE FROM tracked WHERE day = ?1", [day]);
        // Damaged, it takes its issues away, but neither the events nor the other applications.
        if let Err(error) = forgotten.map_err(anyhow::Error::from)
            && !damaged(&error)
        {
            return Err(error);
        }
    }
    // Absent or unreadable, the day before stops nothing.
    let before = day.checked_sub(1).and_then(|day| senders(files, day).ok());
    Ok((day, files.write_day(day)?, before.unwrap_or_default()))
}

fn senders(files: &Files, day: u64) -> Result<Senders> {
    let db = files.read_day(day)?;
    let mut senders = db.prepare("SELECT id, sequence FROM sender")?;
    let senders = senders.query_map([], |row| row.try_into())?;
    Ok(senders.collect::<rusqlite::Result<_>>()?)
}

fn save(
    db: &mut Connection,
    before: &Senders,
    now: u64,
    batches: &[Arc<QueuedBatch>],
    part: &Part,
) -> Result<()> {
    let mut minutes = Minutes::default();
    let mut lines = Vec::new();
    let tx = db.transaction()?;
    for batch in batches.iter().map(|batch| &batch.envelope) {
        // A write whose confirmation got lost is tried again: its batches are known.
        let (sender, sequence) = (batch.sender.cast_signed(), batch.sequence.cast_signed());
        if before.get(&sender).is_some_and(|last| sequence <= *last) {
            continue;
        }
        let of = |names: &[Arc<str>]| {
            let shares = batch.shares.iter();
            shares
                .filter(|share| names.contains(&share.application))
                .collect::<Vec<_>>()
        };
        let shares = of(&part.names);
        if part.is_first {
            let refused = of(&part.refused);
            let refused = refused.into_iter().map(Share::event_count).sum::<usize>();
            save_losses(&tx, batch, refused as u64, now)?;
        }
        if shares.is_empty() && !(part.is_first && batch.event_count() > 0) {
            continue;
        }
        let fresh = tx
            .prepare_cached(
                "INSERT INTO sender VALUES (?1, ?2) ON CONFLICT DO UPDATE
                 SET sequence = excluded.sequence WHERE excluded.sequence > sequence",
            )?
            .execute([sender, sequence])?;
        if fresh != 0 {
            for share in shares {
                save_schedules(&tx, &share.schedules)?;
                save_events(&tx, &share.events)?;
                lines.extend(log::lines(&share.events));
                share.events.iter().for_each(|event| minutes.count(event));
            }
        }
    }
    minutes.save(&tx)?;
    log::save(&tx, &lines)?;
    Ok(tx.commit()?)
}

/// Last batch written for this relay. It never keeps one for more than a few minutes.
pub fn last_batch(files: &Files, now: u64, sender: u64) -> Result<u64> {
    files.without_damage(now, || {
        let mut last = 0;
        for day in files.days()?.into_iter().filter(|day| day + 1 >= now / DAY) {
            last = last.max(last_sequence(&files.read_day(day)?, sender)?);
        }
        Ok(last)
    })
}

fn last_sequence(db: &Connection, sender: u64) -> Result<u64> {
    let found = db.query_row(
        "SELECT sequence FROM sender WHERE id = ?1",
        [sender.cast_signed()],
        |row| row.get::<_, i64>(0),
    );
    Ok(found.optional()?.unwrap_or(0).cast_unsigned())
}

/// `refused`: events of this batch that Veille itself refuses.
fn save_losses(tx: &Transaction, batch: &Envelope, refused: u64, now: u64) -> Result<()> {
    let mut insert =
        tx.prepare_cached("INSERT OR REPLACE INTO loss VALUES (?1, ?2, ?3, ?4, ?5)")?;
    for reason in Loss::ALL {
        let reported = batch.losses.iter().filter(|(loss, _)| *loss == reason);
        let mut events = reported
            .map(|(_, events)| events.cast_signed())
            .sum::<i64>();
        if reason == Loss::Refused {
            events = events.saturating_add_unsigned(refused);
        }
        if events > 0 {
            insert.execute(params![
                batch.sender.cast_signed(),
                batch.sequence.cast_signed(),
                reason.name(),
                events,
                now
            ])?;
        }
    }
    Ok(())
}

fn save_schedules(tx: &Transaction, schedules: &[Schedule]) -> Result<()> {
    let mut insert = tx.prepare_cached("INSERT INTO schedule VALUES (NULL, ?1, ?2)")?;
    for schedule in schedules {
        let tasks = serde_json::to_string(&schedule.tasks)?;
        insert.execute(params![schedule.start_us, tasks])?;
    }
    Ok(())
}

fn save_events(tx: &Transaction, events: &[Event]) -> Result<()> {
    let mut insert = Insert::prepare(tx)?;
    let mut sources = HashMap::new();
    let mut open: Option<Block> = None;
    for event in events.iter().filter(|event| event.kind != Kind::Line) {
        if event.is_detail() {
            if let Some(complete) = open.take_if(|block| !block.accepts(event)) {
                insert.details(&complete)?;
            }
            open.get_or_insert_with(|| Block::new(event)).push(event);
            if event.kind == Kind::Log && !event.label.is_empty() {
                insert.label(event)?;
            }
            continue;
        }
        let source = [&event.queue, &event.server, &event.release];
        let source = match sources.entry(source) {
            Entry::Occupied(known) => *known.get(),
            Entry::Vacant(place) => *place.insert(insert.source(source)?),
        };
        insert.entry(event, source)?;
    }
    if let Some(last) = open {
        insert.details(&last)?;
    }
    Ok(())
}

/// Out of memory or of time, PHP says where it stopped, not what led there. The line is often one of Laravel, the same for
/// every route. For any other fatal error, the line is the mistake.
fn is_exhausted(event: &Event) -> bool {
    event.exception_class == FATAL_ERROR
        && !event.stack.contains('\n')
        && EXHAUSTED
            .iter()
            .any(|start| event.message.starts_with(start))
}

/// The statements of a batch, looked for once and not for each event.
struct Insert<'a> {
    entry: CachedStatement<'a>,
    details: CachedStatement<'a>,
    label: CachedStatement<'a>,
    source: CachedStatement<'a>,
    failure: CachedStatement<'a>,
}

impl<'a> Insert<'a> {
    fn prepare(tx: &'a Transaction) -> Result<Self> {
        Ok(Self {
            entry: tx.prepare_cached(
                "INSERT INTO entry (trace_id, entry_id, start_us, kind, key, status, duration_us, flags,
                     query_count, query_us, repeat_max, repeat_key, repeat_location, http_count, http_us,
                     attempt, waited_us, user, source, failure)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20)",
            )?,
            details: tx.prepare_cached("INSERT INTO detail VALUES (NULL, ?1, ?2, ?3)")?,
            label: tx.prepare_cached(INSERT_LABEL)?,
            source: tx.prepare_cached(
                // A write without any effect, so that RETURNING also gives a known row.
                "INSERT INTO source VALUES (NULL, ?1, ?2, ?3)
                 ON CONFLICT DO UPDATE SET queue = excluded.queue RETURNING id",
            )?,
            failure: tx
                .prepare_cached("INSERT OR IGNORE INTO failure VALUES (?1, ?2, ?3, ?4, ?5)")?,
        })
    }

    /// For an event without a sum: the sums name the others.
    fn label(&mut self, event: &Event) -> Result<()> {
        let key = event.key.cast_signed();
        self.label.execute(params![key, event.label])?;
        Ok(())
    }

    fn details(&mut self, block: &Block) -> Result<()> {
        self.details.execute(params![
            block.trace_id.cast_signed(),
            block.entry_id.cast_signed(),
            block.bytes
        ])?;
        Ok(())
    }

    fn source(&mut self, source: [&String; 3]) -> Result<i64> {
        Ok(self.source.query_row(source, |row| row.get(0))?)
    }

    /// Gives nothing without an exception.
    fn failure(&mut self, event: &Event) -> Result<Option<i64>> {
        if event.exception_class.is_empty() {
            return Ok(None);
        }
        let mut location = location(&event.stack);
        if is_exhausted(event) {
            // On a line of its own: the list of the errors leaves it out.
            location = format!("{location}\n{}", event.label);
        }
        let (class, message, stack) = (&event.exception_class, &event.message, &event.stack);
        // It may change with the version of Rust: at worst, one more row.
        let mut hasher = DefaultHasher::new();
        (class, &location, message, stack).hash(&mut hasher);
        let id = hasher.finish().cast_signed();
        self.failure
            .execute(params![id, class, location, message, stack])?;
        Ok(Some(id))
    }

    fn entry(&mut self, event: &Event, source: i64) -> Result<()> {
        if !is_counted(event) {
            self.label(event)?;
        }
        let repeat_location = if event.repeat_location.is_empty() {
            0
        } else {
            let key = name_key(&event.repeat_location);
            self.label.execute(params![key, event.repeat_location])?;
            key
        };
        let failure = self.failure(event)?;
        self.entry.execute(params![
            event.trace_id.cast_signed(),
            event.entry_id.cast_signed(),
            event.start_us,
            u8::from(event.kind),
            event.key.cast_signed(),
            event.status,
            event.duration_us,
            event.flags,
            event.query_count,
            event.query_us.cast_signed(),
            event.repeat_max,
            event.repeat_key.cast_signed(),
            repeat_location,
            event.http_count,
            event.http_us.cast_signed(),
            event.attempt,
            event.waited_us.cast_signed(),
            event.user.cast_signed(),
            source,
            failure
        ])?;
        Ok(())
    }
}
