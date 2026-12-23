//! Private run mode: the run's content never reaches the transcript store.
//! The registry holds the live run, its stream events and its approvals in
//! memory; the only persisted record is the run's cost.

mod approval;
mod cost;
mod model;
mod run;

pub use cost::record_private_cost;
pub use model::{ChoiceError, PrivateChoice, preview_json, resolve_choice, resolve_choice_from};
pub use run::PrivateState;

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard};

use crate::json::Json;
use crate::policy::Approval;
use crate::provider::routing::PinnedRoute;
use crate::store::{RunDetail, Store, Total, run_total};
use crate::time::{now_rfc3339, unix_millis};

use run::PrivateRun;

#[derive(Clone, Debug)]
pub struct PrivateStart {
    pub pinned: PinnedRoute,
    pub provider_name: String,
    pub local: bool,
}

#[derive(Clone, Debug)]
pub struct PrivateSnapshot {
    pub run_id: String,
    pub session_id: Option<String>,
    pub bot_id: String,
    pub provider_id: String,
    pub provider_name: String,
    pub model: String,
    pub local: bool,
    pub prompt: Option<String>,
    pub state: PrivateState,
    pub stop_reason: Option<String>,
    pub started_at: String,
    pub ended_at: Option<String>,
}

pub struct PrivateRuns {
    inner: Mutex<State>,
    changed: Condvar,
    counter: AtomicU64,
}

#[derive(Default)]
struct State {
    runs: HashMap<String, PrivateRun>,
    approvals: HashMap<String, Approval>,
    generation: u64,
}

impl Default for PrivateRuns {
    fn default() -> Self {
        Self::new()
    }
}

