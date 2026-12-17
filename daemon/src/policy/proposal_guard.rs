use std::path::{Component, Path, PathBuf};

use hutch_policy::{
    ActionClass, Decision, MatchedRule, MatchedRuleKind, PolicyDecision, PolicyRequest, ReasonCode,
    Receipt, TargetKind,
};

use super::PolicyGate;
use super::evaluate::RunContext;

/// Refuses direct ACP/coding file writes targeting the live skills or memory
/// folders; those changes must go through the proposal approval path.
pub(super) fn protected_write_decision(
    gate: &PolicyGate,
    request: &PolicyRequest,
    context: &RunContext,
    now: &str,
) -> Option<PolicyDecision> {
    let action = &request.action;
    if !protected_tool(&action.tool)
        || action.target.kind != TargetKind::Path
        || !matches!(
            action.class,
            ActionClass::Write | ActionClass::Delete | ActionClass::Configure
        )
    {
        return None;
    }
    if !path_protected(gate, &action.target.value, &request.context.workspace) {
        return None;
    }
    Some(PolicyDecision {
        decision_id: context.decision_id.clone(),
        request_id: request.request_id.clone(),
        decision: Decision::Deny,
        reason_code: ReasonCode::DeniedPermissionTier,
        explanation: "direct skill or memory writes from a run are refused; propose the change for approval instead".to_string(),
        decided_at: now.to_string(),
        policy_version: context.files.config.version.clone(),
        matched_rule: MatchedRule::new(MatchedRuleKind::FailClosed),
        approval: None,
        effective_profile: None,
        receipt: Receipt::pending(),
    })
}

fn path_protected(gate: &PolicyGate, value: &str, workspace: &str) -> bool {
    let target = normalize(value, workspace);
    let skills = normalize_path(&gate.app_data.join("skills"));
    let memory = normalize_path(&gate.app_data.join("memory"));
    target.starts_with(&skills) || target.starts_with(&memory)
}

fn protected_tool(tool: &str) -> bool {
    matches!(
        tool,
        "write_file" | "edit_file" | "create_file" | "delete_file" | "edit" | "delete"
    )
}

fn normalize(value: &str, workspace: &str) -> PathBuf {
    let path = Path::new(value);
    if path.is_absolute() {
        normalize_path(path)
    } else {
        normalize_path(&Path::new(workspace).join(path))
    }
}

fn normalize_path(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}
