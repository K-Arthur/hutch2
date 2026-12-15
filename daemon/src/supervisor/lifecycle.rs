use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::thread;
use std::time::{Duration, Instant};

use super::acp;
use super::install::{self, UpdateReceipt};
use super::runtime::{
    self, Shared, kill_current, lock, persist_locked, request, spawn_child_locked,
    wait_for_child_gone,
};
use super::state::{DaemonState, FailureKind, IntendedState, RunRecord};
use super::{Pin, PromptTurn, StopReceipt, SupervisorError};
use crate::time::unix_millis;

pub(crate) fn spawn_health_thread(shared: Arc<Shared>) {
    thread::spawn(move || {
        let step = Duration::from_millis(50);
        let mut elapsed = Duration::ZERO;
        loop {
            if shared.shutdown.load(Ordering::SeqCst) {
                break;
            }
            if elapsed >= shared.config.health_interval {
                health_pulse(&shared);
                elapsed = Duration::ZERO;
            }
            thread::sleep(step);
            elapsed += step;
        }
    });
}

fn health_pulse(shared: &Arc<Shared>) {
    let Ok(_guard) = shared.operation.try_lock() else {
        return;
    };
    let ready = {
        let state = lock(&shared.inner);
        state.daemon == DaemonState::Ready && state.intended == IntendedState::Running
    };
    if !ready {
        return;
    }
    if let Err(error) = health_check_locked(shared) {
        shared.log.note(&format!("health check: {error}"));
    }
}

pub(crate) fn health_check_locked(shared: &Arc<Shared>) -> Result<Duration, SupervisorError> {
    let ready = {
        let state = lock(&shared.inner);
        state.daemon == DaemonState::Ready && state.intended == IntendedState::Running
    };
    if !ready {
        let state = lock(&shared.inner).daemon;
        return Err(SupervisorError::NotReady { state });
    }
    let started = Instant::now();
    match request(
        shared,
        "initialize",
        acp::initialize_params(),
        shared.config.health_timeout,
    ) {
        Ok(_) => Ok(started.elapsed()),
        Err(error) => {
            let message = format!("health check failed: {error}");
            let tail = shared.log.tail(shared.config.log_tail_lines);
            {
                let mut state = lock(&shared.inner);
                state.health_failed(message.clone(), tail);
                persist_locked(shared, &mut state);
            }
            shared.changed.notify_all();
            shared.log.note(&message);
            kill_current(shared, None);
            Err(SupervisorError::Acp { message })
        }
    }
}

pub(crate) fn stop_locked(shared: &Arc<Shared>) -> Result<StopReceipt, SupervisorError> {
    if let Err(error) = shared.policy.withdraw_all("daemon stopped") {
        shared
            .log
            .note(&format!("approval withdrawal on stop: {error}"));
    }
    let daemon = lock(&shared.inner).daemon;
    let has_child = lock(&shared.current).is_some();
    if daemon == DaemonState::Stopped && !has_child {
        return Ok(StopReceipt { was_running: false });
    }
    if daemon == DaemonState::Failed && !has_child {
        finish_stopped(shared);
        return Ok(StopReceipt { was_running: false });
    }
    let was_running = matches!(
        daemon,
        DaemonState::Ready
            | DaemonState::Starting
            | DaemonState::Restarting
            | DaemonState::Stopping
    );
    let session = begin_stopping(shared);
    if let Some(session) = session {
        let _ = request(
            shared,
            "session/stop",
            acp::session_stop_params(&session),
            Duration::from_millis(500),
        );
    }
    let current = lock(&shared.current).clone();
    if let Some(current) = current {
        stop_child(shared, current)?;
    }
    finish_stopped(shared);
    Ok(StopReceipt { was_running })
}

