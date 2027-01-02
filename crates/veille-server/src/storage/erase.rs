//! Erases what the files of the days know of some entries, for good: a person can ask for it.
//!
//! Only the sums stay: how many requests, jobs or errors there were.
use super::{alert_rules, details, files, files::Files, log};
use crate::{clock::DAY, protocol::Kind};
use anyhow::Result;
use rusqlite::{Connection, OptionalExtension, Row, Transaction, TransactionBehavior};
use std::collections::HashSet;

/// The trace and the number of each entry.
type Entries = HashSet<(u64, u64)>;

/// Erases an issue and its occurrences. False when it does not exist, or no longer. `Files::clean` must follow, even
/// after a failure.
pub fn erase_issue(files: &Files, now: u64, id: u32) -> Result<bool> {
    let known = "SELECT 1 FROM issue WHERE id = ?1";
    let known = files.read_durable()?.query_row(known, [id], |_| Ok(()));
    if known.optional()?.is_none() {
        return Ok(false);
    }
    let mut entries = occurrences(files, id)?;
    erase_entries(files, &entries, 0)?;
    // What arrived in the meantime goes as well. It is in the files received since then, or in the one before when the
    // day has just begun.
    let recent = (now / DAY).saturating_sub(1);
    let more = occurrences(files, id)?;
    erase_entries(files, &more, recent)?;
    entries.extend(more);
    let mut durable = files.write_durable()?;
    // For the last ones, the tracking of the issues waits: it would file more of them under an issue that leaves.
    let tx = durable.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let last = occurrences(files, id)?;
    erase_entries(files, &last, recent)?;
    entries.extend(last);
    // A slow request or an N+1 also holds the last error of its entry, but not which issue it is. It can do without.
    tx.execute(
        "UPDATE issue SET message = '', stack = '' WHERE type IN (3, 4) AND message || stack <> ''",
        [],
    )?;
    tx.execute("DELETE FROM issue WHERE id = ?1", [id])?;
    alert_rules::forget_issues(&tx)?;
    files::to_clean(&tx)?;
    tx.commit()?;
    // Lines and details can arrive after their entry, and nothing else knows it any more.
    erase_entries(files, &entries, recent)?;
    Ok(true)
}

/// The entries that report this issue. Without those that the tracking of the issues has not read yet: their other
/// issues would never be known. They will make a new issue.
fn occurrences(files: &Files, issue: u32) -> Result<Entries> {
    let mut found = Entries::new();
    for day in files.days()? {
        let db = files.read_day(day)?;
        files.attach_durable(&db)?;
        // The type comes first, as on the page of an issue.
        let select = format!(
            "SELECT entry.trace_id, entry.entry_id
             FROM durable.issue JOIN main.symptom USING (type, entry_kind, entry_key, query_key, class, location)
                 JOIN main.entry ON entry.id = symptom.id
             WHERE issue.id = {issue} AND symptom.type = (SELECT type FROM durable.issue WHERE id = {issue})
                 AND entry.id <= (SELECT entry FROM durable.tracked WHERE day = {day})"
        );
        found.extend(read_rows::<(i64, i64)>(&db, &select)?.map(unsigned));
    }
    Ok(found)
}

fn read_rows<T>(db: &Connection, select: &str) -> Result<impl Iterator<Item = T>>
where
    T: for<'row> TryFrom<&'row Row<'row>, Error = rusqlite::Error>,
{
    let mut rows = db.prepare(select)?;
    let rows = rows.query_map([], |row| T::try_from(row))?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?.into_iter())
}

fn unsigned((trace, entry): (i64, i64)) -> (u64, u64) {
    (trace.cast_unsigned(), entry.cast_unsigned())
}

