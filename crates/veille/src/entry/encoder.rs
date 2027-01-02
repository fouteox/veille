use super::{Detail, Entry, Finished, Query, QueryKey, Subject, label::Label, log::Log, micros};
use crate::masking::{self, Text};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
};
use veille_protocol::{
    Event, Kind, MAX_DETAIL_LABEL, MAX_ENTRY, MAX_EVENT, MAX_LABEL, MAX_MESSAGE, MAX_NAME,
    REPEATED, flag,
};

/// Masked queries that a thread keeps.
pub(super) const MAX_KNOWN_QUERIES: usize = 512;

/// Where the entries of this process come from, which is sent with them.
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
        frames.push(frame, MAX_ENTRY);
        frames
    }

    /// Nothing changes when there is not enough room.
    pub fn push(&mut self, frame: Option<Vec<u8>>, max_bytes: usize) -> bool {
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

impl Origin {
    /// Masks and encodes an entry with its details, then the errors that it reported before its last one.
    pub fn encode(&self, finished: Finished) -> Vec<Frames> {
        let (last, earlier) = finished.split();
        std::iter::once(&last)
            .chain(earlier.iter().rev())
            .map(|finished| self.frames(finished))
            .collect()
    }

    fn frames(&self, finished: &Finished) -> Frames {
        let Finished {
            entry,
            status,
            duration,
            log,
        } = finished;
        let report = entry.failures.first();
        let report = report.map(|known| known.failure.report(self, entry.workflow()));
        let lines = self.lines(entry, log);
        let labels = entry.trace.kept.then(|| entry.labels());
        let details = labels
            .as_ref()
            .map_or_default(|labels| entry.details(labels, lines.bytes.len()));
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
            queue: name(&masking::queue(&entry.queue)),
            server: name(&self.server),
            release: name(&self.release),
            ..entry.event(entry.kind, entry.start_us)
        };
        let mut frames = Frames::one(event.encode());
        for others in [lines, details] {
            frames.bytes.extend_from_slice(&others.bytes);
            frames.count += others.count;
        }
        frames
    }

    /// The lines of the log come before the queries, which can fill the entry.
    fn lines(&self, entry: &Entry, log: &Log) -> Frames {
        let mut frames = Frames::default();
        let mut known = Known::default();
        for line in log.lines() {
            let label = Label::of(&masking::message(&line.message, &self.root), MAX_MESSAGE);
            let event = Event {
                status: line.level,
                ..entry.detail_event(Kind::Log, line.start_us, &label, &mut known)
            };
            frames.push(event.encode(), MAX_ENTRY);
        }
        frames
    }
}

/// The keys of the labels already sent in an entry. After that, their key is enough.
type Known = HashSet<u64>;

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

    /// A detail, without its status and its duration.
    fn detail_event(&self, kind: Kind, start_us: u64, label: &Label, known: &mut Known) -> Event {
        Event {
            key: label.key,
            flags: flag::KEPT | flag::DETAIL | label.flags,
            label: if known.insert(label.key) {
                label.text.clone()
            } else {
                String::new()
            },
            ..self.event(kind, start_us)
        }
    }

    /// Room is left for the entry itself, whatever its texts, and for what is already `taken`.
    fn details(&self, labels: &[Label], taken: usize) -> Frames {
        let mut frames = Frames::default();
        let mut known = Known::default();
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
                ..self.detail_event(kind, *start_us, label, &mut known)
            };
            if !frames.push(event.encode(), MAX_ENTRY - MAX_EVENT - taken) {
                break;
            }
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
            if masking::is_laravel(&place) {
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

/// The labels of the last queries. Masking one takes longer than all the rest, and an application always runs the same.
#[derive(Default)]
pub(super) struct KnownQueries(pub HashMap<QueryKey, Label>);

impl KnownQueries {
    pub fn label(&mut self, query: &Query) -> Label {
        if self.0.len() >= MAX_KNOWN_QUERIES && !self.0.contains_key(&query.key) {
            self.0.clear();
        }
        let label = self.0.entry(query.key).or_insert_with(|| {
            Label::of(&masking::sql(&query.sql, query.driver), MAX_DETAIL_LABEL)
        });
        label.clone()
    }
}

impl Query {
    fn label(&self) -> Label {
        thread_local! {
            static KNOWN: RefCell<KnownQueries> = RefCell::default();
        }
        KNOWN.with_borrow_mut(|known| known.label(self))
    }
}

fn host_label(host: &str) -> Label {
    Label::of(&Text::line(&masking::host(host), usize::MAX), MAX_NAME)
}