fn begin_stopping(shared: &Arc<Shared>) -> Option<String> {
    let session = {
        let state = lock(&shared.inner);
        state.active_run().and_then(|run| run.session_id.clone())
    };
    {
        let mut state = lock(&shared.inner);
        state.request_stop();
        persist_locked(shared, &mut state);
    }
    shared.changed.notify_all();
    shared.log.note("stopping");
    session
}

fn stop_child(shared: &Arc<Shared>, current: runtime::CurrentChild) -> Result<(), SupervisorError> {
    let _ = current.writer.send(runtime::WriterCommand::Close);
    let mut gone = wait_for_child_gone(shared, current.generation, shared.config.stop_grace);
    if !gone {
        {
            let mut child = lock(&current.child);
            let _ = child.kill();
        }
        gone = wait_for_child_gone(shared, current.generation, shared.config.stop_grace);
    }
    if gone {
        return Ok(());
    }
    let message = "daemon did not exit after SIGKILL".to_string();
    {
        let mut state = lock(&shared.inner);
        state.fail(
            FailureKind::StopFailed,
            message.clone(),
            shared.log.tail(shared.config.log_tail_lines),
        );
        persist_locked(shared, &mut state);
    }
    shared.changed.notify_all();
    Err(SupervisorError::StopFailed { message })
}

fn finish_stopped(shared: &Arc<Shared>) {
    {
        let mut state = lock(&shared.inner);
        state.mark_stopped();
        persist_locked(shared, &mut state);
    }
    shared.changed.notify_all();
    shared.log.note("stopped");
}

pub(crate) fn begin_run_locked(
    shared: &Arc<Shared>,
    turn: PromptTurn,
) -> Result<RunRecord, SupervisorError> {
    let ready = {
        let state = lock(&shared.inner);
        state.daemon == DaemonState::Ready && state.intended == IntendedState::Running
    };
    if !ready {
        let state = lock(&shared.inner).daemon;
        return Err(SupervisorError::NotReady { state });
    }
    let run_id = format!(
        "run-{}-{}",
        unix_millis(),
        shared.run_counter.fetch_add(1, Ordering::SeqCst)
    );
    shared.attribution.clear();
    let occurred_at = crate::time::now_rfc3339();
    let index = {
        let mut state = lock(&shared.inner);
        state.begin_run(run_id.clone());
        persist_locked(shared, &mut state);
        state.runs.len() - 1
    };
    let session = open_acp_session(shared, &run_id, &turn, &occurred_at, index)?;
    let record = {
        let mut state = lock(&shared.inner);
        state.run_opened(index, session);
        persist_locked(shared, &mut state);
        state.runs.get(index).cloned()
    };
    shared.changed.notify_all();
    let record = record.ok_or_else(|| SupervisorError::State("run disappeared".to_string()))?;
    shared.attribution.set(&run_id, &turn.bot_id);
    Ok(record)
}

fn open_acp_session(
    shared: &Arc<Shared>,
    run_id: &str,
    turn: &PromptTurn,
    occurred_at: &str,
    index: usize,
) -> Result<String, SupervisorError> {
    let result = request(
        shared,
        "session/new",
        acp::session_new_params("default"),
        shared.config.start_timeout,
    );
    let session = match result {
        Ok(result) => acp::session_id(&result),
        Err(error) => {
            let message = format!("session/new failed: {error}");
            if let Err(store) = store_start(shared, run_id, turn, None, occurred_at) {
                eprintln!("hutch supervisor: {store}");
            }
            fail_run(shared, index, message.clone());
            return Err(SupervisorError::Acp { message });
        }
    };
    if let Err(error) = store_start(shared, run_id, turn, session.clone(), occurred_at) {
        fail_run(shared, index, error.to_string());
        return Err(error);
    }
    session.ok_or_else(|| {
        let message = "session/new returned no sessionId".to_string();
        fail_run(shared, index, message.clone());
        SupervisorError::Acp { message }
    })
}

