use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::json::Json;
use crate::persistent::PersistentRun;
use crate::store::payload::{self, CostSummary, PersistentStep, VerificationCheck};
use crate::store::{EventType, RecordDraft, Source};
use crate::time::now_rfc3339;

use super::runtime::{self, Shared};
use super::state::RunState;
use super::turn::{TURN_TIMEOUT, complete_run};
use super::verify::{self, VerificationOutcome};

mod prompt;
use prompt::{
    budget_exhausted, feedback, finish_unverified, map_stop_reason, not_verified_content,
};

const OVERALL_DEADLINE: Duration = Duration::from_secs(4 * 60 * 60);

struct RunCtx<'a> {
    shared: &'a Arc<Shared>,
    run_id: &'a str,
    session: &'a str,
}

impl RunCtx<'_> {
    fn finish(
        &self,
        stop: &str,
        content: &str,
        verification: Option<Json>,
        steps: u32,
        state: RunState,
    ) {
        finish(
            self.shared,
            self.run_id,
            self.session,
            stop,
            content,
            verification,
            steps,
            state,
        );
    }

    fn stop(&self, stop: &str, content: &str, steps: u32, state: RunState) {
        self.finish(stop, content, None, steps, state);
    }
}

pub(super) fn run(
    shared: Arc<Shared>,
    run_id: String,
    session: String,
    first_prompt: String,
    plan: PersistentRun,
) {
    let ctx = RunCtx {
        shared: &shared,
        run_id: &run_id,
        session: &session,
    };
    let started = Instant::now();
    let mut prompt = first_prompt;
    let mut step = 0u32;
    while step < plan.verification.max_steps {
        if shared.persistent.is_cancelled(&run_id) {
            ctx.stop("cancelled", "", step, RunState::Cancelled);
            return;
        }
        step += 1;
        let (stop_reason, content) = match request_turn(&ctx, &prompt) {
            Ok(turn) => turn,
            Err(stop) => {
                let state = if stop == "cancelled" {
                    RunState::Cancelled
                } else {
                    RunState::Failed
                };
                ctx.stop(stop, "", step.saturating_sub(1), state);
                return;
            }
        };
        record_step(
            &shared,
            &run_id,
            &session,
            step,
            &plan,
            &content,
            stop_reason == "end_turn",
        );
        match process_turn(&ctx, step, &plan, started, &stop_reason, &content) {
            TurnAction::Stop => return,
            TurnAction::Continue(next) => prompt = next,
        }
    }
    ctx.finish(
        "end_turn",
        &not_verified_content("", step),
        None,
        step,
        RunState::Completed,
    );
}

enum TurnAction {
    Stop,
    Continue(String),
}

fn process_turn(
    ctx: &RunCtx<'_>,
    step: u32,
    plan: &PersistentRun,
    started: Instant,
    stop_reason: &str,
    content: &str,
) -> TurnAction {
    if let Some(action) = non_end_action(stop_reason) {
        if action == "cancelled" || ctx.shared.persistent.is_cancelled(ctx.run_id) {
            ctx.stop("cancelled", content, step, RunState::Cancelled);
            return TurnAction::Stop;
        }
        ctx.stop(action, content, step, RunState::Failed);
        return TurnAction::Stop;
    }
    if ctx.shared.persistent.is_cancelled(ctx.run_id) {
        ctx.stop("cancelled", content, step, RunState::Cancelled);
        return TurnAction::Stop;
    }
    let outcome = verify_turn(ctx, step, plan);
    if ctx.shared.persistent.is_cancelled(ctx.run_id) {
        ctx.stop("cancelled", content, step, RunState::Cancelled);
        return TurnAction::Stop;
    }
    if outcome.passed {
        let verification = verification_json(true, true, outcome.basis, step, &outcome);
        ctx.finish(
            "end_turn",
            content,
            Some(verification),
            step,
            RunState::Completed,
        );
        return TurnAction::Stop;
    }
    if outcome.basis == "unavailable" || step >= plan.verification.max_steps {
        finish_unverified(ctx, step, &outcome, content);
        return TurnAction::Stop;
    }
    if let Some((stop, text)) = guardrail(ctx, started, &outcome) {
        let verification = verification_json(true, false, outcome.basis, step, &outcome);
        ctx.finish(stop, text, Some(verification), step, RunState::Failed);
        return TurnAction::Stop;
    }
    TurnAction::Continue(feedback(&outcome, step, plan.verification.max_steps))
}

fn request_turn(ctx: &RunCtx<'_>, prompt: &str) -> Result<(String, String), &'static str> {
    let params = Json::object(vec![
        ("sessionId", Json::string(ctx.session)),
        ("prompt", Json::string(prompt)),
    ]);
    match runtime::request(ctx.shared, "session/prompt", params, TURN_TIMEOUT) {
        Ok(value) => {
            let stop = value
                .get("stopReason")
                .and_then(Json::as_str)
                .unwrap_or("error")
                .to_string();
            let content = value
                .get("content")
                .and_then(Json::as_str)
                .unwrap_or("")
                .to_string();
            Ok((stop, content))
        }
        Err(error) => {
            if ctx.shared.persistent.is_cancelled(ctx.run_id) {
                return Err("cancelled");
            }
            let stop = if matches!(error, runtime::AcpError::Timeout) {
                "timeout"
            } else {
                "error"
            };
            let message = if ctx.shared.private.is_private(ctx.run_id) {
                format!("prompt for {} ended early", ctx.run_id)
            } else {
                format!("prompt for {} ended early: {error}", ctx.run_id)
            };
            ctx.shared.log.note(&message);
            Err(stop)
        }
    }
}

fn non_end_action(stop_reason: &str) -> Option<&'static str> {
    if stop_reason == "cancelled" {
        return Some("cancelled");
    }
    if stop_reason != "end_turn" {
        return Some(map_stop_reason(stop_reason));
    }
    None
}

