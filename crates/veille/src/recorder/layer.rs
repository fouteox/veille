use super::{launch, running::Running, schedule};
use crate::{
    entry::{Entry, Site},
    masking::{self, readable_message},
    trace::Trace,
    worker::Queue,
};
use laravel::config::logging::Logging;
use std::{
    fmt::{Debug, Write},
    time::Instant,
};
use tracing::{
    Event, Level, Metadata, Subscriber,
    field::{Field, Visit},
    span::{Attributes, Id, Record},
};
use tracing_subscriber::{
    EnvFilter, Layer,
    filter::{FilterExt, filter_fn},
    layer::{Context, Filter},
    registry::{LookupSpan, SpanRef},
};
use veille_protocol::{Kind, NO_ANSWER, UNMATCHED_ROUTE, flag, level};

/// Status of a request whose client left before its answer.
const CLIENT_GONE: u16 = 499;
const OUTGOING: (&str, &str) = ("laravel::http::client", "http_client");
/// Where Laravel logs the errors that it also reports.
const REPORTED: &str = "laravel::errors";

/// Commands whose work is already recorded as other entries, or that only speak to a person.
const SILENT_COMMANDS: [&str; 7] = [
    "queue:work",
    "schedule:run",
    "schedule:list",
    "route:list",
    "event:list",
    "list",
    "help",
];
/// Commands that prepare the application when it is written or deployed. A success would only hide the jobs and
/// tasks.
const DEPLOYMENT_COMMANDS: [&str; 14] = [
    "cache:clear",
    "key:generate",
    "lang:publish",
    "make:migration",
    "migrate",
    "migrate:fresh",
    "migrate:status",
    "queue:continue",
    "queue:pause",
    "queue:restart",
    "schedule:clear-cache",
    "schedule:interrupt",
    "schema:dump",
    "queue:failed",
];

/// Opens and closes the entries with the spans of Laravel.
struct Recorder {
    queue: Queue,
    sample_percent: u8,
    keeps_log: bool,
}

/// What a span said of its failure. Its status comes from it when nothing else gives one.
struct Failed;

/// The method of a request, one of the standard ones or "HTTP".
struct Method(String);

struct OutgoingRequest {
    host: String,
    sent_at: Instant,
}

/// `log`: which lines the application writes, unless none of them must leave it.
pub(crate) fn layer<S>(
    queue: Queue,
    sample_percent: u8,
    log: Option<&Logging>,
) -> impl Layer<S> + use<S>
where
    S: Subscriber + for<'a> LookupSpan<'a>,
{
    let recorder = Recorder {
        queue,
        sample_percent,
        keeps_log: log.is_some(),
    };
    // Without a hint, `tracing` and the application would treat every level as enabled.
    let watched = filter_fn(is_watched).with_max_level_hint(Level::INFO);
    let watched: Box<dyn Filter<S> + Send + Sync> = Box::new(watched);
    let levels = log.into_iter().flat_map(|log| {
        let channels = log.channels.iter();
        channels.map(|channel| channel.level.as_ref().unwrap_or(&log.level))
    });
    recorder.with_filter(levels.fold(watched, |watched, level| {
        let is_known = filter_fn(is_known).with_max_level_hint(Level::TRACE);
        // As Laravel reads it for this channel.
        Box::new(watched.or(EnvFilter::new(level.as_str()).and(is_known)))
    }))
}

/// Any span may stand between that of an entry and what happens in it, on another thread for example. Without a
/// layer to watch it, `tracing` would forget its parent. The spans of each query, among others, stay disabled.
fn is_watched(metadata: &Metadata) -> bool {
    if metadata.is_span() {
        *metadata.level() <= Level::INFO
    } else {
        *metadata.level() == Level::ERROR && metadata.target() != REPORTED
    }
}

/// The lines of the application, and the warnings of Laravel. Below, Laravel writes each query, and each request with
/// its whole address. Nobody knows what the other dependencies write.
fn is_known(metadata: &Metadata) -> bool {
    let is_told = |file| {
        let place = masking::place(file, 0);
        let is_warning = *metadata.level() <= Level::WARN;
        masking::is_application(&place) || (is_warning && masking::is_laravel(&place))
    };
    metadata.is_event() && metadata.target() != REPORTED && metadata.file().is_some_and(is_told)
}