fn store_start(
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
    let stored = match &turn.origin_channel {
        Some(channel) => shared
            .store
            .start_run_from(start, &format!("channel:{channel}")),
        None => shared.store.start_run(start),
    };
    stored
        .map(|_| ())
        .map_err(|error| SupervisorError::Store(error.to_string()))
}

fn fail_run(shared: &Arc<Shared>, index: usize, message: String) {
    let mut state = lock(&shared.inner);
    state.run_failed(index, message);
    persist_locked(shared, &mut state);
    drop(state);
    shared.changed.notify_all();
}

pub(crate) fn update_locked(
    shared: &Arc<Shared>,
    source: &Path,
    pin: &Pin,
) -> Result<UpdateReceipt, SupervisorError> {
    pin.verify(source).map_err(SupervisorError::from)?;
    let old_record = install::read_installed(&shared.config.app_data)?
        .ok_or_else(|| SupervisorError::Install("no installed ZeroClaw to update".to_string()))?;
    let old_pin = old_record.active.clone();
    let old_previous = old_record.previous.clone();
    let has_child = lock(&shared.current).is_some();
    let was_running = has_child || {
        let state = lock(&shared.inner);
        matches!(
            state.daemon,
            DaemonState::Ready
                | DaemonState::Starting
                | DaemonState::Restarting
                | DaemonState::Stopping
        )
    };
    let new_record = install::install_binary(&shared.config.app_data, source, pin)?;
    apply_installed(shared, new_record);
    shared.log.note(&format!(
        "update installed ZeroClaw {} ({})",
        pin.version,
        pin.short_commit()
    ));
    if was_running {
        stop_locked(shared)?;
    }
    match spawn_child_locked(shared, true) {
        Ok(receipt) => {
            if !was_running {
                let _ = stop_locked(shared);
            }
            Ok(UpdateReceipt {
                active: pin.clone(),
                previous: Some(old_pin),
                rolled_back: false,
                reason: None,
                ready_latency_ms: Some(receipt.start_to_ready_ms),
                follow_up: install::follow_up_note(),
            })
        }
        Err(error) => rollback_update(
            shared,
            old_record,
            old_pin,
            old_previous,
            was_running,
            error,
        ),
    }
}

fn apply_installed(shared: &Arc<Shared>, record: install::InstalledRecord) {
    {
        let mut state = lock(&shared.inner);
        state.installed = Some(record);
        persist_locked(shared, &mut state);
    }
    shared.changed.notify_all();
}

fn rollback_update(
    shared: &Arc<Shared>,
    old_record: install::InstalledRecord,
    old_pin: Pin,
    old_previous: Option<Pin>,
    was_running: bool,
    error: SupervisorError,
) -> Result<UpdateReceipt, SupervisorError> {
    let _ = stop_locked(shared);
    install::write_installed(&shared.config.app_data, &old_record)?;
    apply_installed(shared, old_record);
    shared
        .log
        .note(&format!("update failed; rolled back: {error}"));
    let ready_latency = if was_running {
        restart_previous(shared, &error)?
    } else {
        None
    };
    Ok(UpdateReceipt {
        active: old_pin,
        previous: old_previous,
        rolled_back: true,
        reason: Some(error.to_string()),
        ready_latency_ms: ready_latency,
        follow_up: install::follow_up_note(),
    })
}

fn restart_previous(
    shared: &Arc<Shared>,
    update_error: &SupervisorError,
) -> Result<Option<u64>, SupervisorError> {
    match spawn_child_locked(shared, true) {
        Ok(receipt) => Ok(Some(receipt.start_to_ready_ms)),
        Err(rollback_error) => {
            let message =
                format!("update failed ({update_error}); rollback start failed: {rollback_error}");
            {
                let mut state = lock(&shared.inner);
                state.fail(
                    FailureKind::UpdateFailed,
                    message.clone(),
                    shared.log.tail(shared.config.log_tail_lines),
                );
                persist_locked(shared, &mut state);
            }
            shared.changed.notify_all();
            Err(SupervisorError::Install(message))
        }
    }
}