fn verify_turn(ctx: &RunCtx<'_>, step: u32, plan: &PersistentRun) -> VerificationOutcome {
    let workspace = ctx.shared.policy.files().workspace.clone();
    let registry = Arc::clone(&ctx.shared.persistent);
    let cancel_id = ctx.run_id.to_string();
    let cancel_check = move || registry.is_cancelled(&cancel_id);
    let outcome = verify::evaluate(&plan.verification, &workspace, &cancel_check);
    record_verification(ctx.shared, ctx.run_id, ctx.session, step, &outcome);
    outcome
}

fn guardrail(
    ctx: &RunCtx<'_>,
    started: Instant,
    _outcome: &VerificationOutcome,
) -> Option<(&'static str, &'static str)> {
    if started.elapsed() >= OVERALL_DEADLINE {
        return Some((
            "timeout",
            "Stopped: the Persistent run reached its overall deadline.",
        ));
    }
    if budget_exhausted(ctx.shared, ctx.run_id) {
        return Some((
            "budget_exhausted",
            "Stopped by the spend guardrail before the next attempt; verification did not pass.",
        ));
    }
    None
}

fn record_step(
    shared: &Arc<Shared>,
    run_id: &str,
    session: &str,
    turn: u32,
    plan: &PersistentRun,
    content: &str,
    completed: bool,
) {
    let detail = shared.store.run(run_id).ok().flatten();
    let total = detail
        .as_ref()
        .map(|detail| detail.run.cost)
        .unwrap_or_default();
    let response_id = detail.as_ref().and_then(|detail| {
        detail
            .events
            .iter()
            .rev()
            .find(|event| event.get("type").and_then(Json::as_str) == Some("budget.tick"))
            .and_then(|event| {
                event
                    .get("payload")
                    .and_then(|payload| payload.get("cost"))
                    .and_then(|cost| cost.get("generation_id"))
                    .and_then(Json::as_str)
            })
            .map(str::to_string)
    });
    let now = now_rfc3339();
    let payload = payload::persistent_step(&PersistentStep {
        turn,
        state_chaining: &plan.state_chaining,
        response_id: response_id.as_deref(),
        store: plan.store,
        completed,
        content,
        usage: CostSummary::from_total(&total).to_json(),
        steps_used: turn,
        verified: None,
        recorded_at: &now,
    });
    append(
        shared,
        run_id,
        session,
        EventType::PersistentStep,
        payload,
        &now,
    );
}

fn record_verification(
    shared: &Arc<Shared>,
    run_id: &str,
    session: &str,
    step: u32,
    outcome: &VerificationOutcome,
) {
    let now = now_rfc3339();
    let payload = payload::verification_check(&VerificationCheck {
        attempt: step,
        step,
        passed: outcome.passed,
        basis: outcome.basis,
        checks: outcome.checks.clone(),
        summary: &outcome.summary,
        recorded_at: &now,
    });
    append(
        shared,
        run_id,
        session,
        EventType::VerificationCheck,
        payload,
        &now,
    );
}

fn append(
    shared: &Arc<Shared>,
    run_id: &str,
    session: &str,
    event_type: EventType,
    payload: Json,
    now: &str,
) {
    let draft = RecordDraft::new(
        event_type,
        run_id,
        now,
        Source::hutch("hutch:persistent"),
        payload,
    )
    .with_session(session);
    if let Err(error) = shared.store.append(draft) {
        eprintln!("hutch persistent: cannot store record: {error}");
    }
}

#[allow(clippy::too_many_arguments)]
fn finish(
    shared: &Arc<Shared>,
    run_id: &str,
    session: &str,
    stop_reason: &str,
    content: &str,
    verification: Option<Json>,
    steps: u32,
    state: RunState,
) {
    let total = shared
        .store
        .run(run_id)
        .ok()
        .flatten()
        .map(|detail| detail.run.cost)
        .unwrap_or_default();
    let now = now_rfc3339();
    let payload = payload::run_ended(
        stop_reason,
        content,
        0,
        true,
        &now,
        CostSummary::from_total(&total),
    );
    let payload = payload::with_run_ended_extras(payload, verification, Some(steps));
    let draft = RecordDraft::new(
        EventType::RunEnded,
        run_id,
        &now,
        Source::hutch("hutch:persistent"),
        payload,
    )
    .with_session(session);
    if let Err(error) = shared.store.append(draft) {
        eprintln!("hutch persistent: cannot store run.ended: {error}");
    }
    complete_run(shared, run_id, state);
}

fn verification_json(
    required: bool,
    verified: bool,
    basis: &str,
    attempts: u32,
    outcome: &VerificationOutcome,
) -> Json {
    Json::object(vec![
        ("required", Json::from(required)),
        ("verified", Json::from(verified)),
        ("basis", Json::string(basis)),
        ("attempts", Json::from(attempts)),
        ("checks_passed", Json::from(outcome.checks_passed)),
        ("checks_failed", Json::from(outcome.checks_failed)),
    ])
}
