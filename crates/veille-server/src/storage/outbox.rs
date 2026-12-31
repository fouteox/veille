//! The alerts that wait for their delivery.
use super::files::Files;
use crate::{
    alerts::{Message, Place},
    clock::DAY,
};
use anyhow::Result;
use rusqlite::{Connection, OptionalExtension, params};

/// A channel drops its own messages after a day. Those of a channel that was removed are nobody's. In seconds.
const KEPT: u64 = 2 * DAY;

/// The oldest message beyond this place that this channel has not sent yet.
pub fn next(
    files: &Files,
    application: u32,
    channel: &str,
    after: Place,
) -> Result<Option<Message>> {
    let message = files.read_durable()?.query_row(
        "SELECT id, created_at, subject, body FROM alert_message
         WHERE channel = ?1 AND (created_at, ?2, id) > (?3, ?4, ?5) ORDER BY created_at, id LIMIT 1",
        params![channel, application, after.0, after.1, after.2],
        |row| {
            Ok(Message {
                application,
                id: row.get(0)?,
                created_at: row.get(1)?,
                subject: row.get(2)?,
                body: row.get(3)?,
            })
        },
    );
    Ok(message.optional()?)
}

pub fn remove(files: &Files, id: i64) -> Result<()> {
    let db = files.write_durable()?;
    db.execute("DELETE FROM alert_message WHERE id = ?1", [id])?;
    Ok(())
}

/// Removes the messages that no channel will send any more.
pub fn expire(db: &Connection, now: u64) -> Result<()> {
    db.execute(
        "DELETE FROM alert_message WHERE created_at < ?1",
        [now.saturating_sub(KEPT)],
    )?;
    Ok(())
}
