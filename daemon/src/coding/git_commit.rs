//! Policy-gated commit runs for coding workspaces.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use hutch_policy::{Action, ActionClass, Target, TargetKind};

use crate::json::Json;
use crate::policy::{ActionProposal, ApprovalState, GateOutcome};
use crate::store::RunStart;

use super::error::CodingError;
use super::git_commit_record::{finish_commit_run, record_commit};
use super::{CodingWorkspace, git, lock};

struct PreparedCommit {
    workspace: PathBuf,
    text: String,
    files: Option<Vec<String>>,
}

pub(crate) fn commit_workspace(
    service: &Arc<CodingWorkspace>,
    workspace_id: &str,
    message: &str,
    files: Option<&[String]>,
) -> Result<Json, CodingError> {
    let prepared = prepare_commit(service, workspace_id, message, files)?;
    let run_id = service.next_id("run");
    let start = commit_run_start(&run_id, &prepared.text);
    service
        .store
        .start_run(start)
        .map_err(|error| CodingError::backend(error.to_string()))?;
    spawn_commit_thread(service, &run_id, workspace_id, prepared);
    Ok(commit_run_json(service, &run_id, workspace_id))
}
fn prepare_commit(
    service: &CodingWorkspace,
    workspace_id: &str,
    message: &str,
    files: Option<&[String]>,
) -> Result<PreparedCommit, CodingError> {
    let record = service
        .workspaces
        .get(workspace_id)
        .ok_or_else(|| CodingError::new("workspace_not_found", "coding workspace not found"))?;
    let text = message.trim().to_string();
    if text.is_empty() || text.len() > 2000 {
        return Err(CodingError::invalid(
            "commit message must be 1 to 2000 bytes",
        ));
    }
    let workspace = PathBuf::from(&record.path);
    if !git::inspect(&workspace).is_repo {
        return Err(CodingError::new(
            "git_not_repository",
            "this workspace is not a Git repository",
        ));
    }
    let file_list = files.map(<[String]>::to_vec);
    if let Some(list) = &file_list {
        for path in list {
            super::permission::check_inside(&workspace, path)
                .map_err(|_| CodingError::invalid("commit path is outside the workspace"))?;
        }
    }
    Ok(PreparedCommit {
        workspace,
        text,
        files: file_list,
    })
}
fn commit_run_start(run_id: &str, message: &str) -> RunStart {
    RunStart {
        run_id: run_id.to_string(),
        session_id: None,
        prompt: format!("Commit changes: {message}"),
        bot_id: "coding".to_string(),
        backend: "coding-git".to_string(),
        provider: String::new(),
        model: String::new(),
        routing_chain: Vec::new(),
        routing_index: 0,
        turn: 1,
        occurred_at: crate::time::now_rfc3339(),
    }
}
fn spawn_commit_thread(
    service: &Arc<CodingWorkspace>,
    run_id: &str,
    workspace_id: &str,
    prepared: PreparedCommit,
) {
    let worker = Arc::clone(service);
    let worker_run = run_id.to_string();
    let worker_workspace_id = workspace_id.to_string();
    let handle = std::thread::spawn(move || {
        commit_thread(
            &worker,
            &worker_run,
            &prepared.workspace,
            &prepared.text,
            prepared.files.as_deref(),
            &worker_workspace_id,
        );
    });
    let mut joins = lock(&service.turn_joins);
    joins.retain(|join| !join.is_finished());
    joins.push(handle);
}
fn commit_run_json(service: &CodingWorkspace, run_id: &str, workspace_id: &str) -> Json {
    let mut run = service
        .store
        .run(run_id)
        .ok()
        .flatten()
        .map(|detail| detail.run.to_json())
        .unwrap_or_else(|| Json::object(vec![("id", Json::string(run_id))]));
    if let Json::Object(entries) = &mut run {
        entries.push(("workspace_id".to_string(), Json::string(workspace_id)));
    }
    run
}
fn commit_thread(
    service: &CodingWorkspace,
    run_id: &str,
    workspace: &Path,
    message: &str,
    files: Option<&[String]>,
    workspace_id: &str,
) {
    let allowed = commit_policy(service, run_id, workspace, message);
    let outcome = if allowed.0 {
        git::commit(workspace, message, files)
    } else {
        Err(CodingError::new("policy_denied", allowed.1))
    };
    let (passed, summary, sha) = match &outcome {
        Ok(sha) => (true, format!("committed: {sha}"), Some(sha.clone())),
        Err(error) => (false, error.message.clone(), None),
    };
    record_commit(
        service,
        run_id,
        workspace_id,
        message,
        files,
        passed,
        &summary,
        sha,
    );
    finish_commit_run(service, run_id, passed, &summary);
}
fn commit_policy(
    service: &CodingWorkspace,
    run_id: &str,
    workspace: &Path,
    message: &str,
) -> (bool, String) {
    let proposal = commit_proposal(run_id, message);
    let now = crate::time::now_rfc3339();
    match service
        .policy
        .evaluate_coding_action(run_id, workspace, &proposal, &now)
    {
        Ok(GateOutcome::Immediate(decision)) => (
            decision.decision == hutch_policy::Decision::Allow,
            decision.explanation,
        ),
        Ok(GateOutcome::Parked { approval, .. }) => {
            let ttl = service.policy.files().config.park_ttl_seconds;
            match service
                .policy
                .wait_for(&approval.id, ttl, &service.shutdown)
            {
                Ok(decided) => (
                    decided.state == ApprovalState::Approved,
                    format!("approval {}", decided.state.as_str()),
                ),
                Err(error) => (false, format!("approval wait failed: {error}")),
            }
        }
        Err(error) => (false, format!("policy unavailable: {error}")),
    }
}

fn commit_proposal(run_id: &str, message: &str) -> ActionProposal {
    ActionProposal {
        action: Action {
            class: ActionClass::Execute,
            tool: "git_commit".to_string(),
            target: Target {
                kind: TargetKind::Command,
                value: format!("git commit -m {message}"),
                display: Some(format!("git commit: {message}")),
            },
            intent: message.to_string(),
            content_summary: Some(message.to_string()),
            recipients: Vec::new(),
            attachments: Vec::new(),
            amount: None,
            reversible: true,
        },
        summary: format!("git commit: {message}"),
        summary_truncated: false,
        source_approval_id: format!("commit-{run_id}"),
        correlated_tool_call_id: None,
    }
}
