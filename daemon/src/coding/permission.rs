//! Engine permission normalisation and policy enforcement.
//!
//! OpenCode and Command Code send ACP `session/request_permission` with
//! engine-specific `rawInput` shapes. This module maps every known shape onto
//! a Hutch policy Action, refuses unknown or ambiguous shapes, enforces the
//! workspace boundary and secret/destructive command blocks, then asks the
//! existing PolicyGate. Approval decisions wake the waiting permission thread
//! through the same `/v1/approvals` queue as every other Hutch action.

use std::path::{Path, PathBuf};

use hutch_policy::Action;

use crate::json::Json;
use crate::policy::{ActionProposal, ApprovalState, GateOutcome, PolicyGate};
use crate::supervisor::coding::permission::{PathCheck, check_path};

use super::permission_guard::deny_unknown;
use super::permission_infer::{infer_tool, summary_text};
use super::permission_normalize::evaluate_input;

#[derive(Clone, Debug)]
pub struct PermissionInput {
    pub tool: String,
    pub summary: String,
    pub tool_call_id: String,
}

#[derive(Clone, Debug)]
pub enum Normalized {
    Action {
        input: PermissionInput,
        action: Action,
        command: Option<String>,
    },
    Deny {
        input: PermissionInput,
        reason: String,
        command: Option<String>,
    },
}

pub fn normalize(params: &Json, workspace: &Path) -> Normalized {
    let Some(tool_call) = params.get("toolCall") else {
        return deny_unknown(
            "permission request has no toolCall",
            "permission request has no toolCall",
        );
    };
    let Some(tool_call_id) = tool_call.get("toolCallId").and_then(Json::as_str) else {
        return deny_unknown(
            "permission request has no toolCallId",
            "permission request has no toolCallId",
        );
    };
    let raw_input = tool_call
        .get("rawInput")
        .filter(|value| value.as_object().is_some())
        .cloned()
        .unwrap_or_else(|| Json::Object(Vec::new()));
    let tool = infer_tool(tool_call, &raw_input);
    let summary = summary_text(tool_call, &tool, &raw_input);
    let input = PermissionInput {
        tool: tool.clone(),
        summary: summary.clone(),
        tool_call_id: tool_call_id.to_string(),
    };
    evaluate_input(input, &tool, &summary, &raw_input, workspace)
}

pub enum PermissionDecision {
    Allow,
    Deny,
}

pub fn decide_with_policy(
    policy: &PolicyGate,
    run_id: &str,
    workspace: &Path,
    normalized: &Normalized,
    shutdown: &std::sync::atomic::AtomicBool,
    store: &crate::store::Store,
) -> PermissionDecision {
    match normalized {
        Normalized::Deny {
            input,
            reason,
            command,
        } => {
            record_denial(store, run_id, input, reason, command.as_deref());
            PermissionDecision::Deny
        }
        Normalized::Action {
            input,
            action,
            command,
        } => decide_action(
            policy,
            run_id,
            workspace,
            input,
            action,
            command.as_deref(),
            shutdown,
            store,
        ),
    }
}

#[allow(clippy::too_many_arguments)]
fn decide_action(
    policy: &PolicyGate,
    run_id: &str,
    workspace: &Path,
    input: &PermissionInput,
    action: &Action,
    command: Option<&str>,
    shutdown: &std::sync::atomic::AtomicBool,
    store: &crate::store::Store,
) -> PermissionDecision {
    let proposal = ActionProposal {
        action: action.clone(),
        summary: input.summary.clone(),
        summary_truncated: false,
        source_approval_id: input.tool_call_id.clone(),
        correlated_tool_call_id: Some(input.tool_call_id.clone()),
    };
    let now = crate::time::now_rfc3339();
    let outcome = match policy.evaluate_coding_action(run_id, workspace, &proposal, &now) {
        Ok(GateOutcome::Immediate(decision)) => decision.decision == hutch_policy::Decision::Allow,
        Ok(GateOutcome::Parked { approval, .. }) => {
            let ttl = approval_ttl(policy);
            match policy.wait_for(&approval.id, ttl, shutdown) {
                Ok(decided) => decided.state == ApprovalState::Approved,
                Err(error) => {
                    let reason = format!("approval wait failed: {error}");
                    record_denial(store, run_id, input, &reason, command);
                    return PermissionDecision::Deny;
                }
            }
        }
        Err(error) => {
            let reason = format!("policy unavailable: {error}");
            record_denial(store, run_id, input, &reason, command);
            return PermissionDecision::Deny;
        }
    };
    if outcome {
        PermissionDecision::Allow
    } else {
        record_denial(store, run_id, input, "policy denied the request", command);
        PermissionDecision::Deny
    }
}

fn approval_ttl(policy: &PolicyGate) -> u32 {
    policy.files().config.park_ttl_seconds
}

fn record_denial(
    store: &crate::store::Store,
    run_id: &str,
    input: &PermissionInput,
    reason: &str,
    command: Option<&str>,
) {
    let raw = Json::object(vec![
        ("event", Json::string("coding_permission_denied")),
        ("tool", Json::string(&input.tool)),
        ("tool_call_id", Json::string(&input.tool_call_id)),
        ("summary", Json::string(&input.summary)),
        ("command", Json::from(command.map(str::to_string))),
        ("reason", Json::string(reason)),
    ]);
    let _ = store.append_unmapped(run_id, "hutch:coding", reason, raw);
}

pub fn supervisor_path(workspace: &Path, raw: &str) -> PathBuf {
    crate::supervisor::coding::permission::resolve_target_path(workspace, raw)
}

pub fn execute_permission(
    policy: &PolicyGate,
    store: &crate::store::Store,
    shutdown: &std::sync::atomic::AtomicBool,
    run_id: &str,
    workspace: &Path,
    params: &Json,
) -> (PermissionInput, PermissionDecision) {
    let normalized = normalize(params, workspace);
    let input = match &normalized {
        Normalized::Action { input, .. } | Normalized::Deny { input, .. } => input.clone(),
    };
    let decision = decide_with_policy(policy, run_id, workspace, &normalized, shutdown, store);
    (input, decision)
}

/// Resolves a user-supplied relative or absolute path against the workspace
/// and reports whether it stays inside the canonical workspace root.
pub fn check_inside(workspace: &Path, raw: &str) -> Result<PathBuf, String> {
    match check_path(workspace, raw) {
        PathCheck::Inside => Ok(supervisor_path(workspace, raw)),
        PathCheck::Outside => Err("path is outside the workspace".to_string()),
    }
}

#[cfg(test)]
#[path = "permission_tests.rs"]
mod tests;
