//! The alerts that wait for their delivery.
use super::{Storage, files::Files};
use crate::alerts::{Message, Outbox};
use anyhow::Result;
use futures_util::{FutureExt, future::BoxFuture};
use rusqlite::OptionalExtension;

/// The oldest message that this channel has not sent yet.
pub fn next(files: &Files, channel: &str) -> Result<Option<Message>> {
    let message = files.read_durable()?.query_row(
        "SELECT id, created_at, subject, body FROM alert_message WHERE channel = ?1 ORDER BY id LIMIT 1",
        [channel],
        |row| {
            Ok(Message {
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

impl Outbox for Storage {
    fn next_alert(&self, channel: &'static str) -> BoxFuture<'_, Result<Option<Message>>> {
        self.run(move |inner| next(&inner.files, channel)).boxed()
    }

    fn alert_sent(&self, id: i64) -> BoxFuture<'_, Result<()>> {
        self.run(move |inner| remove(&inner.files, id)).boxed()
    }
}
