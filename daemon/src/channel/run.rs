use std::sync::Arc;

use crate::json::Json;
use crate::supervisor::{PromptTurn, RunRecord, RunState, SupervisorError};

use super::ChannelState;
use super::routes::supervisor;

pub(crate) struct StartRequest<'a> {
    pub prompt: &'a str,
    pub bot_id: &'a str,
    pub origin_channel: Option<&'a str>,
    pub origin_ref: Option<String>,
    pub channel_record: Option<Json>,
    pub run_record: Option<RunRecordSpec>,
    pub private: Option<PrivateRequest>,
}

pub(crate) struct PrivateRequest {
    pub model: Option<String>,
    pub provider: Option<String>,
}

pub(crate) struct RunRecordSpec {
    pub source: &'static str,
    pub reason: &'static str,
    pub raw: Json,
}

pub(crate) type StartError = (u16, &'static str, String);

pub(crate) fn start_run(
    state: &Arc<ChannelState>,
    request: StartRequest<'_>,
) -> Result<String, StartError> {
    if let Some(active) = state.active_run() {
        return Err((409, "run_active", format!("run {active} is still active")));
    }
    let private = private_start(state, &request)?;
    let run = begin(state, &request, private)?;
    if let Some(record) = request.channel_record
        && let Err(error) = state.ingest.store().append_unmapped(
            &run.run_id,
            "hutch:channel",
            "channel message",
            record,
        )
    {
        return Err(fail_run(
            state,
            &run.run_id,
            format!("cannot record channel message: {error}"),
        ));
    }
    if let Some(record) = request.run_record
        && let Err(error) = state.ingest.store().append_unmapped(
            &run.run_id,
            record.source,
            record.reason,
            record.raw,
        )
    {
        return Err(fail_run(
            state,
            &run.run_id,
            format!("cannot record run origin: {error}"),
        ));
    }
    let Some(session) = run.session_id.clone() else {
        return Err(fail_run(
            state,
            &run.run_id,
            "session/new returned no sessionId".to_string(),
        ));
    };
    state.ingest.register(&run.run_id, &session);
    state.set_active(&run.run_id);
    let started = {
        let supervisor = supervisor(state).map_err(backend)?;
        supervisor.prompt(&run.run_id, request.prompt)
    };
    if let Err(error) = started {
        state.clear_active(&run.run_id);
        return Err(fail_run(state, &run.run_id, error.to_string()));
    }
    Ok(run.run_id)
}

fn private_start(
    state: &Arc<ChannelState>,
    request: &StartRequest<'_>,
) -> Result<Option<crate::private::PrivateStart>, StartError> {
    let private = match &request.private {
        Some(private) => Some(resolve_private(state, request.bot_id, private)?),
        None => None,
    };
    if private.is_some() && (request.channel_record.is_some() || request.run_record.is_some()) {
        return Err((
            400,
            "private_not_supported",
            "a private run cannot also write a channel or scheduler record".to_string(),
        ));
    }
    Ok(private)
}

fn resolve_private(
    state: &Arc<ChannelState>,
    bot_id: &str,
    request: &PrivateRequest,
) -> Result<crate::private::PrivateStart, StartError> {
    let config = state
        .config_cache
        .loaded(&state.app_data)
        .map_err(|message| (400, "private_config_unavailable", message))?;
    crate::private::resolve_choice_from(
        &config,
        bot_id,
        request.model.as_deref(),
        request.provider.as_deref(),
    )
    .map(|choice| choice.start())
    .map_err(|error| (400, error.code, error.message))
}

fn begin(
    state: &Arc<ChannelState>,
    request: &StartRequest<'_>,
    private: Option<crate::private::PrivateStart>,
) -> Result<RunRecord, StartError> {
    let mut turn = PromptTurn::new(request.prompt);
    turn.bot_id = request.bot_id.to_string();
    turn.private = private;
    turn.provider = state.provider.clone();
    turn.model = state.model.clone();
    turn.origin_channel = request.origin_channel.map(str::to_string);
    turn.origin_ref = request.origin_ref.clone();
    let mut supervisor = supervisor(state).map_err(backend)?;
    match supervisor.begin_run(turn) {
        Ok(run) => Ok(run),
        Err(SupervisorError::NotReady { state: daemon }) => Err((
            409,
            "engine_not_ready",
            format!("the engine is {}", daemon.as_str()),
        )),
        Err(error) => Err(backend(error.to_string())),
    }
}

fn fail_run(state: &Arc<ChannelState>, run_id: &str, message: String) -> StartError {
    if let Ok(supervisor) = supervisor(state) {
        supervisor.finish_run(run_id, RunState::Failed);
    }
    backend(message)
}

fn backend(message: String) -> StartError {
    (502, "backend_error", message)
}
