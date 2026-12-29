//! Session open/close, mode changes and real ACP probes.

use std::sync::Arc;

use crate::json::Json;

use super::CodingWorkspace;
use super::caps::SessionOptions;
use super::engine::EngineId;
use super::error::CodingError;
use super::pool;
use super::process::Process;
use super::protocol;
use super::runtime::CreateSessionRequest;
use super::runtime_live::ensure_live_session;
use super::selections::{self, Selection};

pub(crate) fn open_engine_session(
    service: &Arc<CodingWorkspace>,
    process: &Arc<Process>,
    engine: EngineId,
    request: &CreateSessionRequest,
    workspace: &std::path::Path,
) -> Result<(String, SessionOptions, Selection), CodingError> {
    let receiver = process.send_request(
        "session/new",
        protocol::session_new_params(workspace, Vec::new()),
    )?;
    let result = pool::wait_reply(receiver, service.settings.start_timeout, "session/new")?;
    let Some(session_id) = result
        .get("sessionId")
        .and_then(Json::as_str)
        .map(str::to_string)
    else {
        return Err(CodingError::backend("session/new returned no sessionId"));
    };
    let mut options = SessionOptions::parse(&result);
    let selection = match selections::apply(
        process,
        engine,
        &session_id,
        &mut options,
        request.model.as_deref(),
        request.effort.as_deref(),
        request.mode.as_deref(),
        service.settings.start_timeout,
    ) {
        Ok(selection) => selection,
        Err(error) => {
            close_engine_session(service, process, &session_id);
            return Err(error);
        }
    };
    Ok((session_id, options, selection))
}

pub(crate) fn close_engine_session(
    service: &CodingWorkspace,
    process: &Arc<Process>,
    session_id: &str,
) {
    if let Ok(receiver) =
        process.send_request("session/close", protocol::session_ref_params(session_id))
    {
        let _ = receiver.recv_timeout(service.settings.teardown_timeout);
    }
}

pub(crate) fn set_session_mode(
    service: &Arc<CodingWorkspace>,
    session_id: &str,
    mode: &str,
) -> Result<Json, CodingError> {
    let record = service
        .sessions
        .get(session_id)
        .ok_or_else(|| CodingError::new("session_not_found", "coding session not found"))?;
    let engine = EngineId::parse(&record.engine)?;
    let logical = selections::normalize_mode(engine, Some(mode))?;
    let (live, process) = ensure_live_session(service, &record)?;
    let mut options = super::caps::SessionOptions::from_stored(&record.options);
    selections::apply(
        &process,
        engine,
        &live.engine_session_id,
        &mut options,
        None,
        None,
        Some(&logical),
        service.settings.start_timeout,
    )?;
    service
        .sessions
        .update(session_id, &service.store, |item| {
            item.mode = Some(logical.clone());
            item.options = options.to_json();
        })?;
    super::views::session_view(service, session_id)
}

pub(crate) fn probe_engine(
    service: &Arc<CodingWorkspace>,
    engine: EngineId,
) -> Result<Json, CodingError> {
    super::probe::probe_engine(service, engine)
}
