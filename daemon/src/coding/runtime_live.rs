//! Session restoration and live process mapping.

use std::sync::Arc;
use std::time::Instant;

use crate::json::Json;

use super::caps::SessionOptions;
use super::engine::{AuthMode, EngineId, ModelSource};
use super::error::CodingError;
use super::pool;
use super::process::Process;
use super::protocol;
use super::selections;
use super::session::SessionRecord;
use super::{CodingWorkspace, ProcessKey, lock};

pub(crate) fn resume_session(
    service: &Arc<CodingWorkspace>,
    session_id: &str,
) -> Result<Json, CodingError> {
    let record = service
        .sessions
        .get(session_id)
        .ok_or_else(|| CodingError::new("session_not_found", "coding session not found"))?;
    ensure_live_session(service, &record)?;
    let updated = service
        .sessions
        .update(session_id, &service.store, |item| {
            item.updated_at = crate::time::now_rfc3339();
        })?;
    let _ = updated;
    super::views::session_view(service, session_id)
}

pub(crate) fn ensure_live_session(
    service: &Arc<CodingWorkspace>,
    record: &SessionRecord,
) -> Result<(Arc<super::LiveSession>, Arc<Process>), CodingError> {
    if let Some((live, process)) = existing_live(service, &record.session_id) {
        let _ = live
            .last_used
            .lock()
            .map(|mut guard| *guard = Instant::now());
        process.touch();
        return Ok((live, process));
    }
    let (engine, key) = live_key(record)?;
    let workspace = key.workspace.clone();
    let key_id = key.id();
    let process = pool::ensure_process(service, &key)?;
    pool::evict_session_slot(service, &key_id, &record.session_id)?;
    validate_load(&process)?;
    let receiver = process.send_request(
        "session/load",
        protocol::session_load_params(&workspace, &record.engine_session_id, Vec::new()),
    )?;
    let result = pool::wait_reply(receiver, service.settings.start_timeout, "session/load")?;
    let mut options = SessionOptions::parse(&result);
    selections::apply(
        &process,
        engine,
        &record.engine_session_id,
        &mut options,
        record.model.as_deref(),
        record.effort.as_deref(),
        record.mode.as_deref(),
        service.settings.start_timeout,
    )?;
    let live = Arc::new(super::LiveSession {
        session_id: record.session_id.clone(),
        engine_session_id: record.engine_session_id.clone(),
        process_key: key_id,
        workspace,
        active: std::sync::Mutex::new(None),
        last_used: std::sync::Mutex::new(Instant::now()),
    });
    lock(&service.inner)
        .live_sessions
        .insert(record.session_id.clone(), Arc::clone(&live));
    Ok((live, process))
}

fn live_key(record: &SessionRecord) -> Result<(EngineId, ProcessKey), CodingError> {
    let engine = EngineId::parse(&record.engine)?;
    let auth_mode = AuthMode::parse(&record.auth_mode).ok_or_else(|| {
        CodingError::invalid(format!(
            "session has unknown auth mode {}",
            record.auth_mode
        ))
    })?;
    let model_source = ModelSource::parse(&record.model_source).ok_or_else(|| {
        CodingError::invalid(format!(
            "session has unknown model source {}",
            record.model_source
        ))
    })?;
    let workspace = std::path::PathBuf::from(&record.workspace);
    if !workspace.is_dir() {
        return Err(CodingError::new(
            "workspace_missing",
            format!("workspace {} is no longer available", workspace.display()),
        ));
    }
    Ok((
        engine,
        ProcessKey {
            engine,
            workspace,
            auth_mode,
            model_source,
            trusted: record.trusted,
        },
    ))
}

fn validate_load(process: &Process) -> Result<(), CodingError> {
    let caps = process
        .capabilities()
        .ok_or_else(|| CodingError::backend("engine capabilities were not negotiated"))?;
    if caps.load_session {
        Ok(())
    } else {
        Err(CodingError::new(
            "unsupported_capability",
            "engine does not support session/load, so the session cannot be restored",
        ))
    }
}

fn existing_live(
    service: &Arc<CodingWorkspace>,
    session_id: &str,
) -> Option<(Arc<super::LiveSession>, Arc<Process>)> {
    let live = lock(&service.inner)
        .live_sessions
        .get(session_id)
        .cloned()?;
    let process = lock(&service.inner)
        .processes
        .get(&live.process_key)
        .cloned()?;
    if process.is_alive() {
        Some((live, process))
    } else {
        lock(&service.inner).live_sessions.remove(session_id);
        None
    }
}