/// The level of the protocol for one of `tracing`.
fn level_of(level: Level) -> u16 {
    match level {
        Level::ERROR => level::ERROR,
        Level::WARN => level::WARNING,
        Level::INFO => level::INFO,
        Level::DEBUG | Level::TRACE => level::DEBUG,
    }
}

/// What tells the spans of Laravel from those of the application.
fn name_of<'a>(metadata: &Metadata<'a>) -> (&'a str, &'a str) {
    (metadata.target(), metadata.name())
}

/// Reads one field.
struct Reader<'a> {
    name: &'a str,
    value: Option<String>,
}

impl Visit for Reader<'_> {
    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == self.name {
            self.value = Some(value.to_owned());
        }
    }

    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        if field.name() == self.name {
            self.value = Some(format!("{value:?}"));
        }
    }
}

fn read(name: &str, record: impl FnOnce(&mut Reader)) -> Option<String> {
    let mut reader = Reader { name, value: None };
    record(&mut reader);
    reader.value
}

impl Recorder {
    /// `None` for a span that belongs to the entry around it.
    fn entry(&self, attributes: &Attributes, parent: Option<&Running>) -> Option<Entry> {
        let field = |name| read(name, |reader| attributes.record(reader)).unwrap_or_default();
        let trace = parent.map_or_else(|| Trace::start(self.sample_percent), Running::trace);
        match name_of(attributes.metadata()) {
            ("laravel::request", "request") => {
                Some(Entry::new(Kind::Request, UNMATCHED_ROUTE.to_owned(), trace))
            }
            ("laravel::queue", "job") => {
                // Run by another job, whose trace is in its context only, until it ends.
                parent.inspect(|parent| parent.adopt_shared_trace());
                let trace = parent.map_or(trace, Running::trace);
                let mut entry = Entry::new(Kind::Job, field("job"), trace);
                entry.attempt = field("attempt").parse().unwrap_or(u16::MAX);
                if field("messaging.system") != "sync" {
                    entry.queue = field("queue");
                }
                Some(entry)
            }
            ("laravel::console", "command") => {
                let name = field("command");
                let task = parent.map(|parent| parent.kind() == Kind::Task);
                if task == Some(false) || SILENT_COMMANDS.contains(&name.as_str()) {
                    return None;
                }
                let only_failure = DEPLOYMENT_COMMANDS.contains(&name.as_str());
                // In the process of the scheduler, as in a test, or in its own.
                let shared = match task {
                    Some(_) => Some(trace),
                    None => launch::trace_of_this_process(self.sample_percent),
                };
                let mut entry = Entry::new(Kind::Command, name, shared.unwrap_or(trace));
                entry.only_failure = only_failure;
                if shared.is_some() {
                    entry.flags = flag::COUNTED;
                }
                Some(entry)
            }
            ("laravel::schedule", "scheduled_task") if field("task") != schedule::ANNOUNCEMENT => {
                Some(Entry::new(Kind::Task, schedule::UNNAMED.to_owned(), trace))
            }
            _ => None,
        }
    }
}

fn outgoing_ends<S: for<'a> LookupSpan<'a>>(
    span: &SpanRef<S>,
    OutgoingRequest { host, sent_at }: OutgoingRequest,
    status: u16,
) {
    let parent = span.parent();
    if let Some(running) = parent.and_then(|span| Running::closest(span.scope())) {
        running.update(|entry| entry.http(host, status, sent_at.elapsed()));
    }
}

