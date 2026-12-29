use std::sync::Arc;

use crate::json::Json;
use crate::persistent::{PersistentRun, VerificationPlan};
use crate::provider::{CapabilityNeeds, Difficulty, RunRequest, routing};
use crate::supervisor::{ConversationSession, PromptTurn, RunRecord, RunState, SupervisorError};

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
    pub persistent: Option<bool>,
    pub verification: Option<VerificationPlan>,
    /// Set for a conversation turn: its session is kept and reused, and
    /// `seed` goes ahead of the prompt when a new session had to open.
    pub conversation: Option<ConversationTurn>,
}

pub(crate) struct ConversationTurn {
    pub conversation_id: String,
    pub known_session: Option<String>,
    pub seed: Option<String>,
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
    start_run_record(state, request).map(|run| run.run_id)
}

/// As `start_run`, returning the run with how its session was opened.
pub(crate) fn start_run_record(
    state: &Arc<ChannelState>,
    request: StartRequest<'_>,
) -> Result<RunRecord, StartError> {
    if request.conversation.is_some()
        && (request.private.is_some() || request.persistent == Some(true))
    {
        return Err((
            400,
            "private_not_supported",
            "a conversation turn cannot be private or Persistent".to_string(),
        ));
    }
    let persistent = persistent_start(state, &request)?;
    let private = private_start(state, &request)?;
    if private.is_some() && persistent.is_some() {
        return Err((
            400,
            "private_persistent_not_supported",
            "private runs cannot use Persistent mode".to_string(),
        ));
    }
    let run = begin(state, &request, private, persistent)?;
    record_origins(state, &run.run_id, &request)?;
    let Some(session) = run.session_id.clone() else {
        return Err(fail_run(
            state,
            &run.run_id,
            "session/new returned no sessionId".to_string(),
        ));
    };
    state.ingest.register(&run.run_id, &session);
    state.set_active(&run.run_id);
    let prompt = seeded_prompt(&request, &run);
    let started = {
        let supervisor = supervisor(state).map_err(backend)?;
        supervisor.prompt(&run.run_id, &prompt)
    };
    if let Err(error) = started {
        state.clear_active(&run.run_id);
        return Err(fail_run(state, &run.run_id, error.to_string()));
    }
    Ok(run)
}

/// A conversation that already has history but needed a new engine session
/// sends its last messages ahead of the new one, so the agent keeps context.
fn seeded_prompt(request: &StartRequest<'_>, run: &RunRecord) -> String {
    let fresh = run
        .opening
        .as_ref()
        .is_some_and(|opening| opening.method == "new");
    match request
        .conversation
        .as_ref()
        .and_then(|turn| turn.seed.as_deref())
    {
        Some(seed) if fresh => format!("{seed}{}", request.prompt),
        _ => request.prompt.to_string(),
    }
}

fn record_origins(
    state: &Arc<ChannelState>,
    run_id: &str,
    request: &StartRequest<'_>,
) -> Result<(), StartError> {
    if let Some(record) = request.channel_record.as_ref()
        && let Err(error) = state.ingest.store().append_unmapped(
            run_id,
            "hutch:channel",
            "channel message",
            record.clone(),
        )
    {
        return Err(fail_run(
            state,
            run_id,
            format!("cannot record channel message: {error}"),
        ));
    }
    if let Some(record) = request.run_record.as_ref()
        && let Err(error) = state.ingest.store().append_unmapped(
            run_id,
            record.source,
            record.reason,
            record.raw.clone(),
        )
    {
        return Err(fail_run(
            state,
            run_id,
            format!("cannot record run origin: {error}"),
        ));
    }
    Ok(())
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
    persistent: Option<PersistentRun>,
) -> Result<RunRecord, StartError> {
    let (provider, model, chain) = match &private {
        Some(start) => (
            start.pinned.provider_id.clone(),
            start.pinned.model_id.clone(),
            vec![start.pinned.model_id.clone()],
        ),
        None => route_metadata(state, request.bot_id, request.prompt, persistent.is_some())
            .unwrap_or_else(|| (state.provider.clone(), state.model.clone(), Vec::new())),
    };
    let mut turn = PromptTurn::new(request.prompt);
    turn.bot_id = request.bot_id.to_string();
    turn.private = private;
    turn.provider = provider;
    turn.model = model;
    turn.routing_chain = chain;
    turn.origin_channel = request.origin_channel.map(str::to_string);
    turn.origin_ref = request.origin_ref.clone();
    turn.persistent = persistent;
    turn.conversation = request
        .conversation
        .as_ref()
        .map(|item| ConversationSession {
            conversation_id: item.conversation_id.clone(),
            known_session: item.known_session.clone(),
        });
    let mut supervisor = supervisor(state).map_err(backend)?;
    match supervisor.begin_run(turn) {
        Ok(run) => Ok(run),
        Err(SupervisorError::NotReady { state: daemon }) => Err((
            409,
            "engine_not_ready",
            format!("the engine is {}", daemon.as_str()),
        )),
        Err(SupervisorError::Agent { code, message }) => Err((agent_status(code), code, message)),
        Err(error) => Err(backend(error.to_string())),
    }
}

