//! Project checks (`.hutch/checks.json`) executed through the existing argv
//! runner, gated command by command through the PolicyGate.
//!
//! Repository check files are untrusted project input, so a workspace must be
//! explicitly trusted before checks run. Each command still passes policy and
//! stays confined to the selected workspace.

use std::path::PathBuf;
use std::sync::Arc;

use crate::json::Json;
use crate::store::RunStart;
use crate::supervisor::coding::checks;

use super::CodingWorkspace;
use super::checks_exec::{execute, finish_run, record_outcome};
pub(crate) use super::checks_view::{session_config, session_latest};
use super::error::CodingError;
use super::lock;

pub struct CheckOutcome {
    pub results: Vec<Json>,
    pub passed: bool,
    pub summary: String,
}
pub(crate) fn start_checks(
    service: &Arc<CodingWorkspace>,
    session_id: &str,
) -> Result<Json, CodingError> {
    let (record, workspace) = check_scope(service, session_id)?;
    let Some(config) = load_config(&workspace)? else {
        return Ok(Json::object(vec![
            ("available", Json::from(false)),
            (
                "message",
                Json::string(".hutch/checks.json is not present in this workspace"),
            ),
            ("run", Json::Null),
        ]));
    };
    let run_id = begin_run(service, session_id, &record)?;
    spawn_checks(service, &run_id, session_id, workspace, config);
    Ok(Json::object(vec![
        ("available", Json::from(true)),
        ("run", run_json(service, &run_id, session_id)),
    ]))
}
fn check_scope(
    service: &CodingWorkspace,
    session_id: &str,
) -> Result<(crate::coding::SessionRecord, PathBuf), CodingError> {
    let record = service
        .sessions
        .get(session_id)
        .ok_or_else(|| CodingError::new("session_not_found", "coding session not found"))?;
    if !record.trusted {
        return Err(CodingError::new(
            "workspace_untrusted",
            "trust this workspace before running the repository's check configuration",
        ));
    }
    let workspace = PathBuf::from(&record.workspace);
    if !workspace.is_dir() {
        return Err(CodingError::new(
            "workspace_missing",
            format!("workspace {} is no longer available", workspace.display()),
        ));
    }
    Ok((record, workspace))
}
fn load_config(workspace: &std::path::Path) -> Result<Option<checks::ChecksConfig>, CodingError> {
    checks::load(workspace).map_err(|error| CodingError::new("config_invalid", error))
}
fn begin_run(
    service: &CodingWorkspace,
    session_id: &str,
    record: &crate::coding::SessionRecord,
) -> Result<String, CodingError> {
    let run_id = service.next_id("run");
    let start = RunStart {
        run_id: run_id.clone(),
        session_id: Some(session_id.to_string()),
        prompt: "Run project checks".to_string(),
        bot_id: "coding".to_string(),
        backend: format!("{}-checks", record.engine),
        provider: record.provider.clone().unwrap_or_default(),
        model: record.model.clone().unwrap_or_default(),
        routing_chain: Vec::new(),
        routing_index: 0,
        turn: session_run_count(service, session_id) + 1,
        occurred_at: crate::time::now_rfc3339(),
    };
    service
        .store
        .start_run(start)
        .map_err(|error| CodingError::backend(error.to_string()))?;
    service
        .sessions
        .update(session_id, &service.store, |item| {
            if item.first_run_id.is_none() {
                item.first_run_id = Some(run_id.clone());
            }
            item.last_run_id = Some(run_id.clone());
        })?;
    Ok(run_id)
}

fn spawn_checks(
    service: &Arc<CodingWorkspace>,
    run_id: &str,
    session_id: &str,
    workspace: PathBuf,
    config: checks::ChecksConfig,
) {
    let service_clone = Arc::clone(service);
    let thread_run = run_id.to_string();
    let thread_session = session_id.to_string();
    let handle = std::thread::spawn(move || {
        let outcome = execute(&service_clone, &thread_run, &workspace, &config);
        let (passed, results, summary) = match outcome {
            Ok(outcome) => (outcome.passed, outcome.results, outcome.summary),
            Err(error) => (false, Vec::new(), error.message),
        };
        record_outcome(&service_clone.store, &thread_run, passed, &results);
        finish_run(
            &service_clone,
            &thread_run,
            &thread_session,
            passed,
            &summary,
        );
    });
    let mut joins = lock(&service.turn_joins);
    joins.retain(|join| !join.is_finished());
    joins.push(handle);
}

fn run_json(service: &CodingWorkspace, run_id: &str, session_id: &str) -> Json {
    let mut run = service
        .store
        .run(run_id)
        .ok()
        .flatten()
        .map(|detail| detail.run.to_json())
        .unwrap_or_else(|| Json::object(vec![("id", Json::string(run_id))]));
    if let Json::Object(entries) = &mut run {
        entries.push(("coding_session_id".to_string(), Json::string(session_id)));
    }
    run
}

pub(crate) fn session_run_count(service: &CodingWorkspace, session_id: &str) -> u32 {
    service
        .store
        .runs()
        .unwrap_or_default()
        .iter()
        .filter(|run| run.session_id.as_deref() == Some(session_id))
        .count()
        .try_into()
        .unwrap_or(1)
}
