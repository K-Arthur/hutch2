use std::sync::Arc;
use std::time::Duration;

use crate::json::Json;
use crate::store::Store;

use super::runtime::{self, Shared, lock, persist_locked};
use super::state::RunState;
use super::{InboundObserver, Supervisor, SupervisorError};

impl Supervisor {
    pub fn store(&self) -> Arc<Store> {
        Arc::clone(&self.shared.store)
    }

    pub fn app_data(&self) -> std::path::PathBuf {
        self.shared.config.app_data.clone()
    }

    pub fn set_inbound_observer(&self, observer: Option<InboundObserver>) {
        self.shared.set_inbound_observer(observer);
    }

    pub fn prompt(&self, run_id: &str, prompt: &str) -> Result<(), SupervisorError> {
        start(Arc::clone(&self.shared), run_id, prompt)
    }

    pub fn cancel_run(&self, run_id: &str) -> Result<(), SupervisorError> {
        cancel(&self.shared, run_id)
    }

    pub fn finish_run(&self, run_id: &str, state: RunState) {
        {
            let mut inner = lock(&self.shared.inner);
            inner.run_finished(run_id, state);
            persist_locked(&self.shared, &mut inner);
        }
        self.shared.changed.notify_all();
        withdraw_for_run(&self.shared, run_id);
    }
}

const TURN_TIMEOUT: Duration = Duration::from_secs(3_600);
const CANCEL_TIMEOUT: Duration = Duration::from_secs(5);

pub(crate) fn start(
    shared: Arc<Shared>,
    run_id: &str,
    prompt: &str,
) -> Result<(), SupervisorError> {
    let session = session_for(&shared, run_id)?;
    let run_id = run_id.to_string();
    let prompt = prompt.to_string();
    std::thread::spawn(move || {
        let params = Json::object(vec![
            ("sessionId", Json::string(&session)),
            ("prompt", Json::string(&prompt)),
        ]);
        let result = runtime::request(&shared, "session/prompt", params, TURN_TIMEOUT);
        let state = match &result {
            Ok(value) => finish_state(value.get("stopReason").and_then(Json::as_str)),
            Err(error) => {
                shared
                    .log
                    .note(&format!("prompt for {run_id} ended early: {error}"));
                RunState::Failed
            }
        };
        {
            let mut inner = lock(&shared.inner);
            inner.run_finished(&run_id, state);
            persist_locked(&shared, &mut inner);
        }
        shared.changed.notify_all();
        withdraw_for_run(&shared, &run_id);
    });
    Ok(())
}

fn withdraw_for_run(shared: &Arc<Shared>, run_id: &str) {
    if let Err(error) = shared
        .policy
        .withdraw_run(run_id, "run ended before a decision")
    {
        shared
            .log
            .note(&format!("approval withdrawal for {run_id}: {error}"));
    }
}

pub(crate) fn cancel(shared: &Arc<Shared>, run_id: &str) -> Result<(), SupervisorError> {
    let session = session_for(shared, run_id)?;
    let params = Json::object(vec![("sessionId", Json::string(&session))]);
    runtime::request(shared, "session/cancel", params, CANCEL_TIMEOUT)
        .map(|_| ())
        .map_err(|error| SupervisorError::Acp {
            message: error.to_string(),
        })
}

fn session_for(shared: &Arc<Shared>, run_id: &str) -> Result<String, SupervisorError> {
    let state = lock(&shared.inner);
    state
        .runs
        .iter()
        .find(|run| run.run_id == run_id)
        .and_then(|run| run.session_id.clone())
        .ok_or_else(|| SupervisorError::State(format!("run {run_id} has no ACP session")))
}

fn finish_state(stop_reason: Option<&str>) -> RunState {
    match stop_reason {
        Some("end_turn") => RunState::Completed,
        Some("cancelled") => RunState::Cancelled,
        _ => RunState::Failed,
    }
}