impl<S: Subscriber + for<'a> LookupSpan<'a>> Layer<S> for Recorder {
    fn on_new_span(&self, attributes: &Attributes, id: &Id, context: Context<S>) {
        let Some(span) = context.span(id) else {
            return;
        };
        let field = |name| read(name, |reader| attributes.record(reader));
        if name_of(attributes.metadata()) == OUTGOING {
            let host = field("server.address").unwrap_or_default();
            span.extensions_mut().insert(OutgoingRequest {
                host,
                sent_at: Instant::now(),
            });
            return;
        }
        let parent = span
            .parent()
            .and_then(|span| Running::closest(span.scope()));
        let Some(entry) = self.entry(attributes, parent.as_ref()) else {
            return;
        };
        let kind = entry.kind;
        let running = Running::new(entry, self.queue.clone(), self.keeps_log);
        if kind == Kind::Request {
            let method = Method(field("otel.name").unwrap_or_default());
            span.extensions_mut().insert(method);
        }
        span.extensions_mut().insert(running.clone());
        // A request does not have its context before its route, and a job still has that of its worker.
        if matches!(kind, Kind::Command | Kind::Task) {
            running.share_trace();
        }
    }

    fn on_record(&self, id: &Id, values: &Record, context: Context<S>) {
        let Some(span) = context.span(id) else {
            return;
        };
        // Each lock on the span is brief: what the application formats, or an error that is dropped, may log in it.
        let field = |name| read(name, |reader| values.record(reader));
        if let Some(status) = field("http.response.status_code") {
            // A server may answer more than Veille accepts.
            let status =
                status.parse().map_or(
                    NO_ANSWER,
                    |status| if status > NO_ANSWER { 500 } else { status },
                );
            let outgoing = span.extensions_mut().remove();
            if let Some(outgoing) = outgoing {
                // The one that reads its body may outlive the entry.
                outgoing_ends(&span, outgoing, status);
            } else if let Some(request) = Running::of(&span) {
                request.finish(status);
            }
        } else if let Some(route) = field("route") {
            let method = span.extensions_mut().remove();
            if let (Some(Method(method)), Some(request)) = (method, Running::of(&span)) {
                request.update(|entry| entry.label = format!("{method} {route}"));
                // The jobs that the request dispatches take it with them.
                request.share_trace();
            }
        } else if let Some(code) = field("process.exit.code") {
            if let Some(command) = Running::of(&span) {
                command.finish(if code == "0" { 200 } else { 500 });
            }
        } else if field("otel.status_code").is_some() {
            span.extensions_mut().replace(Failed);
        }
    }

    /// A line of the log, which may be an error that the application logs on its own.
    fn on_event(&self, event: &Event, context: Context<S>) {
        let Some(running) = context.event_scope(event).and_then(Running::closest) else {
            return;
        };
        // Written before the entry is locked: what the application formats may log too.
        let field = |name| read(name, |reader| event.record(reader));
        let mut message = field("message").unwrap_or_default();
        if let Some(error) = field("error") {
            let _ = write!(message, ": {error}");
        }
        let message = readable_message(&message).to_owned();
        let metadata = event.metadata();
        let level = *metadata.level();
        if level != Level::ERROR || running.has_failed() {
            running.log(level_of(level), message);
            return;
        }
        // The crate `log` gives its place in fields.
        let known = |known: Option<&str>, name| known.map(str::to_owned).or_else(|| field(name));
        let file = known(metadata.file(), "log.file").unwrap_or_default();
        let module = known(metadata.module_path(), "log.module_path").unwrap_or_default();
        let line = metadata.line().or_else(|| field("log.line")?.parse().ok());
        // Before the entry is locked too: it can wait for the names of the first error of the process.
        let site = Site::new(file, line.unwrap_or(0), module);
        running.update(|entry| entry.log_error(message.clone(), site));
        running.log(level::ERROR, message);
    }

    fn on_close(&self, id: Id, context: Context<S>) {
        let Some(span) = context.span(&id) else {
            return;
        };
        let outgoing = span.extensions_mut().remove();
        if let Some(outgoing) = outgoing {
            outgoing_ends(&span, outgoing, NO_ANSWER);
            return;
        }
        let has_failed = span.extensions().get::<Failed>().is_some();
        let running = span.extensions_mut().remove::<Running>();
        if let Some(running) = running {
            running.finish(match running.kind() {
                Kind::Request => CLIENT_GONE,
                _ if has_failed => 500,
                _ => 200,
            });
        }
    }
}
