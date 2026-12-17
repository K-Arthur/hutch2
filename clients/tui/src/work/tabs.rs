use std::collections::HashMap;

pub const MAX_CLOSED_TABS: usize = 25;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClosedTab {
    pub id: String,
    pub index: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TabState {
    pub open: Vec<String>,
    pub closed: Vec<ClosedTab>,
    pub seen_runs: HashMap<String, String>,
}

impl TabState {
    pub fn remember(&mut self, id: &str) {
        if id.is_empty() || id.starts_with("private:") || self.open.iter().any(|tab| tab == id) {
            return;
        }
        self.open.push(id.to_string());
    }

    pub fn close(&mut self, id: &str, active: bool) -> Option<String> {
        let index = self.open.iter().position(|tab| tab == id)?;
        self.open.remove(index);
        self.closed.retain(|entry| entry.id != id);
        self.closed.push(ClosedTab {
            id: id.to_string(),
            index,
        });
        if self.closed.len() > MAX_CLOSED_TABS {
            let excess = self.closed.len() - MAX_CLOSED_TABS;
            self.closed.drain(..excess);
        }
        if !active {
            return None;
        }
        self.open
            .get(index)
            .or_else(|| {
                index
                    .checked_sub(1)
                    .and_then(|before| self.open.get(before))
            })
            .cloned()
    }

    pub fn reopen(&mut self, available: impl Fn(&str) -> bool) -> Option<String> {
        while let Some(entry) = self.closed.pop() {
            if self.open.iter().any(|tab| tab == &entry.id) {
                continue;
            }
            if !available(&entry.id) {
                continue;
            }
            let index = entry.index.min(self.open.len());
            self.open.insert(index, entry.id.clone());
            return Some(entry.id);
        }
        None
    }

    pub fn seen(&self, id: &str) -> Option<&str> {
        self.seen_runs.get(id).map(String::as_str)
    }

    pub fn mark_seen(&mut self, id: &str, run_id: Option<&str>) {
        if let Some(run_id) = run_id {
            self.seen_runs.insert(id.to_string(), run_id.to_string());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_tabs_are_never_recorded_and_closed_tabs_reopen_at_their_slot() {
        let mut state = TabState::default();
        state.remember("main");
        state.remember("job-1");
        state.remember("private:secret");
        state.remember("job-1");
        assert_eq!(state.open, vec!["main", "job-1"]);
        let next = state.close("job-1", true);
        assert_eq!(next.as_deref(), Some("main"));
        let reopened = state.reopen(|id| id == "job-1");
        assert_eq!(reopened.as_deref(), Some("job-1"));
        assert_eq!(state.open, vec!["main", "job-1"]);
    }
}
