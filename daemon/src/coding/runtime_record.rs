//! Durable session record construction for a newly opened engine session.

use crate::json::Json;

use super::CodingWorkspace;
use super::engine::ModelSource;
use super::git;
use super::runtime::{CreateSessionRequest, Resolved};
use super::session::SessionRecord;

#[allow(clippy::too_many_arguments)]
pub(super) fn session_record(
    service: &CodingWorkspace,
    resolved: &Resolved,
    request: &CreateSessionRequest,
    process: &super::process::Process,
    session_id: &str,
    engine_session_id: &str,
    options: super::caps::SessionOptions,
    selection: super::selections::Selection,
) -> SessionRecord {
    let now = crate::time::now_rfc3339();
    let summary = git::inspect(&resolved.key.workspace);
    SessionRecord {
        session_id: session_id.to_string(),
        engine: resolved.engine.as_str().to_string(),
        workspace_id: resolved.workspace.id.clone(),
        workspace: resolved.workspace.path.clone(),
        branch: resolved.workspace.branch.clone().or(summary.branch),
        worktree_branch: resolved.workspace.branch.clone(),
        engine_session_id: engine_session_id.to_string(),
        auth_mode: resolved.auth_mode.as_str().to_string(),
        model_source: resolved.model_source.as_str().to_string(),
        provider: provider_name(service, resolved),
        model: selection.model.clone(),
        mode: selection.mode.clone(),
        effort: selection.effort.clone(),
        trusted: resolved.workspace.trusted,
        warning: resolved.warning.clone(),
        capabilities: process
            .capabilities()
            .map(|caps| caps.to_json())
            .unwrap_or(Json::Null),
        options: options.to_json(),
        created_at: now.clone(),
        updated_at: now,
        last_run_id: None,
        first_run_id: None,
        title: request
            .title
            .clone()
            .filter(|value| !value.trim().is_empty()),
    }
}

fn provider_name(_service: &CodingWorkspace, resolved: &Resolved) -> Option<String> {
    if resolved.model_source == ModelSource::HutchRouter {
        crate::supervisor::coding::settings::select_model(&_service.app_data, "default")
            .ok()
            .map(|(provider, _)| provider)
    } else {
        None
    }
}
