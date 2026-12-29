//! JSON views for engines, workspaces and sessions.
//!
//! Session status, run counts and titles are derived from the transcript
//! store (`run.started` / `run.ended` / pending approvals), never cached in the
//! client or stored as a second status field.

use crate::json::Json;
use crate::store::RunView;

use super::engine::EngineId;
use super::engine_state;
use super::session::SessionRecord;
use super::workspace::WorkspaceRecord;
use super::{CodingWorkspace, lock};

pub(crate) fn engine_list(service: &CodingWorkspace) -> Json {
    let engines: Vec<Json> = EngineId::all()
        .into_iter()
        .map(|engine| {
            let state = engine_state::inspect(service, engine);
            engine_state::state_json(service, &state)
        })
        .collect();
    let processes = {
        let inner = lock(&service.inner);
        inner
            .processes
            .values()
            .map(|process| {
                Json::object(vec![
                    ("engine", Json::string(process.engine.as_str())),
                    ("pid", Json::from(process.pid)),
                    (
                        "workspace",
                        Json::string(process.workspace.to_string_lossy().to_string()),
                    ),
                    ("alive", Json::from(process.is_alive())),
                    ("idle_ms", Json::from(process.idle_for().as_millis() as u64)),
                ])
            })
            .collect::<Vec<_>>()
    };
    Json::object(vec![
        ("engines", Json::Array(engines)),
        ("processes", Json::Array(processes)),
        (
            "pool",
            Json::object(vec![
                ("max_processes", Json::from(service.settings.max_processes)),
                (
                    "max_sessions_per_process",
                    Json::from(service.settings.max_sessions_per_process),
                ),
                (
                    "idle_close_seconds",
                    Json::from(service.settings.idle_close.as_secs()),
                ),
            ]),
        ),
        (
            "defaults",
            Json::object(vec![
                ("engine", Json::string("opencode")),
                ("mode", Json::string("build")),
                ("effort", Json::string("high")),
            ]),
        ),
    ])
}

pub(crate) fn workspaces_json(service: &CodingWorkspace) -> Json {
    let items: Vec<Json> = service
        .workspaces
        .list()
        .iter()
        .map(|record| workspace_view(service, record))
        .collect();
    Json::object(vec![("workspaces", Json::Array(items))])
}

pub(crate) fn workspace_view(service: &CodingWorkspace, record: &WorkspaceRecord) -> Json {
    let mut value = service.workspaces.view(record);
    let sessions = service
        .sessions
        .list()
        .into_iter()
        .filter(|session| session.workspace_id == record.id)
        .count();
    if let Json::Object(entries) = &mut value {
        entries.push(("session_count".to_string(), Json::from(sessions)));
    }
    value
}

pub(crate) fn sessions_json(service: &CodingWorkspace, workspace_id: Option<&str>) -> Json {
    let items: Vec<Json> = service
        .sessions
        .list()
        .iter()
        .filter(|record| workspace_id.is_none_or(|id| record.workspace_id == id))
        .map(|record| session_json(service, record, false))
        .collect();
    Json::object(vec![("sessions", Json::Array(items))])
}

pub(crate) fn session_view(
    service: &CodingWorkspace,
    session_id: &str,
) -> Result<Json, super::CodingError> {
    let record = service
        .sessions
        .get(session_id)
        .ok_or_else(|| super::CodingError::new("session_not_found", "coding session not found"))?;
    Ok(session_json(service, &record, true))
}

fn session_json(service: &CodingWorkspace, record: &SessionRecord, detail: bool) -> Json {
    let runs = runs_for_session(service, &record.session_id);
    let latest = runs.first();
    let oldest = runs.last();
    let status = session_status(latest);
    let title = record
        .title
        .clone()
        .or_else(|| oldest.map(|run| first_line(&run.prompt)))
        .unwrap_or_else(|| record.engine.clone());
    let live = lock(&service.inner)
        .live_sessions
        .get(&record.session_id)
        .cloned();
    let loaded = live.is_some();
    let mut entries = vec![
        ("session_id", Json::string(&record.session_id)),
        ("engine", Json::string(&record.engine)),
        ("workspace_id", Json::string(&record.workspace_id)),
        ("workspace", Json::string(&record.workspace)),
        ("branch", Json::from(record.branch.clone())),
        (
            "worktree_branch",
            Json::from(record.worktree_branch.clone()),
        ),
        ("engine_session_id", Json::string(&record.engine_session_id)),
        ("auth_mode", Json::string(&record.auth_mode)),
        ("model_source", Json::string(&record.model_source)),
        ("provider", Json::from(record.provider.clone())),
        ("model", Json::from(record.model.clone())),
        ("mode", Json::from(record.mode.clone())),
        ("effort", Json::from(record.effort.clone())),
        ("trusted", Json::from(record.trusted)),
        ("warning", Json::from(record.warning.clone())),
        ("title", Json::string(title)),
        ("status", Json::string(status)),
        ("run_count", Json::from(runs.len() as u64)),
        ("loaded", Json::from(loaded)),
        ("created_at", Json::string(&record.created_at)),
        ("updated_at", Json::string(&record.updated_at)),
        ("last_run_id", Json::from(record.last_run_id.clone())),
        ("first_run_id", Json::from(record.first_run_id.clone())),
    ];
    if detail {
        entries.push(("capabilities", record.capabilities.clone()));
        entries.push(("modes", modes_summary(&record.options)));
        entries.push((
            "runs",
            Json::Array(runs.iter().map(RunView::to_json).collect()),
        ));
    }
    Json::Object(
        entries
            .into_iter()
            .map(|(key, value)| (key.to_string(), value))
            .collect(),
    )
}

fn runs_for_session(service: &CodingWorkspace, session_id: &str) -> Vec<RunView> {
    service
        .store
        .runs()
        .unwrap_or_default()
        .into_iter()
        .filter(|run| run.session_id.as_deref() == Some(session_id))
        .collect()
}

fn session_status(latest: Option<&RunView>) -> &'static str {
    let Some(run) = latest else {
        return "idle";
    };
    if run.terminal {
        return match run.state {
            "completed" => "done",
            "cancelled" => "cancelled",
            "failed" | "interrupted" => "failed",
            _ => "failed",
        };
    }
    match run.state {
        "waiting_approval" => "needs_you",
        "running" | "starting" => "working",
        _ => "working",
    }
}

fn first_line(prompt: &str) -> String {
    let line = prompt.lines().next().unwrap_or(prompt).trim();
    if line.chars().count() > 80 {
        line.chars().take(79).collect::<String>() + "…"
    } else {
        line.to_string()
    }
}

fn modes_summary(options: &Json) -> Json {
    Json::object(vec![
        (
            "available",
            options
                .get("modes")
                .cloned()
                .unwrap_or(Json::Array(Vec::new())),
        ),
        (
            "current",
            options.get("current_mode").cloned().unwrap_or(Json::Null),
        ),
    ])
}
