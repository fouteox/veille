use super::{launch, running::Running, schedule};
use crate::{
    entry::{Entry, Site},
    journal::Line,
    masking::{self, MAX_FIELDS, MAX_PLAIN, Value, readable_message},
    recorder::Lines,
    trace::Trace,
    worker::Queue,
};
use laravel::config::logging::Logging;
use std::{
    fmt::{self, Debug, Write},
    sync::Arc,
    time::Instant,
};
use tracing::{
    Event, Level, Metadata, Subscriber,
    field::{Field, Visit},
    span::{Attributes, Id, Record},
};
use tracing_log::NormalizeEvent;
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

/// Where the crate `log` gives the place of a line.
const PLACE_OF_LOG: [&str; 4] = ["log.target", "log.module_path", "log.file", "log.line"];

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

/// What a channel of the log writes. The layer and its filter share it: a level may depend on the spans that it saw.
type Channel<S> = Arc<dyn Filter<S> + Send + Sync>;

/// Opens and closes the entries with the spans of Laravel.
struct Recorder<S> {
    queue: Queue,
    sample_percent: u8,
    lines: Lines,
    /// What each channel of the log writes. Empty when no line is recorded.
    channels: Vec<Channel<S>>,
}

/// What a span said of its failure. Its status comes from it when nothing else gives one.
struct Failed;

/// The method of a request, one of the standard ones or "HTTP".
struct Method(String);

struct OutgoingRequest {
    host: String,
    sent_at: Instant,
}

