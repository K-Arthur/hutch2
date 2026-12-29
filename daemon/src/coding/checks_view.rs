//! Read views for session check configuration and latest check results.

use std::path::PathBuf;

use crate::json::Json;
use crate::supervisor::coding::checks;

use super::CodingWorkspace;
use super::error::CodingError;

pub(crate) fn session_config(
    service: &CodingWorkspace,
    session_id: &str,
) -> Result<Json, CodingError> {
    let record = service
        .sessions
        .get(session_id)
        .ok_or_else(|| CodingError::new("session_not_found", "coding session not found"))?;
    let workspace = PathBuf::from(&record.workspace);
    let config = match checks::load(&workspace) {
        Ok(Some(config)) => Json::object(vec![
            ("available", Json::from(true)),
            (
                "lint",
                Json::Array(
                    config
                        .lint
                        .iter()
                        .map(|command| Json::Array(command.iter().map(Json::string).collect()))
                        .collect(),
                ),
            ),
            (
                "test",
                Json::Array(
                    config
                        .test
                        .iter()
                        .map(|command| Json::Array(command.iter().map(Json::string).collect()))
                        .collect(),
                ),
            ),
        ]),
        Ok(None) => Json::object(vec![
            ("available", Json::from(false)),
            ("lint", Json::Array(Vec::new())),
            ("test", Json::Array(Vec::new())),
        ]),
        Err(error) => {
            return Err(CodingError::new("config_invalid", error));
        }
    };
    Ok(Json::object(vec![
        ("session_id", Json::string(session_id)),
        ("trusted", Json::from(record.trusted)),
        ("config", config),
    ]))
}

pub(crate) fn session_latest(
    service: &CodingWorkspace,
    session_id: &str,
) -> Result<Json, CodingError> {
    let record = service
        .sessions
        .get(session_id)
        .ok_or_else(|| CodingError::new("session_not_found", "coding session not found"))?;
    let runs = service.store.runs().unwrap_or_default();
    let mut latest = None;
    for run in runs
        .iter()
        .filter(|run| run.session_id.as_deref() == Some(session_id))
    {
        if let Some(checks) = latest_for_run(&service.store, &run.run_id) {
            latest = Some((run.run_id.clone(), checks));
            break;
        }
    }
    let config = session_config(service, session_id)
        .ok()
        .and_then(|value| value.get("config").cloned())
        .unwrap_or(Json::Null);
    let _ = record;
    Ok(Json::object(vec![
        ("session_id", Json::string(session_id)),
        (
            "checks",
            latest
                .as_ref()
                .map(|(_, value)| value.clone())
                .unwrap_or(Json::Null),
        ),
        (
            "run_id",
            latest
                .map(|(run_id, _)| Json::string(run_id))
                .unwrap_or(Json::Null),
        ),
        ("config", config),
    ]))
}

fn latest_for_run(store: &crate::store::Store, run_id: &str) -> Option<Json> {
    let records = store.records().ok()?;
    let mut latest = None;
    for record in records {
        if record.get("run_id").and_then(Json::as_str) != Some(run_id) {
            continue;
        }
        let Some(raw) = record.get("raw") else {
            continue;
        };
        if raw.get("artifact_kind").and_then(Json::as_str) == Some("coding_checks") {
            latest = Some(raw.clone());
        }
    }
    latest
}
