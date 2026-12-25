use std::{collections::VecDeque, sync::Arc};
use veille_protocol::MAX_LOG_LINES;

/// A line that the application wrote to its log.
pub(super) struct Line {
    /// Among those of [`veille_protocol::level`].
    pub level: u16,
    pub message: String,
    pub start_us: u64,
}

/// The last lines of a log, which its copies share.
#[derive(Clone, Default)]
pub(super) struct Log(VecDeque<Arc<Line>>);

impl Log {
    pub fn push(&mut self, line: Line) {
        if self.0.len() == MAX_LOG_LINES {
            self.0.pop_front();
        }
        self.0.push_back(Arc::new(line));
    }

    pub fn lines(&self) -> impl ExactSizeIterator<Item = &Line> {
        self.0.iter().map(Arc::as_ref)
    }

    /// About what it holds in memory.
    pub fn weight(&self) -> usize {
        self.lines()
            .map(|line| size_of::<Line>() + line.message.len())
            .sum()
    }
}