/// Erases these entries, with their errors, their details and what they wrote in the log, from the files of these days
/// and of the next ones. `Files::clean` must follow.
fn erase_entries(files: &Files, entries: &Entries, since: u64) -> Result<()> {
    if entries.is_empty() {
        return Ok(());
    }
    let mut days = Vec::new();
    let mut alone = Vec::new();
    for day in files.days()?.into_iter().filter(|day| *day >= since) {
        let db = files.change_day(day)?;
        db.execute_batch(
            "CREATE TEMP TABLE erased (trace_id, entry_id, PRIMARY KEY (trace_id, entry_id)) WITHOUT ROWID;
             BEGIN",
        )?;
        let mut erased = db.prepare("INSERT INTO erased VALUES (?1, ?2)")?;
        for (trace, entry) in entries {
            erased.execute([trace.cast_signed(), entry.cast_signed()])?;
        }
        drop(erased);
        db.execute_batch("COMMIT")?;
        alone.extend(read_rows::<(i64, i64, i64)>(
            &db,
            "SELECT trace_id, kind, key FROM erased JOIN entry USING (trace_id, entry_id) WHERE flags & 128",
        )?);
        days.push(db);
    }
    // An error sent on its own, flag 128, leaves its lines to the entry that it belongs to.
    let mut logged = entries.clone();
    for db in &days {
        let mut owners = db.prepare(
            "SELECT trace_id, entry_id FROM entry WHERE trace_id = ?1 AND (kind, key) = (?2, ?3)",
        )?;
        for error in &alone {
            for owner in owners.query_map(*error, |row| row.try_into())? {
                logged.insert(unsigned(owner?));
            }
        }
    }
    // Details and lines can arrive on another day than their entry. The entries go last: after an interruption, they
    // alone tell what is left to erase.
    for db in &mut days {
        log::erase(db, &logged)?;
        erase_details(db)?;
    }
    days.iter_mut().try_for_each(erase_rows)
}

/// Erases the details, and the text of the lines that came with an error when nothing else has the same.
fn erase_details(db: &mut Connection) -> Result<()> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let mut texts = HashSet::new();
    each_line(
        &tx,
        "SELECT block FROM erased JOIN detail USING (trace_id, entry_id)",
        |key| {
            texts.insert(key);
        },
    )?;
    let erased = tx.execute(
        "DELETE FROM detail WHERE (trace_id, entry_id) IN (SELECT trace_id, entry_id FROM erased)",
        [],
    )?;
    if erased == 0 {
        return Ok(());
    }
    if !texts.is_empty() {
        // Only an error comes with lines.
        each_line(
            &tx,
            "SELECT block FROM entry JOIN detail USING (trace_id, entry_id) WHERE failure IS NOT NULL OR status >= 500",
            |key| {
                texts.remove(&key);
            },
        )?;
        // A line can have the text of a name.
        for names in [
            "SELECT key FROM minute",
            "SELECT key FROM entry UNION ALL SELECT repeat_location FROM entry",
        ] {
            let mut names = tx.prepare(names)?;
            let mut names = names.query([])?;
            while let Some(row) = names.next()? {
                texts.remove(&row.get(0)?);
            }
        }
        let mut label = tx.prepare("DELETE FROM label WHERE key = ?1")?;
        for key in texts {
            label.execute([key])?;
        }
    }
    files::to_clean(&tx)?;
    Ok(tx.commit()?)
}

/// The key of each line of the log in these details.
fn each_line(tx: &Transaction, blocks: &str, mut each: impl FnMut(i64)) -> Result<()> {
    let mut blocks = tx.prepare(blocks)?;
    let mut blocks = blocks.query([])?;
    while let Some(row) = blocks.next()? {
        for (event, _) in details::read(0, row.get_ref(0)?.as_blob()?) {
            if event.kind == Kind::Log {
                each(event.key.cast_signed());
            }
        }
    }
    Ok(())
}

fn erase_rows(db: &mut Connection) -> Result<()> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    // SQLite would give the number of the last entry again, and the tracking of the issues would take the next error for
    // one it knows. This entry stays, as a request that is on no screen.
    let emptied = tx.execute(
        "UPDATE entry SET trace_id = 0, entry_id = 0, kind = 1, status = 200, duration_us = 0, flags = 0, repeat_max = 0,
             user = 0, failure = NULL
         WHERE id = (SELECT max(id) FROM entry) AND (trace_id, entry_id) IN (SELECT trace_id, entry_id FROM erased)",
        [],
    )?;
    let erased = tx.execute(
        "DELETE FROM entry WHERE (trace_id, entry_id) IN (SELECT trace_id, entry_id FROM erased)",
        [],
    )?;
    if emptied + erased > 0 {
        tx.execute(
            "DELETE FROM failure WHERE id NOT IN (
                 SELECT failure FROM entry WHERE (failure IS NOT NULL OR status >= 500) AND failure IS NOT NULL
             )",
            [],
        )?;
        files::to_clean(&tx)?;
        tx.commit()?;
    }
    Ok(())
}
