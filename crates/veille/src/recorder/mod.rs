//! What Laravel for Rust says of the application: its spans open and close the entries, and its hooks fill them.
mod launch;
mod layer;
mod running;
pub(crate) mod schedule;
mod user;

pub(crate) use layer::layer;
pub(crate) use user::authenticated;

use laravel::{
    db::{QueryError, QueryInfo},
    event::Event,
    queue::events::{JobOutcome, JobProcessed},
};
use running::Running;
use veille_protocol::{Kind, flag};

/// The error of a scheduled task whose command failed. The command says why, and the status of the task is enough.
const EXIT_CODE: &str = "::ProcessExited";

pub(crate) fn query(query: &QueryInfo) {
    if let Some(running) = Running::current() {
        running.query(query, 200);
    }
}

pub(crate) fn report(error: &laravel::Error) {
    let Some(running) = Running::current() else {
        return;
    };
    if running.kind() == Kind::Task && error.type_name().ends_with(EXIT_CODE) {
        return;
    }
    // Laravel announces only the queries that succeed.
    if let Some(QueryError { query, .. }) = error.downcast_ref() {
        running.query(query, 500);
    }
    running.report(error);
}

/// The end of an attempt. What the job left in the background still has its span.
pub(crate) async fn job_processed(event: Event<JobProcessed>) {
    let Some(running) = Running::current() else {
        return;
    };
    running.adopt_shared_trace();
    let (status, flags) = match event.outcome {
        JobOutcome::Failed => (500, 0),
        JobOutcome::Retrying => (500, flag::REQUEUED),
        JobOutcome::Released => (200, flag::REQUEUED),
        _ => (200, 0),
    };
    if let (JobOutcome::Retrying, Some(error)) = (event.outcome, &event.error) {
        // Laravel reports only the last one.
        report(error);
    }
    running.update(|entry| entry.flags |= flags);
    running.finish(status);
}
