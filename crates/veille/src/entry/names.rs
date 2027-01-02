use std::collections::{HashMap, HashSet};

/// The schedules of each name. One that has several takes that of each task, which could hide another.
#[derive(Default)]
pub(crate) struct TaskNames(HashMap<String, HashSet<String>>);

impl TaskNames {
    pub fn add(&mut self, name: String, schedule: String) {
        self.0.entry(name).or_default().insert(schedule);
    }

    /// Leaves the name of an entry that is not a task, which has no schedule.
    pub fn of(&self, name: String, schedule: &str) -> String {
        let schedules = self.0.get(&name).map_or(0, HashSet::len);
        if schedules > 1 && !schedule.is_empty() {
            return format!("{name} ({schedule})");
        }
        name
    }
}
