use super::{Detail, Entry, Finished, Query, Subject, failure::Report, label::Label, micros};
use crate::masking::{self, Text};
use std::collections::{HashMap, HashSet};
use veille_protocol::{Event, Kind, MAX_DETAIL_LABEL, MAX_EVENT, MAX_LABEL, MAX_NAME, flag};

const MAX_BYTES: usize = 128 << 10;
/// From this many executions, a query says which line runs it. The server uses the same threshold.
const REPEATED: u32 = 5;

/// Where the entries of this process come from.
#[derive(Default)]
pub(crate) struct Origin {
    pub server: String,
    pub release: String,
    /// Folder of the application, removed from the messages.
    pub root: String,
    pub masks_messages: bool,
}

/// Frames that leave together, each after its length.
#[derive(Default)]
pub(crate) struct Frames {
    pub bytes: Vec<u8>,
    pub count: u32,
}

impl Frames {
    pub fn one(frame: Option<Vec<u8>>) -> Self {
        let mut frames = Self::default();
        frames.push(frame, MAX_BYTES);
        frames
    }

    /// Nothing changes when there is not enough room.
    fn push(&mut self, frame: Option<Vec<u8>>, max_bytes: usize) -> bool {
        let Some(frame) = frame else {
            return false;
        };
        let Ok(length) = u16::try_from(frame.len()) else {
            return false;
        };
        let fits = self.bytes.len() + 2 + frame.len() <= max_bytes;
        if fits {
            self.bytes.extend_from_slice(&length.to_be_bytes());
            self.bytes.extend_from_slice(&frame);
            self.count += 1;
        }
        fits
    }
}

/// Masks and encodes the entries of the application.
pub(crate) struct Encoder {
    origin: Origin,
}

impl Encoder {
    pub fn new(origin: Origin) -> Self {
        Self { origin }
    }

    /// The entry with its details, then the errors that it reported before its last one.
    pub fn encode(&self, finished: Finished) -> Vec<Frames> {
        let (last, earlier) = finished.split();
        let mut known = HashSet::new();
        let mut reports = Vec::new();
        // In a loop, the errors with the same stack are the same error: the last one is kept.
        for finished in std::iter::once(last).chain(earlier.into_iter().rev()) {
            let failure = finished.entry.failures.first();
            let report = failure.map(|(failure, _)| failure.report(&self.origin));
            let is_new = report
                .as_ref()
                .is_none_or(|report| known.insert((report.class.clone(), report.stack.clone())));
            if is_new {
                reports.push(self.frames(&finished, report));
            }
        }
        reports
    }

    fn frames(&self, finished: &Finished, report: Option<Report>) -> Frames {
        let Finished {
            entry,
            status,
            duration,
        } = finished;
        let labels = entry.trace.kept.then(|| entry.labels());
        let details = labels
            .as_ref()
            .map_or_default(|labels| entry.details(labels));
        let all = entry.query_count.saturating_add(entry.http_count);
        let is_missing_details = entry.trace.kept && details.count < all;
        let label = if entry.label.is_empty() {
            "[unknown]"
        } else {
            &entry.label
        };
        let label = Label::of(&Text::line(label, usize::MAX), MAX_LABEL);
        let repeated = entry.most_repeated(labels.as_deref());
        let flags = [
            (flag::KEPT, entry.trace.kept),
            (flag::EXCEPTION, report.is_some()),
            (flag::MISSING_DETAILS, is_missing_details),
            (
                flag::CUT_TEXT,
                report.as_ref().is_some_and(|report| report.is_cut),
            ),
        ];
        let flags = flags.iter().filter(|(_, is_set)| *is_set);
        let report = report.unwrap_or_default();
        let name = |text: &str| Text::line(text, MAX_NAME).value;
        let event = Event {
            status: *status,
            duration_us: micros(*duration).try_into().unwrap_or(u32::MAX),
            flags: flags.fold(entry.flags | label.flags, |flags, (flag, _)| flags | flag),
            key: label.key,
            label: label.text,
            query_count: entry.query_count,
            query_us: micros(entry.query_time),
            repeat_max: repeated.count,
            repeat_key: repeated.key,
            repeat_location: name(&repeated.location),
            http_count: entry.http_count,
            http_us: micros(entry.http_time),
            attempt: entry.attempt,
            user: entry.trace.user,
            exception_class: report.class,
            message: report.message,
            stack: report.stack,
            queue: name(&entry.queue),
            server: name(&self.origin.server),
            release: name(&self.origin.release),
            ..entry.event(entry.kind, entry.start_us)
        };
        let mut frames = Frames::one(event.encode());
        frames.bytes.extend_from_slice(&details.bytes);
        frames.count += details.count;
        frames
    }
}

