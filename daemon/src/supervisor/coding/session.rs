use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use crate::json::Json;
use crate::provider::proxy::Principal;
use crate::store::{TerminalRun, TerminalState};
use crate::supervisor::coding::diff::snapshot;
use crate::supervisor::coding::finalize::{self, FinalizeInput};
use crate::supervisor::coding::gate::{self, GateDecision};
use crate::supervisor::coding::permission::{self, OutsideProposal};
use crate::supervisor::coding::process::{self, AcpChild, Active, TurnEnd};
use crate::supervisor::coding::protocol;
use crate::supervisor::coding::record;
use crate::supervisor::coding::trace::{
    PromptOutcome, TraceAction, TraceMetadata, TraceRecorder, map_stop_reason,
};
use crate::supervisor::coding::{CodingError, LaneContext};
use crate::time::now_rfc3339;

pub use crate::supervisor::coding::process::{Control, Spawned, StartPayload, Started};

pub fn spawn(context: Arc<LaneContext>, payload: StartPayload) -> Spawned {
    let (control_tx, control_rx) = std::sync::mpsc::channel();
    let (ready_tx, ready_rx) = std::sync::mpsc::channel();
    let finished = Arc::new(AtomicBool::new(false));
    let finished_thread = Arc::clone(&finished);
    let join = std::thread::spawn(move || {
        let mut ready = Some(ready_tx);
        let outcome = run_actor(&context, &payload, control_rx, &mut ready);
        context.attribution.retire_run(&payload.run_id);
        if let Err(error) = outcome {
            if let Some(sender) = ready.take() {
                let _ = sender.send(Err(error));
            } else {
                eprintln!("hutch coding: {}", error.message);
            }
        }
        finished_thread.store(true, Ordering::SeqCst);
    });
    Spawned {
        control: control_tx,
        ready: ready_rx,
        join,
        finished,
    }
}

fn run_actor(
    context: &Arc<LaneContext>,
    payload: &StartPayload,
    control: Receiver<Control>,
    ready: &mut Option<Sender<Result<Started, CodingError>>>,
) -> Result<(), CodingError> {
    let mut active = start_session(context, payload, ready)?;
    let deadline = Instant::now() + context.settings.turn_timeout;
    let outcome = turn_loop(context, payload, &mut active, &control, deadline);
    match outcome {
        TurnEnd::Prompt(prompt_outcome) => {
            match gate::run(context, payload, &mut active, &control, deadline)? {
                GateDecision::Proceed => {
                    finish_prompt(context, payload, &mut active, &prompt_outcome)?
                }
                GateDecision::Aborted { state, detail } => {
                    abort_run(context, payload, &mut active, state, detail)?
                }
            }
        }
        TurnEnd::Aborted { state, detail } => {
            abort_run(context, payload, &mut active, state, detail)?
        }
    }
    active
        .child
        .shutdown_child(context.settings.teardown_timeout);
    Ok(())
}

fn abort_run(
    context: &Arc<LaneContext>,
    payload: &StartPayload,
    active: &mut Active,
    state: TerminalState,
    detail: String,
) -> Result<(), CodingError> {
    let _ = abort_teardown(
        active,
        &payload.workspace,
        context.settings.teardown_timeout,
    );
    let input = FinalizeInput {
        store: &context.store,
        policy: &context.policy,
        dirs: &payload.dirs,
        run_id: &payload.run_id,
        bot_id: &payload.bot_id,
        chat_id: &payload.chat_id,
        session_id: &active.session_id,
        workspace: &payload.workspace,
        prompt: &payload.prompt,
        summary: &detail,
        snapshot: &active.snapshot,
        proposals: &active.proposals,
        shutdown: &context.shutdown,
    };
    let _ = finalize::finalize_aborted(&input);
    active.trace.flush_ready();
    let terminal = TerminalRun {
        run_id: payload.run_id.clone(),
        state,
        detail,
        ended_at: now_rfc3339(),
    };
    let _ = context.store.end_run(&terminal);
    Ok(())
}

