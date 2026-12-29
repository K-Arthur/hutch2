//! Idle session/process reaping and pool eviction.

use std::sync::Arc;
use std::time::Duration;

use crate::provider::proxy::Principal;

use super::error::CodingError;
use super::protocol;
use super::{CodingWorkspace, lock};

pub(crate) fn evict_session_slot(
    service: &Arc<CodingWorkspace>,
    process_key: &str,
    exclude_session: &str,
) -> Result<(), CodingError> {
    let mut candidates = Vec::new();
    {
        let inner = lock(&service.inner);
        let count = inner
            .live_sessions
            .values()
            .filter(|session| session.process_key == process_key)
            .count();
        if count < service.settings.max_sessions_per_process {
            return Ok(());
        }
        for session in inner.live_sessions.values() {
            if session.process_key != process_key || session.session_id == exclude_session {
                continue;
            }
            if lock(&session.active).is_some() {
                continue;
            }
            candidates.push((
                session.session_id.clone(),
                session
                    .last_used
                    .lock()
                    .map(|guard| guard.elapsed())
                    .unwrap_or_default(),
            ));
        }
    }
    candidates.sort_by_key(|(_, idle)| *idle);
    let Some((session_id, _)) = candidates.last().cloned() else {
        return Err(CodingError::new(
            "session_pool_full",
            "this engine process already holds the maximum number of active sessions",
        ));
    };
    close_live_session(service, &session_id);
    Ok(())
}

pub(crate) fn shutdown_key(service: &Arc<CodingWorkspace>, key_id: &str) {
    let process = lock(&service.inner).processes.remove(key_id);
    if let Some(process) = process {
        let principal = process.principal_id.clone();
        process.shutdown(service.settings.teardown_timeout);
        revoke_principal(service, &principal);
    }
}

pub(crate) fn close_live_session(service: &Arc<CodingWorkspace>, session_id: &str) {
    let live = lock(&service.inner).live_sessions.remove(session_id);
    let Some(live) = live else {
        return;
    };
    let process = lock(&service.inner)
        .processes
        .get(&live.process_key)
        .cloned();
    if let Some(process) = process
        && let Ok(receiver) = process.send_request(
            "session/close",
            protocol::session_ref_params(&live.engine_session_id),
        )
    {
        let _ = receiver.recv_timeout(Duration::from_secs(2));
    }
}

pub(crate) fn reap_idle(service: &Arc<CodingWorkspace>) {
    let idle_close = service.settings.idle_close;
    let mut close_sessions = Vec::new();
    let mut remove_processes = Vec::new();
    {
        let inner = lock(&service.inner);
        for session in inner.live_sessions.values() {
            let idle = session
                .last_used
                .lock()
                .map(|guard| guard.elapsed())
                .unwrap_or_default();
            let active = lock(&session.active).is_some();
            if !active && idle >= idle_close {
                close_sessions.push(session.session_id.clone());
            }
        }
        for (key_id, process) in &inner.processes {
            let has_sessions = inner
                .live_sessions
                .values()
                .any(|session| session.process_key == *key_id);
            if !has_sessions && process.idle_for() >= idle_close {
                remove_processes.push((key_id.clone(), Arc::clone(process)));
            }
        }
    }
    for session_id in close_sessions {
        close_live_session(service, &session_id);
    }
    for (key_id, process) in remove_processes {
        let still_has_sessions = lock(&service.inner)
            .live_sessions
            .values()
            .any(|session| session.process_key == key_id);
        if still_has_sessions {
            continue;
        }
        lock(&service.inner).processes.remove(&key_id);
        let principal = process.principal_id.clone();
        process.shutdown(service.settings.teardown_timeout);
        revoke_principal(service, &principal);
    }
}

pub(crate) fn reap_all(service: &CodingWorkspace) {
    let processes = {
        let mut inner = lock(&service.inner);
        inner.live_sessions.clear();
        std::mem::take(&mut inner.processes)
    };
    for (_, process) in processes {
        let principal = process.principal_id.clone();
        process.shutdown(service.settings.teardown_timeout);
        revoke_principal(service, &principal);
    }
}

pub(crate) fn revoke_principal(service: &CodingWorkspace, principal_id: &str) {
    service
        .attribution
        .revoke(&Principal::Run(principal_id.to_string()));
}
