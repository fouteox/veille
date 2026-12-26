use crate::{
    entry::{Entry, MAX_FOLLOW_UPS},
    journal::Line,
    masking::{Field, readable_message},
    recorder::Lines,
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
    registry::{LookupSpan, Scope, SpanRef},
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
///
/// What an error does when it is dropped belongs to the application, and it may log: no error is dropped while an
/// entry is locked.
#[derive(Clone)]
pub(super) struct Running(Arc<Shared>);

struct Shared {
    state: Mutex<State>,
    queue: Queue,
    lines: Lines,
}

struct State {
    entry: Entry,
    /// Once the entry is sent, how many errors may still follow it.
    follow_ups_left: Option<usize>,
}

/// The text of an error, with those that caused it.
pub(super) fn message_of(error: &laravel::Error) -> String {
    readable_message(&format!("{error:#}")).to_owned()
}

impl Running {
    pub fn new(entry: Entry, queue: Queue, lines: Lines) -> Self {
        let state = Mutex::new(State {
            entry,
            follow_ups_left: None,
        });
        Self(Arc::new(Shared {
            state,
            queue,
            lines,
        }))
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
        scope.into_iter().find_map(|span| Self::of(&span))
    }

    pub fn of<'a, R: LookupSpan<'a>>(span: &SpanRef<'a, R>) -> Option<Self> {
        span.extensions().get().cloned()
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.state.lock().unwrap_or_else(PoisonError::into_inner)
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

    pub fn update<T>(&self, change: impl FnOnce(&mut Entry) -> T) -> T {
        let mut state = self.state();
        let changed = change(&mut state.entry);
        if let Some(left @ 1..) = state.follow_ups_left
            && state.entry.has_failed()
        {
            state.follow_ups_left = Some(left - 1);
            self.send(state, ERROR_ONLY);
        }
        changed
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

    /// Keeps a line of the log for the next error, and sends it when the application asks for them all. After its own
    /// error, which it does not precede.
    pub fn log(&self, level: u16, message: String, fields: Vec<Field>) {
        let Shared { lines, queue, .. } = &*self.0;
        match lines {
            Lines::None => {}
            Lines::BeforeAnError => {
                self.update(|entry| entry.log(level, message));
            }
            Lines::All => {
                if self.kind() == Kind::Job && Context::current().is_some() {
                    // It leaves before the end of the job, which gives its trace to the others.
                    self.adopt_shared_trace();
                }
                let (place, start_us) = self.update(|entry| entry.log(level, message.clone()));
                queue.line(Line {
                    place: Some(place),
                    level,
                    start_us,
                    message,
                    fields,
                });
            }
        }
    }

    /// Only the first end counts: the span may last longer.
    pub fn finish(&self, status: u16) {
        let mut state = self.state();
        if state.follow_ups_left.is_none() {
            state.follow_ups_left = Some(MAX_FOLLOW_UPS);
            self.send(state, status);
        }
    }

    fn send(&self, mut state: MutexGuard<State>, status: u16) {
        let follow_up = state.entry.follow_up();
        let entry = std::mem::replace(&mut state.entry, follow_up);
        drop(state);
        if let Some(finished) = entry.finish(status) {
            self.0.queue.send(finished);
        }
    }
}
