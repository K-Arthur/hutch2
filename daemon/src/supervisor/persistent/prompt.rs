use std::sync::Arc;

use crate::json::Json;
use crate::time::now_rfc3339;

use super::super::runtime::Shared;
use super::super::state::RunState;
use super::super::verify::VerificationOutcome;

pub(super) fn finish_unverified(
    ctx: &super::RunCtx<'_>,
    step: u32,
    outcome: &VerificationOutcome,
    content: &str,
) {
    let verification = super::verification_json(true, false, outcome.basis, step, outcome);
    let text = not_verified_content(content, step);
    ctx.finish(
        "end_turn",
        &text,
        Some(verification),
        step,
        RunState::Completed,
    );
}

pub(super) fn not_verified_content(content: &str, attempts: u32) -> String {
    let tail = format!("Stopped after {attempts} attempts; verification did not pass.");
    if content.trim().is_empty() {
        tail
    } else {
        format!("{content}\n\n{tail}")
    }
}

pub(super) fn map_stop_reason(reason: &str) -> &'static str {
    match reason {
        "end_turn" => "end_turn",
        "cancelled" => "cancelled",
        "timeout" => "timeout",
        "budget_exhausted" => "budget_exhausted",
        "policy_denied" => "policy_denied",
        _ => "error",
    }
}

pub(super) fn feedback(outcome: &VerificationOutcome, attempt: u32, max_steps: u32) -> String {
    let mut lines = vec![format!(
        "Verification did not pass (attempt {attempt} of {max_steps}). Fix the remaining issues and continue."
    )];
    for check in &outcome.checks {
        if check.get("passed").and_then(Json::as_bool) == Some(true) {
            continue;
        }
        lines.push(failed_check_line(check));
    }
    let mut text = lines.join("\n");
    if text.chars().count() > 4000 {
        text = text.chars().take(4000).collect();
    }
    text
}

fn failed_check_line(check: &Json) -> String {
    let kind = check.get("kind").and_then(Json::as_str).unwrap_or("check");
    let command = check
        .get("command")
        .and_then(Json::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Json::as_str)
                .collect::<Vec<_>>()
                .join(" ")
        })
        .unwrap_or_default();
    let target = check.get("path").and_then(Json::as_str).unwrap_or("");
    let label = if command.is_empty() {
        format!("{kind} {target}")
    } else {
        format!("{kind} `{command}`")
    };
    let tail = check
        .get("output_tail")
        .and_then(Json::as_str)
        .unwrap_or("");
    if tail.trim().is_empty() {
        format!("- {label}:")
    } else {
        format!(
            "- {label}:\n{}",
            tail.chars().take(1200).collect::<String>()
        )
    }
}

pub(super) fn budget_exhausted(shared: &Arc<Shared>, run_id: &str) -> bool {
    let policy = shared.policy.files();
    let caps = &policy.config.caps;
    if caps.per_run_usd.is_none() && caps.per_day_usd.is_none() {
        return false;
    }
    let now = now_rfc3339();
    let day = &now[..10.min(now.len())];
    match crate::provider::policy_caps::remaining_run_budget(caps, &shared.store, run_id, day) {
        Ok(Some(remaining)) => remaining <= 0.0,
        Ok(None) => false,
        Err(_) => true,
    }
}
