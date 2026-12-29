//! Policy-gated execution of workspace check commands.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use hutch_policy::{Action, ActionClass, Target, TargetKind};

use crate::json::Json;
use crate::store::payload::CostSummary;
use crate::store::{EventType, RecordDraft, Source};
use crate::supervisor::coding::checks::{self, ChecksConfig};

use super::CodingWorkspace;
use super::checks::CheckOutcome;
use super::error::CodingError;

const CHECK_TIMEOUT: Duration = Duration::from_secs(300);

pub(crate) fn execute(
    service: &Arc<CodingWorkspace>,
    run_id: &str,
    workspace: &Path,
    config: &ChecksConfig,
) -> Result<CheckOutcome, CodingError> {
    let (allowed, blocked) = gate_commands(service, run_id, workspace, config);
    let deadline = Instant::now() + CHECK_TIMEOUT;
    let executed = checks::run_commands(workspace, deadline, &allowed);
    let mut results = checks::results_json(&executed)
        .as_array()
        .map(<[Json]>::to_vec)
        .unwrap_or_default();
    let executed_count = results.len();
    results.extend(blocked.iter().cloned());
    let passed = blocked.is_empty() && checks::all_passed(&executed);
    let summary = format!(
        "{} command(s) run, {} blocked, {}",
        executed_count,
        blocked.len(),
        if passed { "all passed" } else { "failed" }
    );
    Ok(CheckOutcome {
        results,
        passed,
        summary,
    })
}

fn gate_commands(
    service: &Arc<CodingWorkspace>,
    run_id: &str,
    workspace: &Path,
    config: &ChecksConfig,
) -> (ChecksConfig, Vec<Json>) {
    let mut allowed = ChecksConfig {
        lint: Vec::new(),
        test: Vec::new(),
    };
    let mut blocked = Vec::new();
    gate(
        service,
        run_id,
        workspace,
        &config.lint,
        "lint",
        &mut allowed.lint,
        &mut blocked,
    );
    gate(
        service,
        run_id,
        workspace,
        &config.test,
        "test",
        &mut allowed.test,
        &mut blocked,
    );
    (allowed, blocked)
}

fn gate(
    service: &Arc<CodingWorkspace>,
    run_id: &str,
    workspace: &Path,
    commands: &[Vec<String>],
    kind: &str,
    allowed: &mut Vec<Vec<String>>,
    blocked: &mut Vec<Json>,
) {
    for command in commands {
        match decide(service, run_id, workspace, command) {
            Ok((true, _)) => allowed.push(command.clone()),
            Ok((false, reason)) => blocked.push(blocked_json(kind, command, &reason)),
            Err(error) => blocked.push(blocked_json(kind, command, &error)),
        }
    }
}

fn decide(
    service: &Arc<CodingWorkspace>,
    run_id: &str,
    workspace: &Path,
    command: &[String],
) -> Result<(bool, String), String> {
    let proposal = check_proposal(run_id, command);
    let now = crate::time::now_rfc3339();
    let outcome = service
        .policy
        .evaluate_coding_action(run_id, workspace, &proposal, &now)
        .map_err(|error| error.to_string())?;
    match outcome {
        crate::policy::GateOutcome::Immediate(decision) => {
            let allowed = decision.decision == hutch_policy::Decision::Allow;
            Ok((allowed, decision.explanation))
        }
        crate::policy::GateOutcome::Parked { approval, .. } => wait_approval(service, &approval.id),
    }
}

fn check_proposal(run_id: &str, command: &[String]) -> crate::policy::ActionProposal {
    let text = command.join(" ");
    let first = command.first().map(String::as_str).unwrap_or("");
    let binary = first.rsplit('/').next().unwrap_or(first);
    let class = if matches!(binary, "rm" | "rmdir" | "unlink") {
        ActionClass::Delete
    } else {
        ActionClass::Execute
    };
    let action = Action {
        class,
        tool: "check".to_string(),
        target: Target {
            kind: TargetKind::Command,
            value: text.clone(),
            display: Some(text.clone()),
        },
        intent: "run the project checks configured in .hutch/checks.json".to_string(),
        content_summary: Some(text.clone()),
        recipients: Vec::new(),
        attachments: Vec::new(),
        amount: None,
        reversible: class != ActionClass::Delete,
    };
    crate::policy::ActionProposal {
        action,
        summary: format!("project check: {text}"),
        summary_truncated: false,
        source_approval_id: format!("check-{run_id}-{}", crate::time::unix_millis()),
        correlated_tool_call_id: None,
    }
}

fn wait_approval(
    service: &Arc<CodingWorkspace>,
    approval_id: &str,
) -> Result<(bool, String), String> {
    let ttl = service.policy.files().config.park_ttl_seconds;
    match service.policy.wait_for(approval_id, ttl, &service.shutdown) {
        Ok(decided) => {
            let allowed = decided.state == crate::policy::ApprovalState::Approved;
            let reason = if allowed {
                String::new()
            } else {
                format!("approval {}", decided.state.as_str())
            };
            Ok((allowed, reason))
        }
        Err(error) => Err(format!("approval wait failed: {error}")),
    }
}

pub(crate) fn record_outcome(
    store: &crate::store::Store,
    run_id: &str,
    passed: bool,
    results: &[Json],
) {
    let raw = Json::object(vec![
        ("artifact_kind", Json::string("coding_checks")),
        ("passed", Json::from(passed)),
        ("results", Json::Array(results.to_vec())),
    ]);
    let _ = store.append_unmapped(run_id, "hutch:coding", "coding checks", raw);
}

pub(crate) fn finish_run(
    service: &Arc<CodingWorkspace>,
    run_id: &str,
    session_id: &str,
    passed: bool,
    summary: &str,
) {
    let ended_at = crate::time::now_rfc3339();
    let stop = if passed { "end_turn" } else { "error" };
    let payload =
        crate::store::payload::run_ended(stop, summary, 0, true, &ended_at, CostSummary::unknown());
    let draft = RecordDraft::new(
        EventType::RunEnded,
        run_id,
        &ended_at,
        Source::hutch("coding"),
        payload,
    )
    .with_session(session_id);
    let _ = service.store.append(draft);
    let _ = service.policy.withdraw_run(run_id, "checks finished");
}

fn blocked_json(kind: &str, command: &[String], reason: &str) -> Json {
    Json::object(vec![
        ("kind", Json::string(kind)),
        (
            "command",
            Json::Array(command.iter().map(Json::string).collect()),
        ),
        ("exit_code", Json::Null),
        ("passed", Json::from(false)),
        ("output_tail", Json::string(reason)),
    ])
}