/// The query that an entry ran the most.
#[derive(Default)]
struct Repeated {
    count: u32,
    key: u64,
    location: String,
}

impl Entry {
    /// What an entry and its details have in common.
    fn event(&self, kind: Kind, start_us: u64) -> Event {
        Event {
            kind,
            start_us,
            trace_id: self.trace.id,
            entry_id: self.id,
            sample_percent: self.trace.sample_percent,
            ..Event::default()
        }
    }

    fn labels(&self) -> Vec<Label> {
        self.queries.iter().map(Query::label).collect()
    }

    /// Room is left for the entry itself, whatever its texts.
    fn details(&self, labels: &[Label]) -> Frames {
        let mut frames = Frames::default();
        let mut known = HashSet::new();
        let mut hosts = HashMap::new();
        for detail in &self.details {
            let Detail {
                subject,
                status,
                start_us,
                duration,
            } = detail;
            let (kind, label) = match subject {
                Subject::Query(index) => (Kind::Query, labels.get(*index)),
                Subject::Host(host) => {
                    let label = hosts.entry(host).or_insert_with(|| host_label(host));
                    (Kind::Http, Some(&*label))
                }
            };
            let Some(label) = label else {
                continue;
            };
            let event = Event {
                status: *status,
                duration_us: micros(*duration).try_into().unwrap_or(u32::MAX),
                key: label.key,
                flags: flag::KEPT | flag::DETAIL | label.flags,
                // A label is sent once per entry. After that, its key is enough.
                label: if known.contains(&label.key) {
                    String::new()
                } else {
                    label.text.clone()
                },
                ..self.event(kind, *start_us)
            };
            if !frames.push(event.encode(), MAX_BYTES - MAX_EVENT) {
                break;
            }
            known.insert(label.key);
        }
        frames
    }

    /// Two SQL texts may differ only by their values. Without details, masking them all to tell is not worth it.
    fn most_repeated(&self, labels: Option<&[Label]>) -> Repeated {
        let mut counts = HashMap::<u64, u32>::new();
        let key = |index: usize| {
            labels
                .and_then(|labels| labels.get(index))
                .map(|label| label.key)
        };
        let mut queries = Vec::new();
        for (index, query) in self.queries.iter().enumerate() {
            let place = masking::caller(query.location);
            // Laravel repeats its own queries, for its cache or its sessions: nobody can fix it.
            if place.starts_with("vendor/laravel-rust") {
                continue;
            }
            let group = key(index).unwrap_or(index as u64);
            *counts.entry(group).or_default() += query.count;
            queries.push((group, query, place));
        }
        // In the event of a tie, the first one.
        let most = queries
            .into_iter()
            .rev()
            .max_by_key(|(group, ..)| counts.get(group));
        most.map_or_else(Repeated::default, |(group, query, place)| {
            let count = counts.get(&group).copied().unwrap_or(1);
            let has_line = count >= REPEATED && masking::is_application(&place);
            Repeated {
                count,
                key: labels.map_or_else(|| query.label().key, |_| group),
                location: if has_line { place } else { String::new() },
            }
        })
    }
}

impl Query {
    /// Masking is slow, so it is done once and only on demand.
    fn label(&self) -> Label {
        Label::of(&masking::sql(&self.sql, self.driver), MAX_DETAIL_LABEL)
    }
}

fn host_label(host: &str) -> Label {
    Label::of(&Text::line(&masking::host(host), usize::MAX), MAX_NAME)
}