/// `logging` says which lines the application writes.
pub(crate) fn layer<S>(
    queue: Queue,
    sample_percent: u8,
    lines: Lines,
    logging: &Logging,
) -> impl Layer<S> + use<S>
where
    S: Subscriber + for<'a> LookupSpan<'a>,
{
    let channels = logging.channels.iter().filter(|_| lines != Lines::None);
    // As Laravel reads it for this channel.
    let levels = channels.map(|channel| channel.level.as_ref().unwrap_or(&logging.level).as_str());
    let levels: Vec<_> = levels.collect();
    // As in "warn,[checkout]=debug". Otherwise, the spans say nothing to a channel, and there are many.
    let depends_on_spans = levels.iter().any(|level| level.contains('['));
    let filters: Vec<Channel<S>> = levels
        .iter()
        .map(|level| Arc::new(EnvFilter::new(level)) as _)
        .collect();
    let recorder = Recorder {
        queue,
        sample_percent,
        lines,
        channels: filters.clone(),
    };
    // Without a hint, `tracing` and the application would treat every level as enabled.
    let watched = filter_fn(is_watched).with_max_level_hint(Level::INFO);
    let watched: Box<dyn Filter<S> + Send + Sync> = Box::new(watched);
    recorder.with_filter(filters.into_iter().fold(watched, |watched, written| {
        let is_known = move |metadata: &Metadata| {
            (metadata.is_event() || depends_on_spans) && is_known(metadata)
        };
        let is_known = filter_fn(is_known).with_max_level_hint(Level::TRACE);
        Box::new(watched.or(written.and(is_known)))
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
    // Its folder has any name in a program that Nix or Bazel builds.
    let is_laravel = is_named_laravel(metadata);
    let is_told = |file| is_told(file, *metadata.level(), is_laravel);
    metadata.target() != REPORTED && metadata.file().is_some_and(is_told)
}

fn is_told(file: &str, level: Level, is_laravel: bool) -> bool {
    let place = masking::place(file, 0);
    if is_laravel || masking::is_laravel(&place) {
        level <= Level::WARN
    } else {
        masking::is_application(&place) && !is_versioned(file)
    }
}

fn is_named_laravel(metadata: &Metadata) -> bool {
    let names = [Some(metadata.target()), metadata.module_path()];
    let mut crates = names
        .into_iter()
        .flatten()
        .map(|name| name.split("::").next());
    crates.any(|name| name == Some("laravel"))
}

/// Whether the folder of a crate has its version, as in "serde-1.0.2": it is a dependency. Cargo leaves out the folder of
/// the application, but not what leads to a crate next to it.
fn is_versioned(file: &str) -> bool {
    let is_number = |part: &&str| part.starts_with(|char: char| char.is_ascii_digit());
    let is_version = |text: &str| text.split('.').take(3).filter(is_number).count() == 3;
    let folder = file.rsplit_once("/src/").map_or("", |(folder, _)| folder);
    let name = folder.rsplit('/').next().unwrap_or(folder);
    name.split('-').skip(1).any(is_version)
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

/// Reads the fields of a line, without its message and the error that ends it.
#[derive(Default)]
struct Data(Vec<masking::Field>);

impl Data {
    /// The parts of "`user.id`" are read one by one, as in JSON.
    fn add(&mut self, field: &Field, value: impl Into<Value>) {
        let name = field.name();
        if self.0.len() < MAX_FIELDS && !PLACE_OF_LOG.contains(&name) {
            let mut parts = name.rsplit('.');
            let last = masking::Field {
                key: parts.next().unwrap_or(name).into(),
                value: value.into(),
            };
            self.0.push(parts.fold(last, |field, key| masking::Field {
                key: key.into(),
                value: Value::Fields(vec![field]),
            }));
        }
    }
}

impl Visit for Data {
    fn record_f64(&mut self, field: &Field, value: f64) {
        self.add(field, value);
    }

    fn record_bool(&mut self, field: &Field, value: bool) {
        self.add(field, value);
    }

    /// Without the quotes of its [`Debug`].
    fn record_str(&mut self, field: &Field, value: &str) {
        self.record_debug(field, &format_args!("{value}"));
    }

    /// Also receives the integers.
    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        if matches!(field.name(), "message" | "error") {
            return;
        }
        let mut text = Short::default();
        // A value that cannot be written is masked, as one that is too long.
        let is_whole = write!(text, "{value:?}").is_ok() && !text.is_cut;
        let value = if is_whole { text.value } else { String::new() };
        self.add(field, Value::Text(value));
    }
}

/// A text that stops growing. It never fails: the code of the application that writes in it may not expect it.
#[derive(Default)]
struct Short {
    value: String,
    is_cut: bool,
}

impl Write for Short {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        self.is_cut |= self.value.len() + text.len() > MAX_PLAIN;
        if !self.is_cut {
            self.value.push_str(text);
        }
        Ok(())
    }
}

impl<S> Recorder<S> {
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
            ("laravel::workflow", "workflow") => {
                parent?.update(|entry| entry.advance(&field("workflow.name")));
                None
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

impl<S: Subscriber + for<'a> LookupSpan<'a>> Layer<S> for Recorder<S> {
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
        let running = Running::new(entry, self.queue.clone(), self.lines);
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
        let metadata = event.metadata();
        let level = *metadata.level();
        // That of the crate `log` has its target in a field.
        let normalized = event.normalized_metadata();
        let named = normalized.as_ref().unwrap_or(metadata);
        // Every error is watched, even one that the log leaves out.
        let writes = |channel: &Channel<S>| channel.enabled(named, &context);
        let is_written = level != Level::ERROR || self.channels.iter().any(writes);
        let running = context.event_scope(event).and_then(Running::closest);
        if running.is_none() && !(is_written && self.lines == Lines::All) {
            return;
        }
        // Written before the entry is locked: what the application formats may log too.
        let field = |name| read(name, |reader| event.record(reader));
        let mut message = field("message").unwrap_or_default();
        if let Some(error) = field("error") {
            let separator = if message.is_empty() { "" } else { ": " };
            let _ = write!(message, "{separator}{error}");
        }
        let message = readable_message(&message).to_owned();
        let mut data = Data::default();
        if is_written && self.lines == Lines::All {
            event.record(&mut data);
        }
        let Data(fields) = data;
        let Some(running) = running else {
            self.queue
                .line(Line::outside(level_of(level), message, fields));
            return;
        };
        if level == Level::ERROR && !running.has_failed() {
            // The crate `log` gives its place in fields.
            let known =
                |known: Option<&str>, name| known.map(str::to_owned).or_else(|| field(name));
            let file = known(metadata.file(), "log.file").unwrap_or_default();
            let module = known(metadata.module_path(), "log.module_path").unwrap_or_default();
            let line = metadata.line().or_else(|| field("log.line")?.parse().ok());
            // Before the entry is locked too: it can wait for the names of the first error of the process.
            let site = Site::new(file, line.unwrap_or(0), module);
            running.update(|entry| entry.log_error(message.clone(), site));
        }
        if is_written {
            running.log(level_of(level), message, fields);
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_application_and_the_warnings_of_laravel_are_told() {
        for (file, level, is_laravel, expected) in [
            ("src/main.rs", Level::DEBUG, false, true),
            ("/srv/2026-12-25/src/a.rs", Level::INFO, false, true),
            ("app-2.0/src/v1.2.3.rs", Level::INFO, false, true),
            (
                "/build/shop-1.2.3/shared/src/lib.rs",
                Level::INFO,
                false,
                true,
            ),
            (
                "/cargo/registry/src/index/rustls-0.23.1/src/lib.rs",
                Level::WARN,
                false,
                false,
            ),
            // Nix, then a path that the compiler was told to change.
            (
                "/build/cargo-vendor-dir/rustls-0.23.1/src/lib.rs",
                Level::WARN,
                false,
                false,
            ),
            (
                "third-party/time-macros-0.2.0-rc.1/src/lib.rs",
                Level::WARN,
                false,
                false,
            ),
            (
                "/cargo/registry/src/index/laravel-rust-http-0.7.0/src/session.rs",
                Level::WARN,
                false,
                true,
            ),
            ("/nix/store/framework/src/http.rs", Level::INFO, true, false),
            ("/nix/store/framework/src/http.rs", Level::WARN, true, true),
        ] {
            assert_eq!(is_told(file, level, is_laravel), expected, "{file} {level}");
        }
    }

    #[test]
    fn what_writes_a_long_value_does_not_see_that_it_is_cut() {
        let mut text = Short::default();
        for _ in 0..=MAX_PLAIN {
            assert_eq!(text.write_str("a"), Ok(()));
        }
        assert!(text.is_cut);
        assert_eq!(text.value.len(), MAX_PLAIN);
    }
}
