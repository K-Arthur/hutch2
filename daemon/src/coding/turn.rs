//! One prompt turn on a coding session: send `session/prompt`, stream updates
//! into the transcript store, enforce cancellation/timeouts and finalise the
//! run with a terminal `run.ended` record.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, RecvTimeoutError, TryRecvError};
use std::time::{Duration, Instant};

use crate::json::Json;

use super::events::TurnEvents;
use super::process::{Process, ProcessEvent};
use super::protocol;
use super::{CodingWorkspace, LiveSession, lock};

pub(crate) struct TurnStart {
    pub service: Arc<CodingWorkspace>,
    pub process: Arc<Process>,
    pub live: Arc<LiveSession>,
    pub receiver: Receiver<ProcessEvent>,
    pub engine_session_id: String,
    pub run_id: String,
    pub prompt: String,
    pub workspace: std::path::PathBuf,
    pub cancel: Arc<super::CancelState>,
}

pub(crate) enum Outcome {
    Prompt {
        stop_reason: String,
        detail: String,
    },
    Aborted {
        stop_reason: &'static str,
        source_ref: &'static str,
        detail: String,
    },
}

pub(crate) fn run(start: TurnStart) {
    let engine = start.process.engine.as_str().to_string();
    let mut events = TurnEvents::new(
        &start.run_id,
        &engine,
        &start.live.session_id,
        Arc::clone(&start.service.store),
    );
    start.service.attribution.bind_coding_principal(
        &start.process.principal_id,
        &start.run_id,
        "coding",
        &start.live.session_id,
    );
    let prompt = protocol::session_prompt_params(&start.engine_session_id, &start.prompt);
    let response = match start.process.send_request("session/prompt", prompt) {
        Ok(receiver) => receiver,
        Err(error) => {
            super::turn_finish::finish(
                &start,
                &mut events,
                Outcome::Aborted {
                    stop_reason: "error",
                    source_ref: "coding",
                    detail: error.message,
                },
            );
            return;
        }
    };
    let outcome = drive_turn(&start, &mut events, response);
    super::turn_finish::finish(&start, &mut events, outcome);
}

fn drive_turn(
    start: &TurnStart,
    events: &mut TurnEvents,
    response: Receiver<Result<Json, String>>,
) -> Outcome {
    let turn_timeout = Instant::now() + start.service.settings.turn_timeout;
    loop {
        if start.service.is_shutting_down() {
            return cancelled("daemon stopped");
        }
        if start.cancel.requested.load(Ordering::SeqCst)
            && !start.cancel.cancel_sent.swap(true, Ordering::SeqCst)
        {
            send_cancel(start);
        }
        if Instant::now() >= turn_timeout {
            send_cancel(start);
            return Outcome::Aborted {
                stop_reason: "error",
                source_ref: "coding",
                detail: "coding turn timed out before the prompt response".to_string(),
            };
        }
        if cancel_expired(start) {
            escalate(start);
            return cancelled("engine did not answer cancellation");
        }
        match response.try_recv() {
            Ok(Ok(result)) => {
                drain_notifications(events, &start.receiver);
                return prompt_outcome(start, &result);
            }
            Ok(Err(error)) => {
                drain_notifications(events, &start.receiver);
                return response_error(start, error);
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => {
                return closed(start, "prompt response channel closed");
            }
        }
        events.maybe_flush(false);
        match start.receiver.recv_timeout(Duration::from_millis(25)) {
            Ok(ProcessEvent::Notification { params }) => {
                if let Err(error) = events.handle_update(&params) {
                    return Outcome::Aborted {
                        stop_reason: "error",
                        source_ref: "coding",
                        detail: error.message,
                    };
                }
            }
            Ok(ProcessEvent::Closed { reason }) => return closed(start, &reason),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                return closed(start, "engine event stream closed");
            }
        }
    }
}

fn prompt_outcome(start: &TurnStart, result: &Json) -> Outcome {
    let stop = result
        .get("stopReason")
        .and_then(Json::as_str)
        .unwrap_or("error")
        .to_string();
    if start.cancel.requested.load(Ordering::SeqCst) {
        return cancelled("cancelled by the user");
    }
    match stop.as_str() {
        "end_turn" => Outcome::Prompt {
            stop_reason: "end_turn".to_string(),
            detail: String::new(),
        },
        "cancelled" => cancelled("cancelled by the engine"),
        other => Outcome::Aborted {
            stop_reason: "error",
            source_ref: "coding",
            detail: format!("engine stopped with reason {other}"),
        },
    }
}

fn response_error(start: &TurnStart, error: String) -> Outcome {
    if start.cancel.requested.load(Ordering::SeqCst) {
        return cancelled(&error);
    }
    let source_ref = if error.contains("process exited") {
        "supervisor:interrupted"
    } else {
        "coding"
    };
    Outcome::Aborted {
        stop_reason: "error",
        source_ref,
        detail: error,
    }
}

fn drain_notifications(events: &mut TurnEvents, receiver: &Receiver<ProcessEvent>) {
    while let Ok(event) = receiver.try_recv() {
        if let ProcessEvent::Notification { params } = event {
            let _ = events.handle_update(&params);
        }
    }
}

fn closed(start: &TurnStart, reason: &str) -> Outcome {
    if start.cancel.requested.load(Ordering::SeqCst) {
        return cancelled(reason);
    }
    Outcome::Aborted {
        stop_reason: "error",
        source_ref: "supervisor:interrupted",
        detail: reason.to_string(),
    }
}

fn cancelled(detail: &str) -> Outcome {
    Outcome::Aborted {
        stop_reason: "cancelled",
        source_ref: "coding",
        detail: detail.to_string(),
    }
}

fn send_cancel(start: &TurnStart) {
    let _ = start.process.send_request(
        "session/cancel",
        protocol::session_ref_params(&start.engine_session_id),
    );
    if let Some(turn) = lock(&start.live.active).as_ref()
        && let Ok(mut deadline) = turn.deadline.lock()
        && deadline.is_none()
    {
        *deadline = Some(Instant::now() + Duration::from_secs(5));
    }
}

fn cancel_expired(start: &TurnStart) -> bool {
    let guard = lock(&start.live.active);
    let Some(turn) = guard.as_ref() else {
        return false;
    };
    turn.deadline
        .lock()
        .map(|deadline| deadline.is_some_and(|instant| Instant::now() >= instant))
        .unwrap_or(false)
}

fn escalate(start: &TurnStart) {
    if let Ok(receiver) = start.process.send_request(
        "session/close",
        protocol::session_ref_params(&start.engine_session_id),
    ) {
        let _ = receiver.recv_timeout(start.service.settings.teardown_timeout);
    }
    let other_active = {
        let inner = lock(&start.service.inner);
        inner.live_sessions.values().any(|session| {
            session.session_id != start.live.session_id
                && session.process_key == start.live.process_key
                && lock(&session.active).is_some()
        })
    };
    if !other_active {
        start
            .process
            .shutdown(start.service.settings.teardown_timeout);
    }
}