fn agent_status(code: &str) -> u16 {
    match code {
        "unknown_bot" => 404,
        "agent_config_invalid" | "agent_state_unreadable" => 500,
        _ => 409,
    }
}

fn persistent_start(
    state: &Arc<ChannelState>,
    request: &StartRequest<'_>,
) -> Result<Option<PersistentRun>, StartError> {
    let config = state.config_cache.loaded(&state.app_data).ok();
    let bot_persistent = config
        .as_ref()
        .and_then(|config| config.router.bots.get(request.bot_id))
        .is_some_and(|choice| choice.persistent);
    let persistent = request.persistent.unwrap_or(bot_persistent);
    if !persistent {
        return Ok(None);
    }
    if request.private.is_some() {
        return Err((
            400,
            "private_persistent_not_supported",
            "private runs cannot use Persistent mode".to_string(),
        ));
    }
    let config = config.ok_or_else(|| {
        (
            400,
            "persistent_not_supported",
            "provider configuration is unavailable for a Persistent run".to_string(),
        )
    })?;
    let policy = state.policy.files();
    let mut route_request = RunRequest::new(request.prompt);
    route_request.bot_id = request.bot_id.to_string();
    route_request.difficulty = Difficulty::Standard;
    route_request.needs = CapabilityNeeds {
        tools: true,
        streaming: true,
        persistent: true,
        ..CapabilityNeeds::default()
    };
    let decision = routing::resolve_route(&config, &policy, &state.store, &route_request)
        .map_err(|message| (400, "persistent_not_supported", message))?;
    if !decision.provider.provider.kind.supports_responses_api() {
        return Err((
            400,
            "persistent_not_supported",
            format!(
                "provider {} does not offer a Responses API route for Persistent mode",
                decision.provider.provider.id
            ),
        ));
    }
    decision
        .model
        .persistent_reason()
        .map_err(|reason| (400, "persistent_not_supported", reason))?;
    Ok(Some(PersistentRun {
        verification: request.verification.clone().unwrap_or_default(),
        state_chaining: decision.model.persistent_state_chaining().to_string(),
        store: decision.model.persistent_store_allowed(),
    }))
}

/// The route the provider proxy will take for this run, for the run's
/// metadata before the first model call. A failure here leaves the CLI
/// defaults in place; the proxy still resolves and records the real route.
fn route_metadata(
    state: &Arc<ChannelState>,
    bot_id: &str,
    prompt: &str,
    persistent: bool,
) -> Option<(String, String, Vec<String>)> {
    let config = state.config_cache.loaded(&state.app_data).ok()?;
    let policy = state.policy.files();
    let mut request = RunRequest::new(prompt);
    request.bot_id = bot_id.to_string();
    request.difficulty = Difficulty::Standard;
    request.needs = CapabilityNeeds {
        persistent,
        ..CapabilityNeeds::default()
    };
    let decision = routing::resolve_route(
        config.as_ref(),
        policy.as_ref(),
        state.store.as_ref(),
        &request,
    )
    .ok()?;
    Some((
        decision.provider.provider.id,
        decision.model.id,
        decision.fallback_chain,
    ))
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
