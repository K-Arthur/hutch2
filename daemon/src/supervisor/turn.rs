use std::sync::Arc;
use std::time::Duration;

use crate::json::Json;
use crate::store::Store;

use super::runtime::{self, Shared, lock, persist_locked};
use super::state::RunState;
use super::{InboundObserver, PromptTurn, Supervisor, SupervisorError};

impl Supervisor {
    pub fn store(&self) -> Arc<Store> {
        Arc::clone(&self.shared.store)
    }

    pub fn scrubber(&self) -> Arc<crate::scrub::SecretScrubber> {
        self.shared.policy.scrubber()
    }

    pub fn app_data(&self) -> std::path::PathBuf {
        self.shared.config.app_data.clone()
    }

    pub fn push(&self) -> Arc<crate::push::PushService> {
        Arc::clone(&self.shared.push)
    }

    pub fn set_inbound_observer(&self, observer: Option<InboundObserver>) {
        self.shared.set_inbound_observer(observer);
    }

    pub fn prompt(&self, run_id: &str, prompt: &str) -> Result<(), SupervisorError> {
        start(Arc::clone(&self.shared), run_id, prompt)
    }

    pub fn cancel_run(&self, run_id: &str) -> Result<(), SupervisorError> {
        self.shared.persistent.cancel(run_id);
        self.shared.attribution.cancel(run_id);
        if self
            .coding_cancel(run_id)
            .map_err(|error| SupervisorError::Coding {
                message: error.message,
            })?
        {
            return Ok(());
        }
        cancel(&self.shared, run_id)
    }

    pub fn finish_run(&self, run_id: &str, state: RunState) {
        {
            let mut inner = lock(&self.shared.inner);
            inner.run_finished(run_id, state);
            persist_locked(&self.shared, &mut inner);
        }
        self.shared.persistent.finish(run_id);
        self.shared.changed.notify_all();
        finish_private(&self.shared, run_id, state);
        withdraw_for_run(&self.shared, run_id);
        super::sessions::release_run(&self.shared, run_id);
    }
}

pub(super) const TURN_TIMEOUT: Duration = Duration::from_secs(3_600);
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
        if let Some(plan) = shared.persistent.plan(&run_id) {
            super::persistent::run(shared, run_id, session, prompt, plan);
            return;
        }
        let params = Json::object(vec![
            ("sessionId", Json::string(&session)),
            ("prompt", Json::string(&prompt)),
        ]);
        let result = runtime::request(&shared, "session/prompt", params, TURN_TIMEOUT);
        let state = match &result {
            Ok(value) => finish_state(value.get("stopReason").and_then(Json::as_str)),
            Err(error) => {
                let message = if shared.private.is_private(&run_id) {
                    format!("prompt for {run_id} ended early")
                } else {
                    format!("prompt for {run_id} ended early: {error}")
                };
                shared.log.note(&message);
                RunState::Failed
            }
        };
        complete_run(&shared, &run_id, state);
    });
    Ok(())
}

pub(super) fn complete_run(shared: &Arc<Shared>, run_id: &str, state: RunState) {
    {
        let mut inner = lock(&shared.inner);
        inner.run_finished(run_id, state);
        persist_locked(shared, &mut inner);
    }
    shared.persistent.finish(run_id);
    shared.changed.notify_all();
    finish_private(shared, run_id, state);
    withdraw_for_run(shared, run_id);
    super::sessions::release_run(shared, run_id);
}

fn finish_private(shared: &Arc<Shared>, run_id: &str, state: RunState) {
    let (terminal, reason) = match state {
        RunState::Completed => (crate::private::PrivateState::Completed, Some("end_turn")),
        RunState::Cancelled => (crate::private::PrivateState::Cancelled, Some("cancelled")),
        RunState::Interrupted => (crate::private::PrivateState::Interrupted, Some("error")),
        RunState::Failed => (crate::private::PrivateState::Failed, Some("error")),
        RunState::Starting | RunState::Running => return,
    };
    shared.private.finish(run_id, terminal, reason);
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

pub(crate) fn store_start(
    shared: &Arc<Shared>,
    run_id: &str,
    turn: &PromptTurn,
    session_id: Option<String>,
    occurred_at: &str,
) -> Result<(), SupervisorError> {
    let start = crate::store::RunStart {
        run_id: run_id.to_string(),
        session_id,
        prompt: turn.prompt.clone(),
        bot_id: turn.bot_id.clone(),
        backend: "zeroclaw".to_string(),
        provider: turn.provider.clone(),
        model: turn.model.clone(),
        routing_chain: turn.routing_chain.clone(),
        routing_index: turn.routing_index,
        turn: turn.turn,
        occurred_at: occurred_at.to_string(),
    };
    let source = match (&turn.origin_ref, &turn.origin_channel) {
        (Some(origin), _) => origin.clone(),
        (None, Some(channel)) => format!("channel:{channel}"),
        (None, None) => "supervisor".to_string(),
    };
    let stored = match &turn.persistent {
        Some(persistent) => shared.store.start_run_with_extras(
            start,
            &source,
            "persistent",
            Some(persistent.start_json()),
        ),
        None => shared.store.start_run_from(start, &source),
    };
    stored
        .map(|_| ())
        .map_err(|error| SupervisorError::Store(error.to_string()))
}