fn start_session(
    context: &Arc<LaneContext>,
    payload: &StartPayload,
    ready: &mut Option<Sender<Result<Started, CodingError>>>,
) -> Result<Active, CodingError> {
    // OpenCode's proxy calls carry a token minted for this run alone.
    let token = context
        .attribution
        .mint(Principal::Run(payload.run_id.clone()))
        .map_err(|message| CodingError::new("backend_error", message))?;
    let env = payload.dirs.environment(&token);
    let (child, inbound) = AcpChild::spawn(
        &payload.binary,
        &payload.workspace,
        &env,
        &payload.dirs.stderr_log,
    )?;
    let (mut trace, mut next_id, proposals, session_id) =
        open_session(&child, &inbound, payload, context)?;
    trace.set_session_id(&session_id);
    let snapshot = snapshot::capture(&payload.workspace, &payload.dirs.baseline_dir)?;
    context
        .attribution
        .set_coding(&payload.run_id, &payload.bot_id, &payload.chat_id);
    process::send_request(
        &child,
        &mut trace,
        &mut next_id,
        "session/prompt",
        protocol::session_prompt_params(&session_id, &payload.prompt),
    )?;
    notify_ready(ready, &session_id, child.pid)?;
    Ok(Active {
        child,
        inbound,
        trace,
        snapshot,
        proposals,
        session_id,
        next_id,
    })
}

fn open_session(
    child: &AcpChild,
    inbound: &Receiver<String>,
    payload: &StartPayload,
    context: &Arc<LaneContext>,
) -> Result<(TraceRecorder, u64, Vec<OutsideProposal>, String), CodingError> {
    let trace = TraceRecorder::new(
        Arc::clone(&context.store),
        TraceMetadata {
            run_id: payload.run_id.clone(),
            bot_id: payload.bot_id.clone(),
            prompt: payload.prompt.clone(),
            provider: payload.provider.clone(),
            model: payload.model.clone(),
            routing_chain: payload.routing_chain.clone(),
            routing_index: payload.routing_index,
            turn: 1,
        },
        &payload.dirs.trace_path,
        context.policy.scrubber(),
    )?;
    let mut trace = trace;
    let mut next_id = 0u64;
    let mut proposals = Vec::new();
    let session_id = process::handshake(
        child,
        inbound,
        &mut trace,
        &mut next_id,
        &payload.workspace,
        &mut proposals,
        context.settings.start_timeout,
    )?;
    Ok((trace, next_id, proposals, session_id))
}

fn notify_ready(
    ready: &mut Option<Sender<Result<Started, CodingError>>>,
    session_id: &str,
    pid: u32,
) -> Result<(), CodingError> {
    let Some(sender) = ready.take() else {
        return Ok(());
    };
    sender
        .send(Ok(Started {
            session_id: session_id.to_string(),
            pid,
        }))
        .map_err(|_| CodingError::new("backend_error", "coding starter disappeared"))
}

pub(super) fn turn_loop(
    context: &Arc<LaneContext>,
    payload: &StartPayload,
    active: &mut Active,
    control: &Receiver<Control>,
    deadline: Instant,
) -> TurnEnd {
    let mut cancel_sent = false;
    loop {
        if context.shutdown.load(Ordering::SeqCst) {
            return process::stop_turn(
                active,
                &mut cancel_sent,
                TerminalState::Cancelled,
                "daemon stopped",
            );
        }
        while let Ok(action) = control.try_recv() {
            match action {
                Control::Cancel => process::send_cancel(active, &mut cancel_sent),
                Control::Shutdown => {
                    return process::stop_turn(
                        active,
                        &mut cancel_sent,
                        TerminalState::Cancelled,
                        "daemon stopped",
                    );
                }
            }
        }
        if Instant::now() >= deadline {
            process::send_cancel(active, &mut cancel_sent);
            return TurnEnd::Aborted {
                state: TerminalState::Failed,
                detail: "coding turn timed out before the prompt response".to_string(),
            };
        }
        match active.inbound.recv_timeout(Duration::from_millis(25)) {
            Ok(line) => match record_line(active, &line, &payload.workspace) {
                Ok(Some(outcome)) => return TurnEnd::Prompt(outcome),
                Ok(None) => {}
                Err(error) => {
                    return TurnEnd::Aborted {
                        state: TerminalState::Failed,
                        detail: error.message,
                    };
                }
            },
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return process::disconnected(cancel_sent),
        }
    }
}

