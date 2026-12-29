//! Prompt turns, cancellation and server request handling.
use super::error::CodingError;
use super::permission::{self, PermissionDecision};
use super::process::Process;
use super::protocol;
use super::runtime_live::ensure_live_session;
use super::turn::{self, TurnStart};
use super::{CodingWorkspace, lock};
use crate::json::Json;
use crate::store::RunStart;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

pub(crate) fn send_message(
    service: &Arc<CodingWorkspace>,
    session_id: &str,
    prompt: &str,
) -> Result<Json, CodingError> {
    let text = validate_prompt(prompt)?;
    let record = service
        .sessions
        .get(session_id)
        .ok_or_else(|| CodingError::new("session_not_found", "coding session not found"))?;
    let (live, process) = ensure_live_session(service, &record)?;
    let (run_id, cancel) = open_turn(service, session_id, &record, &live, text)?;
    let receiver = process.subscribe(&live.engine_session_id);
    let start = TurnStart {
        service: Arc::clone(service),
        process,
        live,
        receiver,
        engine_session_id: record.engine_session_id.clone(),
        run_id: run_id.clone(),
        prompt: text.to_string(),
        workspace: std::path::PathBuf::from(&record.workspace),
        cancel,
    };
    let handle = std::thread::spawn(move || turn::run(start));
    let mut joins = lock(&service.turn_joins);
    joins.retain(|join| !join.is_finished());
    joins.push(handle);
    Ok(run_json(service, &run_id, session_id))
}
fn validate_prompt(prompt: &str) -> Result<&str, CodingError> {
    let text = prompt.trim();
    if text.is_empty() {
        return Err(CodingError::invalid("prompt must not be empty"));
    }
    if text.len() > 128 * 1024 {
        return Err(CodingError::invalid("prompt is larger than 128 KiB"));
    }
    Ok(text)
}
fn open_turn(
    service: &CodingWorkspace,
    session_id: &str,
    record: &crate::coding::SessionRecord,
    live: &super::LiveSession,
    text: &str,
) -> Result<(String, Arc<super::CancelState>), CodingError> {
    let run_id = service.next_id("run");
    let cancel = Arc::new(super::CancelState {
        requested: std::sync::atomic::AtomicBool::new(false),
        cancel_sent: std::sync::atomic::AtomicBool::new(false),
    });
    {
        let mut guard = lock(&live.active);
        if guard.is_some() {
            return Err(CodingError::new(
                "session_busy",
                "this coding session is already answering a prompt",
            ));
        }
        let start = turn_run_start(service, session_id, record, &run_id, text);
        service
            .store
            .start_run(start)
            .map_err(|error| CodingError::backend(error.to_string()))?;
        *guard = Some(super::ActiveTurn {
            run_id: run_id.clone(),
            deadline: std::sync::Mutex::new(None),
        });
    }
    lock(&service.inner).active_runs.insert(
        run_id.clone(),
        (session_id.to_string(), Arc::clone(&cancel)),
    );
    let title = record
        .title
        .clone()
        .or_else(|| Some(title_from_prompt(text)));
    service
        .sessions
        .update(session_id, &service.store, |item| {
            if item.first_run_id.is_none() {
                item.first_run_id = Some(run_id.clone());
            }
            item.last_run_id = Some(run_id.clone());
            item.title = title;
        })?;
    Ok((run_id, cancel))
}
fn turn_run_start(
    service: &CodingWorkspace,
    session_id: &str,
    record: &crate::coding::SessionRecord,
    run_id: &str,
    text: &str,
) -> RunStart {
    RunStart {
        run_id: run_id.to_string(),
        session_id: Some(session_id.to_string()),
        prompt: text.to_string(),
        bot_id: "coding".to_string(),
        backend: record.engine.clone(),
        provider: record.provider.clone().unwrap_or_default(),
        model: record.model.clone().unwrap_or_default(),
        routing_chain: Vec::new(),
        routing_index: 0,
        turn: crate::coding::checks::session_run_count(service, session_id) + 1,
        occurred_at: crate::time::now_rfc3339(),
    }
}
fn run_json(service: &CodingWorkspace, run_id: &str, session_id: &str) -> Json {
    let mut run = service
        .store
        .run(run_id)
        .ok()
        .flatten()
        .map(|detail| detail.run.to_json())
        .unwrap_or_else(|| Json::object(vec![("id", Json::string(run_id))]));
    if let Json::Object(entries) = &mut run {
        entries.push(("coding_session_id".to_string(), Json::string(session_id)));
    }
    run
}
fn title_from_prompt(prompt: &str) -> String {
    let line = prompt.lines().next().unwrap_or(prompt).trim();
    if line.chars().count() > 80 {
        line.chars().take(79).collect::<String>() + "…"
    } else {
        line.to_string()
    }
}
pub(crate) fn cancel_run(service: &CodingWorkspace, run_id: &str) -> bool {
    let found = lock(&service.inner).active_runs.get(run_id).cloned();
    let Some((session_id, cancel)) = found else {
        return false;
    };
    cancel.requested.store(true, Ordering::SeqCst);
    if let Some(live) = lock(&service.inner).live_sessions.get(&session_id).cloned()
        && let Some(turn) = lock(&live.active).as_ref()
        && let Ok(mut deadline) = turn.deadline.lock()
    {
        *deadline = Some(Instant::now() + Duration::from_secs(5));
    }
    true
}
pub(crate) fn cancel_session(
    service: &Arc<CodingWorkspace>,
    session_id: &str,
) -> Result<Json, CodingError> {
    let record = service
        .sessions
        .get(session_id)
        .ok_or_else(|| CodingError::new("session_not_found", "coding session not found"))?;
    let active_run = active_run_for_session(service, session_id);
    let Some(run_id) = active_run else {
        return Ok(Json::object(vec![
            ("cancelled", Json::from(false)),
            ("run_id", Json::from(record.last_run_id)),
            ("session_id", Json::string(session_id)),
        ]));
    };
    let cancelled = cancel_run(service, &run_id);
    Ok(Json::object(vec![
        ("cancelled", Json::from(cancelled)),
        ("run_id", Json::string(&run_id)),
        ("session_id", Json::string(session_id)),
    ]))
}
fn active_run_for_session(service: &CodingWorkspace, session_id: &str) -> Option<String> {
    let inner = lock(&service.inner);
    if let Some(live) = inner.live_sessions.get(session_id)
        && let Some(turn) = lock(&live.active).as_ref()
    {
        return Some(turn.run_id.clone());
    }
    inner
        .active_runs
        .iter()
        .find(|(_, (session, _))| session == session_id)
        .map(|(run_id, _)| run_id.clone())
}
pub(crate) fn handle_server_request(
    service: &Arc<CodingWorkspace>,
    process: Arc<Process>,
    id: Json,
    method: String,
    params: Json,
) {
    if method != "session/request_permission" {
        let response =
            protocol::error_response_value(&id, -32601, &format!("unsupported method {method}"));
        let _ = process.send_response(&response);
        return;
    }
    let Some(engine_session) = protocol::session_id_from(&params).map(str::to_string) else {
        let response = protocol::permission_response(&id, &params, false);
        let _ = process.send_response(&response);
        return;
    };
    let active = active_permission_scope(service, &engine_session);
    let Some((run_id, workspace)) = active else {
        let response = protocol::permission_response(&id, &params, false);
        let _ = process.send_response(&response);
        return;
    };
    let (_input, decision) = permission::execute_permission(
        &service.policy,
        &service.store,
        &service.shutdown,
        &run_id,
        &workspace,
        &params,
    );
    let allow = matches!(decision, PermissionDecision::Allow);
    let response = protocol::permission_response(&id, &params, allow);
    if let Err(error) = process.send_response(&response) {
        eprintln!("hutch coding: cannot answer permission: {}", error.message);
    }
}
fn active_permission_scope(
    service: &CodingWorkspace,
    engine_session_id: &str,
) -> Option<(String, std::path::PathBuf)> {
    let inner = lock(&service.inner);
    for live in inner.live_sessions.values() {
        if live.engine_session_id != engine_session_id {
            continue;
        }
        let active = lock(&live.active);
        if let Some(turn) = active.as_ref() {
            return Some((turn.run_id.clone(), live.workspace.clone()));
        }
    }
    None
}
