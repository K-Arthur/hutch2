use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use hutch_policy::{Action, ActionClass, Target, TargetKind};

use crate::json::Json;
use crate::policy::{ActionProposal, GateOutcome, PolicyGate};
use crate::store::Store;
use crate::store::payload::CostSummary;
use crate::supervisor::coding::CodingError;
use crate::supervisor::coding::diff::snapshot;
use crate::supervisor::coding::diff::{
    FileChange, PolicyOutcome, Snapshot, apply_changes, artifact_json, build_changes, render_patch,
    write_artifacts,
};
use crate::supervisor::coding::permission::{OutsideKind, OutsideProposal};
use crate::supervisor::coding::record;
use crate::supervisor::coding::settings::RunDirs;
use crate::time::now_rfc3339;

pub struct FinalizeInput<'a> {
    pub store: &'a Arc<Store>,
    pub policy: &'a Arc<PolicyGate>,
    pub dirs: &'a RunDirs,
    pub run_id: &'a str,
    pub bot_id: &'a str,
    pub chat_id: &'a str,
    pub session_id: &'a str,
    pub workspace: &'a Path,
    pub prompt: &'a str,
    pub summary: &'a str,
    pub snapshot: &'a Snapshot,
    pub proposals: &'a [OutsideProposal],
    pub shutdown: &'a AtomicBool,
}

pub fn finalize(input: &FinalizeInput<'_>) -> Result<(), CodingError> {
    let mut changes = build_changes(input.workspace, input.snapshot, input.proposals)?;
    snapshot::apply_snapshot(input.workspace, input.snapshot)?;
    evaluate_changes(input, &mut changes);
    let artifact_id = format!("diff-{}", input.run_id);
    let created_at = now_rfc3339();
    let blocked = blocked_commands(input.proposals);
    let initial = artifact_json(
        &artifact_id,
        input.run_id,
        input.session_id,
        input.bot_id,
        input.chat_id,
        &input.workspace.to_string_lossy(),
        &created_at,
        input.summary,
        &changes,
        &blocked,
    );
    write_artifacts(input.dirs, &initial, &render_patch(&changes))?;
    record::append_artifact(input.store, input.run_id, &initial)?;
    resolve_approvals(input, &mut changes);
    apply_changes(input.workspace, input.dirs, &mut changes, input.snapshot)?;
    let state = resolution_state(&changes);
    write_resolution(input, &artifact_id, &changes, &state)?;
    Ok(())
}

pub fn finalize_aborted(input: &FinalizeInput<'_>) -> Result<(), CodingError> {
    let changes = build_changes(input.workspace, input.snapshot, input.proposals)?;
    snapshot::apply_snapshot(input.workspace, input.snapshot)?;
    let artifact_id = format!("diff-{}", input.run_id);
    let artifact = artifact_json(
        &artifact_id,
        input.run_id,
        input.session_id,
        input.bot_id,
        input.chat_id,
        &input.workspace.to_string_lossy(),
        &now_rfc3339(),
        input.summary,
        &changes,
        &blocked_commands(input.proposals),
    );
    let artifact = set_state(artifact, "aborted");
    write_artifacts(input.dirs, &artifact, &render_patch(&changes))?;
    record::append_artifact(input.store, input.run_id, &artifact)?;
    Ok(())
}

fn evaluate_changes(input: &FinalizeInput<'_>, changes: &mut [FileChange]) {
    for (index, change) in changes.iter_mut().enumerate() {
        let action = policy_action(change, input.prompt);
        let proposal = ActionProposal {
            action,
            summary: format!("coding diff: {} {}", change.change, change.display_path),
            summary_truncated: false,
            source_approval_id: format!("coding-diff-{}-{index}", input.run_id),
            correlated_tool_call_id: None,
        };
        let now = now_rfc3339();
        change.policy = Some(
            match input.policy.evaluate_action(input.run_id, &proposal, &now) {
                Ok(GateOutcome::Immediate(decision)) => immediate_outcome(&decision),
                Ok(GateOutcome::Parked { decision, approval }) => {
                    parked_outcome(&decision, &approval.id)
                }
                Err(error) => denied_outcome(&error),
            },
        );
    }
}

fn policy_action(change: &FileChange, prompt: &str) -> Action {
    let is_delete = change.change == "deleted";
    let class = if is_delete {
        ActionClass::Delete
    } else {
        ActionClass::Write
    };
    Action {
        class,
        tool: if is_delete {
            "delete".to_string()
        } else {
            "edit".to_string()
        },
        target: Target {
            kind: TargetKind::Path,
            value: change.path.clone(),
            display: Some(change.display_path.clone()),
        },
        intent: prompt.to_string(),
        content_summary: Some(change_content(change)),
        recipients: Vec::new(),
        attachments: Vec::new(),
        amount: None,
        reversible: !is_delete,
    }
}

fn change_content(change: &FileChange) -> String {
    let mut text = format!(
        "{} {} (+{} -{})\n",
        change.change, change.display_path, change.added, change.removed
    );
    for hunk in &change.hunks {
        for line in &hunk.lines {
            let prefix = match line.op.as_str() {
                "add" => "+",
                "remove" => "-",
                _ => " ",
            };
            if text.len() + line.text.len() + 2 > 1500 {
                text.push('…');
                return text;
            }
            text.push_str(prefix);
            text.push_str(&line.text);
            if !line.text.ends_with('\n') {
                text.push('\n');
            }
        }
    }
    text
}