impl PrivateRuns {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(State::default()),
            changed: Condvar::new(),
            counter: AtomicU64::new(1),
        }
    }

    pub fn mint_run_id(&self) -> String {
        let counter = self.counter.fetch_add(1, Ordering::SeqCst);
        format!("private-{}-{counter}", unix_millis())
    }

    pub fn mint_approval_id(&self) -> String {
        let counter = self.counter.fetch_add(1, Ordering::SeqCst);
        format!("private-approval-{}-{counter}", unix_millis())
    }

    pub fn begin(
        &self,
        run_id: &str,
        session_id: Option<String>,
        bot_id: &str,
        prompt: &str,
        start: &PrivateStart,
    ) {
        let mut state = self.lock();
        state.runs.insert(
            run_id.to_string(),
            PrivateRun {
                run_id: run_id.to_string(),
                session_id,
                bot_id: bot_id.to_string(),
                provider_id: start.pinned.provider_id.clone(),
                provider_name: start.provider_name.clone(),
                model: start.pinned.model_id.clone(),
                local: start.local,
                prompt: Some(prompt.to_string()),
                state: PrivateState::Running,
                stop_reason: None,
                started_at: now_rfc3339(),
                ended_at: None,
                events: Vec::new(),
                next_event: 1,
            },
        );
    }

    pub fn is_private(&self, run_id: &str) -> bool {
        self.lock().runs.contains_key(run_id)
    }

    pub fn has_active(&self) -> bool {
        self.lock().runs.values().any(|run| !run.state.terminal())
    }

    pub fn is_terminal(&self, run_id: &str) -> bool {
        self.lock()
            .runs
            .get(run_id)
            .map(|run| run.state.terminal())
            .unwrap_or(true)
    }

    pub fn snapshot(&self, run_id: &str) -> Option<PrivateSnapshot> {
        let state = self.lock();
        let run = state.runs.get(run_id)?;
        Some(PrivateSnapshot {
            run_id: run.run_id.clone(),
            session_id: run.session_id.clone(),
            bot_id: run.bot_id.clone(),
            provider_id: run.provider_id.clone(),
            provider_name: run.provider_name.clone(),
            model: run.model.clone(),
            local: run.local,
            prompt: run.prompt.clone(),
            state: run.state,
            stop_reason: run.stop_reason.clone(),
            started_at: run.started_at.clone(),
            ended_at: run.ended_at.clone(),
        })
    }

    pub fn push_event(&self, run_id: &str, message: &Json) {
        let mut state = self.lock();
        let Some(run) = state.runs.get_mut(run_id) else {
            return;
        };
        if run.state.terminal() {
            return;
        }
        let seq = run.next_event;
        run.next_event += 1;
        run.events
            .push((seq, run::event_record(run_id, seq, message)));
        state.generation = state.generation.wrapping_add(1);
        drop(state);
        self.changed.notify_all();
    }

    /// Wake waiters without a state change, for example on daemon shutdown.
    pub fn wake(&self) {
        self.changed.notify_all();
    }

    pub fn events_since(&self, run_id: &str, after: u64) -> Vec<(u64, Json)> {
        let state = self.lock();
        let Some(run) = state.runs.get(run_id) else {
            return Vec::new();
        };
        run.events
            .iter()
            .filter(|(seq, _)| *seq > after)
            .cloned()
            .collect()
    }

    pub fn finish_from_stop(&self, run_id: &str, stop_reason: &str) {
        let (terminal, mapped) = match stop_reason {
            "end_turn" => (PrivateState::Completed, "end_turn"),
            "cancelled" => (PrivateState::Cancelled, "cancelled"),
            "timeout" => (PrivateState::Failed, "timeout"),
            "budget_exhausted" => (PrivateState::Failed, "budget_exhausted"),
            "policy_denied" => (PrivateState::Failed, "policy_denied"),
            _ => (PrivateState::Failed, "error"),
        };
        self.finish(run_id, terminal, Some(mapped));
    }

    pub fn finish(&self, run_id: &str, terminal: PrivateState, stop_reason: Option<&str>) {
        let changed = {
            let mut state = self.lock();
            let Some(run) = state.runs.get_mut(run_id) else {
                return;
            };
            if run.state.terminal() {
                return;
            }
            run.state = terminal;
            run.stop_reason = stop_reason.map(str::to_string);
            run.ended_at = Some(now_rfc3339());
            run.prompt = None;
            run.events.clear();
            let pending: Vec<String> = state
                .approvals
                .values()
                .filter(|approval| approval.run_id == run_id && approval.is_pending())
                .map(|approval| approval.id.clone())
                .collect();
            for id in pending {
                if let Some(approval) = state.approvals.get_mut(&id) {
                    approval::withdraw(approval, "run ended before a decision");
                }
            }
            state
                .approvals
                .retain(|_, approval| approval.run_id != run_id);
            state.generation = state.generation.wrapping_add(1);
            true
        };
        if changed {
            self.changed.notify_all();
        }
    }

    pub fn state_json(&self, run_id: &str) -> Json {
        let state = self.lock();
        let Some(run) = state.runs.get(run_id) else {
            return Json::object(vec![
                ("run_id", Json::string(run_id)),
                ("state", Json::string("unreachable")),
                ("terminal", Json::from(false)),
                ("pending_approval_id", Json::Null),
            ]);
        };
        Json::object(vec![
            ("run_id", Json::string(run_id)),
            ("state", Json::string(run.state.as_str())),
            ("terminal", Json::from(run.state.terminal())),
            (
                "pending_approval_id",
                Json::from(Self::pending_approval(&state, run_id)),
            ),
        ])
    }

    pub fn run_view(&self, run_id: &str, store: &Store) -> Result<Option<Json>, String> {
        let total = self.total(store, run_id)?;
        let state = self.lock();
        let Some(run) = state.runs.get(run_id) else {
            return Ok(None);
        };
        let pending = Self::pending_approval(&state, run_id);
        Ok(Some(run::view(run, total, pending).to_json()))
    }

    pub fn detail(&self, run_id: &str, store: &Store) -> Result<Option<RunDetail>, String> {
        let total = self.total(store, run_id)?;
        let state = self.lock();
        let Some(run) = state.runs.get(run_id) else {
            return Ok(None);
        };
        let pending = Self::pending_approval(&state, run_id);
        Ok(Some(run::detail(run, total, pending)))
    }

    fn total(&self, store: &Store, run_id: &str) -> Result<Total, String> {
        let records = store.records().map_err(|error| error.to_string())?;
        Ok(run_total(&records, run_id))
    }

    fn pending_approval(state: &State, run_id: &str) -> Option<String> {
        state
            .approvals
            .values()
            .filter(|approval| approval.run_id == run_id && approval.is_pending())
            .map(|approval| approval.id.clone())
            .next()
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        match self.inner.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        }
    }
}