fn record_line(
    active: &mut Active,
    line: &str,
    workspace: &Path,
) -> Result<Option<PromptOutcome>, CodingError> {
    let actions = active.trace.record_inbound(line)?;
    for action in actions {
        match action {
            TraceAction::PromptResult(outcome) => return Ok(Some(outcome)),
            TraceAction::Permission { id, params } => permission::handle_permission(
                &active.child,
                &mut active.trace,
                &id,
                &params,
                workspace,
                &mut active.proposals,
            )?,
            TraceAction::Unsupported { id, method } => {
                permission::respond_unsupported(&active.child, &mut active.trace, &id, &method)?;
            }
            TraceAction::ToolActivity { tool, raw_input } => {
                if let Some(proposal) =
                    permission::inspect_tool_activity(&tool, &raw_input, workspace)
                {
                    permission::push_proposal(&mut active.proposals, proposal);
                }
            }
            TraceAction::Response { .. } => {}
        }
    }
    Ok(None)
}

fn finish_prompt(
    context: &Arc<LaneContext>,
    payload: &StartPayload,
    active: &mut Active,
    outcome: &PromptOutcome,
) -> Result<(), CodingError> {
    let _ = close_session(
        active,
        &payload.workspace,
        context.settings.teardown_timeout,
    );
    let input = FinalizeInput {
        store: &context.store,
        policy: &context.policy,
        dirs: &payload.dirs,
        run_id: &payload.run_id,
        bot_id: &payload.bot_id,
        chat_id: &payload.chat_id,
        session_id: &active.session_id,
        workspace: &payload.workspace,
        prompt: &payload.prompt,
        summary: &outcome.content,
        snapshot: &active.snapshot,
        proposals: &active.proposals,
        shutdown: &context.shutdown,
    };
    match finalize::finalize(&input) {
        Ok(_) => {
            let cost = finalize::cost_summary(&context.store, &payload.run_id);
            let stop = map_stop_reason(&outcome.stop_reason);
            active
                .trace
                .emit_run_ended(outcome, stop, &outcome.content, outcome.matches, cost);
        }
        Err(error) => {
            let _ = context.store.append_unmapped(
                &payload.run_id,
                record::SOURCE,
                "coding finalize failed",
                Json::object(vec![
                    ("error", Json::string(&error.message)),
                    ("code", Json::string(error.code)),
                ]),
            );
            let cost = finalize::cost_summary(&context.store, &payload.run_id);
            active
                .trace
                .emit_run_ended(outcome, "error", &outcome.content, outcome.matches, cost);
        }
    }
    Ok(())
}

fn close_session(
    active: &mut Active,
    workspace: &Path,
    timeout: Duration,
) -> Result<(), CodingError> {
    let id = process::send_request(
        &active.child,
        &mut active.trace,
        &mut active.next_id,
        "session/close",
        protocol::session_ref_params(&active.session_id),
    )?;
    let _ = process::wait_response(
        &active.child,
        &active.inbound,
        &mut active.trace,
        id,
        workspace,
        &mut active.proposals,
        timeout,
    );
    active.child.close_stdin();
    Ok(())
}

fn abort_teardown(
    active: &mut Active,
    workspace: &Path,
    timeout: Duration,
) -> Result<(), CodingError> {
    let _ = process::send_request(
        &active.child,
        &mut active.trace,
        &mut active.next_id,
        "session/cancel",
        protocol::session_ref_params(&active.session_id),
    );
    close_session(active, workspace, timeout)
}
