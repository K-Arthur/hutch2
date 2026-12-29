//! Coding session creation, restoration, messaging and cancellation.

use std::sync::Arc;
use std::time::Instant;

use crate::json::Json;

use super::engine::{AuthMode, EngineId, ModelSource};
use super::engine_state;
use super::error::CodingError;
use super::pool;
use super::runtime_open::open_engine_session;
use super::runtime_record::session_record;
use super::workspace::WorkspaceRecord;
use super::{CodingWorkspace, ProcessKey, lock};

#[derive(Clone, Debug)]
pub struct CreateSessionRequest {
    pub engine: String,
    pub workspace_id: String,
    pub mode: Option<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub model_source: Option<String>,
    pub auth_mode: Option<String>,
    pub title: Option<String>,
    pub zdr: Option<bool>,
}

impl CreateSessionRequest {
    pub fn parse(body: &Json) -> Result<Self, CodingError> {
        let entries = body
            .as_object()
            .ok_or_else(|| CodingError::invalid("the body must be a JSON object"))?;
        let allowed = [
            "engine",
            "workspace_id",
            "mode",
            "model",
            "effort",
            "model_source",
            "auth_mode",
            "title",
            "zdr",
        ];
        for (key, _) in entries {
            if !allowed.contains(&key.as_str()) {
                return Err(CodingError::invalid(format!("unknown field {key}")));
            }
        }
        Ok(Self {
            engine: required(body, "engine")?,
            workspace_id: required(body, "workspace_id")?,
            mode: optional(body, "mode")?,
            model: optional(body, "model")?,
            effort: optional(body, "effort")?,
            model_source: optional(body, "model_source")?,
            auth_mode: optional(body, "auth_mode")?,
            title: optional(body, "title")?,
            zdr: match body.get("zdr") {
                None | Some(Json::Null) => None,
                Some(Json::Bool(value)) => Some(*value),
                Some(_) => return Err(CodingError::invalid("zdr must be a boolean")),
            },
        })
    }
}

pub(super) struct Resolved {
    pub(super) engine: EngineId,
    pub(super) workspace: WorkspaceRecord,
    pub(super) model_source: ModelSource,
    pub(super) auth_mode: AuthMode,
    pub(super) key: ProcessKey,
    pub(super) warning: Option<String>,
}

fn resolve(
    service: &CodingWorkspace,
    request: &CreateSessionRequest,
) -> Result<Resolved, CodingError> {
    let engine = EngineId::parse(&request.engine)?;
    let workspace = service
        .workspaces
        .get(&request.workspace_id)
        .ok_or_else(|| CodingError::new("workspace_not_found", "coding workspace not found"))?;
    let path = std::path::PathBuf::from(&workspace.path);
    if !path.is_dir() {
        return Err(CodingError::new(
            "workspace_missing",
            format!("workspace {} is no longer a directory", path.display()),
        ));
    }
    let model_source = resolve_source(service, engine, request.model_source.as_deref())?;
    let auth_mode = resolve_auth(service, engine, model_source, request.auth_mode.as_deref())?;
    let warning = pool::auth_warning(engine, auth_mode);
    let key = ProcessKey {
        engine,
        workspace: path,
        auth_mode,
        model_source,
        trusted: workspace.trusted,
    };
    Ok(Resolved {
        engine,
        workspace,
        model_source,
        auth_mode,
        key,
        warning,
    })
}

fn resolve_source(
    service: &CodingWorkspace,
    engine: EngineId,
    raw: Option<&str>,
) -> Result<ModelSource, CodingError> {
    if let Some(value) = raw.filter(|value| !value.trim().is_empty()) {
        return ModelSource::parse(value)
            .ok_or_else(|| CodingError::invalid(format!("unknown model_source {value}")));
    }
    Ok(match engine {
        EngineId::OpenCode if engine_state::router_model_available(service) => {
            ModelSource::HutchRouter
        }
        _ => ModelSource::EngineNative,
    })
}

fn resolve_auth(
    _service: &CodingWorkspace,
    engine: EngineId,
    source: ModelSource,
    raw: Option<&str>,
) -> Result<AuthMode, CodingError> {
    let mode = match raw.filter(|value| !value.trim().is_empty()) {
        Some(value) => AuthMode::parse(value)
            .ok_or_else(|| CodingError::invalid(format!("unknown auth_mode {value}")))?,
        None => match (engine, source) {
            (EngineId::OpenCode, ModelSource::HutchRouter) => AuthMode::Proxy,
            (EngineId::OpenCode, ModelSource::EngineNative) => AuthMode::External,
            (EngineId::CommandCode, _) => AuthMode::PlanKey,
        },
    };
    match (engine, source, mode) {
        (_, ModelSource::HutchRouter, AuthMode::Proxy) if engine == EngineId::OpenCode => Ok(mode),
        (EngineId::OpenCode, ModelSource::EngineNative, AuthMode::External) => Ok(mode),
        (EngineId::CommandCode, ModelSource::EngineNative, AuthMode::PlanKey) => Ok(mode),
        (EngineId::CommandCode, ModelSource::EngineNative, AuthMode::External) => {
            if !super::commandcode::external_login_present() {
                return Err(CodingError::new(
                    "engine_auth_required",
                    "Command Code is not signed in; add a plan key or sign in with `cmd login` first",
                ));
            }
            Ok(mode)
        }
        (_, ModelSource::HutchRouter, _) => Err(CodingError::new(
            "unsupported_capability",
            "hutch_router is available only for OpenCode in proxy auth mode",
        )),
        _ => Err(CodingError::new(
            "unsupported_capability",
            "the selected engine does not support that auth mode",
        )),
    }
}

pub(crate) fn create_session(
    service: &Arc<CodingWorkspace>,
    request: CreateSessionRequest,
) -> Result<Json, CodingError> {
    let resolved = resolve(service, &request)?;
    let key_id = resolved.key.id();
    let process = pool::ensure_process(service, &resolved.key)?;
    let session_id_temp = format!("pending-{}", service.next_id("cs"));
    pool::evict_session_slot(service, &key_id, &session_id_temp)?;
    let (engine_session_id, options, selection) = open_engine_session(
        service,
        &process,
        resolved.engine,
        &request,
        &resolved.key.workspace,
    )?;
    let session_id = service.next_id("cs");
    let record = session_record(
        service,
        &resolved,
        &request,
        &process,
        &session_id,
        &engine_session_id,
        options,
        selection,
    );
    service.sessions.insert(record, &service.store)?;
    let live = Arc::new(super::LiveSession {
        session_id: session_id.clone(),
        engine_session_id,
        process_key: key_id,
        workspace: resolved.key.workspace.clone(),
        active: std::sync::Mutex::new(None),
        last_used: std::sync::Mutex::new(Instant::now()),
    });
    lock(&service.inner)
        .live_sessions
        .insert(session_id.clone(), live);
    super::views::session_view(service, &session_id)
}

fn required(body: &Json, key: &str) -> Result<String, CodingError> {
    body.get(key)
        .and_then(Json::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .ok_or_else(|| CodingError::invalid(format!("{key} is required")))
}

fn optional(body: &Json, key: &str) -> Result<Option<String>, CodingError> {
    match body.get(key) {
        None | Some(Json::Null) => Ok(None),
        Some(Json::String(value)) => {
            Ok(Some(value.trim().to_string()).filter(|item| !item.is_empty()))
        }
        Some(_) => Err(CodingError::invalid(format!("{key} must be a string"))),
    }
}
