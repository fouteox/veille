use crate::{
    entry::{Entry, MAX_FOLLOW_UPS},
    trace::Trace,
    worker::Queue,
};
use laravel::{
    context::{self, Context},
    db::QueryInfo,
};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use tracing::Span;
use tracing_subscriber::{
    Registry,
    registry::{LookupSpan, Scope},
};
use veille_protocol::{ERROR_ONLY, Kind};

/// Where the trace is, among the hidden values of the context of Laravel. They go with the queued jobs.
const TRACE: &str = "veille";
/// Laravel announces its transactions as queries.
const TRANSACTION: [&str; 6] = [
    "BEGIN",
    "START",
    "COMMIT",
    "ROLLBACK",
    "SAVEPOINT",
    "RELEASE",
];

/// The entry of a span, which all that happens in this span fills.
#[derive(Clone)]
pub(super) struct Running(Arc<Mutex<State>>);

struct State {
    entry: Entry,
    queue: Queue,
    /// Once the entry is sent, how many errors may still follow it.
    follow_ups_left: Option<usize>,
}

impl Running {
    pub fn new(entry: Entry, queue: Queue) -> Self {
        Self(Arc::new(Mutex::new(State {
            entry,
            queue,
            follow_ups_left: None,
        })))
    }

    pub fn current() -> Option<Self> {
        let find = |(id, subscriber): (&_, &tracing::Dispatch)| {
            let registry = subscriber.downcast_ref::<Registry>()?;
            Self::closest(registry.span(id)?.scope())
        };
        Span::current().with_subscriber(find)?
    }

    /// That of the first of these spans which has one.
    pub fn closest<'a, R: LookupSpan<'a>>(scope: Scope<'a, R>) -> Option<Self> {
        scope
            .into_iter()
            .find_map(|span| span.extensions().get::<Self>().cloned())
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn trace(&self) -> Trace {
        self.state().entry.trace
    }

    pub fn kind(&self) -> Kind {
        self.state().entry.kind
    }

    pub fn has_failed(&self) -> bool {
        self.state().entry.has_failed()
    }

    /// Outside the application, there is nothing to share it with.
    pub fn share_trace(&self) {
        if Context::current().is_some() {
            context::add_hidden(TRACE, self.trace());
        }
    }

    /// Inside a job, the trace that its payload brought.
    pub fn adopt_shared_trace(&self) {
        if let Some(trace) = context::get_hidden(TRACE) {
            self.update(|entry| entry.trace = trace);
        }
    }

    pub fn update(&self, change: impl FnOnce(&mut Entry)) {
        let mut state = self.state();
        change(&mut state.entry);
        if let Some(left @ 1..) = state.follow_ups_left
            && state.entry.has_failed()
        {
            state.follow_ups_left = Some(left - 1);
            state.send(ERROR_ONLY);
        }
    }

    pub fn query(&self, query: &QueryInfo, status: u16) {
        let sql = &query.sql;
        let command = sql.split([' ', ';']).next().unwrap_or(sql);
        if !TRANSACTION
            .iter()
            .any(|word| word.eq_ignore_ascii_case(command))
        {
            let duration = query.elapsed.into();
            self.update(|entry| entry.query(sql, query.driver, query.location, status, duration));
        }
    }

    pub fn report(&self, error: &laravel::Error) {
        let message = format!("{error:#}");
        self.update(|entry| entry.report(error.clone(), message));
    }

    /// Only the first end counts: the span may last longer.
    pub fn finish(&self, status: u16) {
        let mut state = self.state();
        if state.follow_ups_left.is_none() {
            state.follow_ups_left = Some(MAX_FOLLOW_UPS);
            state.send(status);
        }
    }
}

impl State {
    fn send(&mut self, status: u16) {
        let follow_up = self.entry.follow_up();
        let entry = std::mem::replace(&mut self.entry, follow_up);
        if let Some(finished) = entry.finish(status) {
            self.queue.send(finished);
        }
    }
}
