//! Bounded lint/test gate and self-review around a coding run's diff.

use std::sync::Arc;
use std::sync::mpsc::Receiver;
use std::time::Instant;

use crate::json::Json;
use crate::store::TerminalState;

use super::checks::{self, ChecksConfig, CommandResult};
use super::diff;
use super::gate_record::{config_error_record, plain_record, record_configured, record_gate};
use super::gate_retry::{AttemptState, handle_retry};
use super::process::{self, Active, Control, StartPayload, TurnEnd};
use super::review;
use super::trace::PromptOutcome;
use super::{CodingError, LaneContext, protocol, session};

pub(super) const MAX_FIX_ATTEMPTS: u32 = 2;

pub(super) enum GateDecision {
    Proceed,
    Aborted {
        state: TerminalState,
        detail: String,
    },
}

pub(super) fn run(
    context: &Arc<LaneContext>,
    payload: &StartPayload,
    active: &mut Active,
    control: &Receiver<Control>,
    deadline: Instant,
) -> Result<GateDecision, CodingError> {
    let config = match checks::load(&payload.workspace) {
        Ok(Some(config)) => config,
        Ok(None) => {
            record_gate(context, payload, &plain_record())?;
            return Ok(GateDecision::Proceed);
        }
        Err(error) => {
            let raw = config_error_record(&error);
            record_gate(context, payload, &raw)?;
            return Ok(GateDecision::Aborted {
                state: TerminalState::Failed,
                detail: format!("lint/test checks configuration is invalid: {error}"),
            });
        }
    };
    gate_loop(context, payload, active, control, deadline, &config)
}

enum Round {
    Passed(Json),
    Retry {
        review: Json,
        feedback: String,
        review_failed: bool,
    },
    Aborted {
        state: TerminalState,
        detail: String,
        review: Json,
    },
}

fn gate_loop(
    context: &Arc<LaneContext>,
    payload: &StartPayload,
    active: &mut Active,
    control: &Receiver<Control>,
    deadline: Instant,
    config: &ChecksConfig,
) -> Result<GateDecision, CodingError> {
    let mut state = AttemptState::new();
    loop {
        let results = checks::run_commands(&payload.workspace, deadline, config);
        let round = review_round(
            context, payload, active, control, deadline, config, &results,
        )?;
        if let Some(decision) = apply_round(
            context, payload, active, control, deadline, &results, &mut state, round,
        )? {
            return Ok(decision);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn apply_round(
    context: &Arc<LaneContext>,
    payload: &StartPayload,
    active: &mut Active,
    control: &Receiver<Control>,
    deadline: Instant,
    results: &[CommandResult],
    state: &mut AttemptState,
    round: Round,
) -> Result<Option<GateDecision>, CodingError> {
    match round {
        Round::Passed(review) => {
            record_configured(context, payload, results, &state.history, &review, true)?;
            Ok(Some(GateDecision::Proceed))
        }
        Round::Aborted {
            state: stop,
            detail,
            review,
        } => {
            record_configured(context, payload, results, &state.history, &review, false)?;
            Ok(Some(GateDecision::Aborted {
                state: stop,
                detail,
            }))
        }
        Round::Retry {
            review,
            feedback,
            review_failed,
        } => handle_retry(
            context,
            payload,
            active,
            control,
            deadline,
            results,
            state,
            &review,
            &feedback,
            review_failed,
        ),
    }
}

fn review_round(
    context: &Arc<LaneContext>,
    payload: &StartPayload,
    active: &mut Active,
    control: &Receiver<Control>,
    deadline: Instant,
    config: &ChecksConfig,
    results: &[CommandResult],
) -> Result<Round, CodingError> {
    if !checks::all_passed(results) {
        return Ok(Round::Retry {
            review: Json::Null,
            feedback: checks::failure_feedback(results),
            review_failed: false,
        });
    }
    match self_review(context, payload, active, control, deadline, config) {
        Ok((json, true, _)) => Ok(Round::Passed(json)),
        Ok((json, false, reason)) => Ok(Round::Retry {
            review: json,
            feedback: reason,
            review_failed: true,
        }),
        Err(TurnEnd::Aborted { state, detail }) => Ok(Round::Aborted {
            state,
            detail,
            review: Json::Null,
        }),
        Err(TurnEnd::Prompt(_)) => unreachable!("self_review returns prompt outcomes"),
    }
}

type ReviewOutcome = (Json, bool, String);

fn self_review(
    context: &Arc<LaneContext>,
    payload: &StartPayload,
    active: &mut Active,
    control: &Receiver<Control>,
    deadline: Instant,
    config: &ChecksConfig,
) -> Result<ReviewOutcome, TurnEnd> {
    let changes = diff::build_changes(&payload.workspace, &active.snapshot, &active.proposals)
        .map_err(|error| TurnEnd::Aborted {
            state: TerminalState::Failed,
            detail: error.message,
        })?;
    let facts = review::facts(&payload.workspace, &changes, config, deadline);
    let prompt = review::prompt(&changes);
    let response = send_prompt(context, payload, active, control, deadline, &prompt)?.content;
    let agent_ok = review::agent_passed(&response);
    let passed = agent_ok && facts.deterministic_passed();
    let json = Json::object(vec![
        ("agent_prompted", Json::from(true)),
        ("agent_response", Json::string(checks::tail(&response))),
        ("agent_passed", Json::from(agent_ok)),
        ("deterministic", facts.to_json()),
        ("passed", Json::from(passed)),
    ]);
    let reason = review::review_failed(&response, &facts, agent_ok).unwrap_or_default();
    Ok((json, passed, reason))
}

pub(super) fn send_prompt(
    context: &Arc<LaneContext>,
    payload: &StartPayload,
    active: &mut Active,
    control: &Receiver<Control>,
    deadline: Instant,
    prompt: &str,
) -> Result<PromptOutcome, TurnEnd> {
    process::send_request(
        &active.child,
        &mut active.trace,
        &mut active.next_id,
        "session/prompt",
        protocol::session_prompt_params(&active.session_id, prompt),
    )
    .map_err(|error| TurnEnd::Aborted {
        state: TerminalState::Failed,
        detail: error.message,
    })?;
    match session::turn_loop(context, payload, active, control, deadline) {
        TurnEnd::Prompt(outcome) => Ok(outcome),
        TurnEnd::Aborted { state, detail } => Err(TurnEnd::Aborted { state, detail }),
    }
}