fn immediate_outcome(decision: &hutch_policy::PolicyDecision) -> PolicyOutcome {
    PolicyOutcome {
        decision: decision.decision.as_str().to_string(),
        reason_code: decision.reason_code.as_str().to_string(),
        explanation: decision.explanation.clone(),
        decision_id: decision.decision_id.clone(),
        approval_id: None,
        final_state: if decision.decision.as_str() == "allow" {
            "allowed".to_string()
        } else {
            "denied".to_string()
        },
    }
}

fn parked_outcome(decision: &hutch_policy::PolicyDecision, approval_id: &str) -> PolicyOutcome {
    PolicyOutcome {
        decision: decision.decision.as_str().to_string(),
        reason_code: decision.reason_code.as_str().to_string(),
        explanation: decision.explanation.clone(),
        decision_id: decision.decision_id.clone(),
        approval_id: Some(approval_id.to_string()),
        final_state: "parked".to_string(),
    }
}

fn denied_outcome(error: &str) -> PolicyOutcome {
    PolicyOutcome {
        decision: "deny".to_string(),
        reason_code: "denied_policy_unavailable".to_string(),
        explanation: error.to_string(),
        decision_id: String::new(),
        approval_id: None,
        final_state: "denied".to_string(),
    }
}

fn resolve_approvals(input: &FinalizeInput<'_>, changes: &mut [FileChange]) {
    let ttl = input.policy.files().config.park_ttl_seconds;
    for change in changes.iter_mut() {
        let Some(approval_id) = change
            .policy
            .as_ref()
            .filter(|policy| policy.final_state == "parked")
            .and_then(|policy| policy.approval_id.clone())
        else {
            continue;
        };
        let final_state = match input.policy.wait_for(&approval_id, ttl, input.shutdown) {
            Ok(approval) => match approval.state.as_str() {
                "approved" => "approved",
                "denied" => "denied",
                "expired" => "expired",
                "withdrawn" => "withdrawn",
                _ => "rejected",
            },
            Err(_) => "failed",
        };
        if let Some(policy) = change.policy.as_mut() {
            policy.final_state = final_state.to_string();
        }
    }
}

fn write_resolution(
    input: &FinalizeInput<'_>,
    artifact_id: &str,
    changes: &[FileChange],
    state: &str,
) -> Result<(), CodingError> {
    let applied: Vec<Json> = changes
        .iter()
        .filter(|change| change.applied)
        .map(|change| Json::string(&change.display_path))
        .collect();
    let not_applied: Vec<Json> = changes
        .iter()
        .filter(|change| !change.applied)
        .map(|change| Json::string(&change.display_path))
        .collect();
    let resolution = Json::object(vec![
        ("artifact_kind", Json::string("coding_diff_resolution")),
        ("artifact_id", Json::string(artifact_id)),
        ("run_id", Json::string(input.run_id)),
        ("state", Json::string(state)),
        ("applied", Json::Array(applied)),
        ("not_applied", Json::Array(not_applied)),
        (
            "files",
            Json::Array(changes.iter().map(FileChange::to_json).collect()),
        ),
        ("resolved_at", Json::string(now_rfc3339())),
    ]);
    record::append_resolution(input.store, input.run_id, artifact_id, &resolution)?;
    let final_artifact = artifact_json(
        artifact_id,
        input.run_id,
        input.session_id,
        input.bot_id,
        input.chat_id,
        &input.workspace.to_string_lossy(),
        &now_rfc3339(),
        input.summary,
        changes,
        &blocked_commands(input.proposals),
    );
    let final_artifact = set_state(final_artifact, state);
    write_artifacts(input.dirs, &final_artifact, &render_patch(changes))?;
    Ok(())
}

fn set_state(mut artifact: Json, state: &str) -> Json {
    if let Json::Object(entries) = &mut artifact {
        if let Some(entry) = entries.iter_mut().find(|(key, _)| key == "state") {
            entry.1 = Json::string(state);
        } else {
            entries.push(("state".to_string(), Json::string(state)));
        }
    }
    artifact
}

fn resolution_state(changes: &[FileChange]) -> String {
    if changes.is_empty() {
        return "empty".to_string();
    }
    let applied = changes.iter().filter(|change| change.applied).count();
    let failed = changes
        .iter()
        .filter(|change| change.error.is_some() && change.policy.is_some())
        .count();
    if applied == changes.len() {
        "applied".to_string()
    } else if applied > 0 || failed > 0 {
        "partially_applied".to_string()
    } else {
        "rejected".to_string()
    }
}

fn blocked_commands(proposals: &[OutsideProposal]) -> Vec<Json> {
    proposals
        .iter()
        .filter(|proposal| matches!(proposal.kind, OutsideKind::Command { .. }))
        .map(|proposal| {
            let command = match &proposal.kind {
                OutsideKind::Command { command } => command.clone(),
                _ => String::new(),
            };
            Json::object(vec![
                ("tool", Json::string(&proposal.tool)),
                ("path", Json::from(proposal.path.clone())),
                ("command", Json::string(command)),
                ("raw_input", proposal.raw_input.clone()),
            ])
        })
        .collect()
}

pub fn cost_summary(store: &Store, run_id: &str) -> CostSummary {
    let total = store
        .run(run_id)
        .ok()
        .flatten()
        .map(|detail| detail.run.cost)
        .unwrap_or_default();
    CostSummary::from_total(&total)
}
