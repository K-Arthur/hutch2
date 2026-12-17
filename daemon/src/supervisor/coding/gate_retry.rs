//! Bounded fix-attempt bookkeeping for the coding checks gate.

use std::sync::Arc;
use std::sync::mpsc::Receiver;
use std::time::Instant;

use crate::json::Json;
use crate::store::TerminalState;

use super::checks::{self, CommandResult};
use super::gate::{GateDecision, MAX_FIX_ATTEMPTS, send_prompt};
use super::gate_record::record_configured;
use super::process::{Active, Control, TurnEnd};
use super::session::StartPayload;
use super::{CodingError, LaneContext};

pub(super) struct AttemptState {
    pub(super) fix_attempts: u32,
    pub(super) history: Vec<Json>,
}

impl AttemptState {
    pub(super) fn new() -> Self {
        Self {
            fix_attempts: 0,
            history: Vec::new(),
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn handle_retry(
    context: &Arc<LaneContext>,
    payload: &StartPayload,
    active: &mut Active,
    control: &Receiver<Control>,
    deadline: Instant,
    results: &[CommandResult],
    state: &mut AttemptState,
    review: &Json,
    feedback: &str,
    review_failed: bool,
) -> Result<Option<GateDecision>, CodingError> {
    if state.fix_attempts >= MAX_FIX_ATTEMPTS {
        record_configured(context, payload, results, &state.history, review, false)?;
        return Ok(Some(GateDecision::Aborted {
            state: TerminalState::Failed,
            detail: exhausted_detail(review_failed),
        }));
    }
    match send_prompt(context, payload, active, control, deadline, feedback) {
        Ok(response) => {
            state.fix_attempts += 1;
            state.history.push(history_entry(
                state.fix_attempts,
                review_failed,
                feedback,
                &response.content,
            ));
            Ok(None)
        }
        Err(TurnEnd::Aborted {
            state: stop,
            detail,
        }) => {
            record_configured(context, payload, results, &state.history, review, false)?;
            Ok(Some(GateDecision::Aborted {
                state: stop,
                detail,
            }))
        }
        Err(TurnEnd::Prompt(_)) => unreachable!("send_prompt returns prompt outcomes"),
    }
}

fn exhausted_detail(review_failed: bool) -> String {
    if review_failed {
        format!("self-review checklist failed after {MAX_FIX_ATTEMPTS} fix attempts")
    } else {
        format!("lint or test checks failed after {MAX_FIX_ATTEMPTS} fix attempts")
    }
}

fn history_entry(attempt: u32, review_failed: bool, feedback: &str, response: &str) -> Json {
    Json::object(vec![
        ("attempt", Json::from(attempt)),
        (
            "reason",
            Json::string(if review_failed {
                "self_review_failed"
            } else {
                "checks_failed"
            }),
        ),
        ("feedback", Json::string(checks::tail(feedback))),
        ("agent_response", Json::string(checks::tail(response))),
    ])
}
