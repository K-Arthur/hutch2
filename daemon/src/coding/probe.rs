//! Real ACP handshake probes for installed coding engines.
//! A probe starts the engine, negotiates capabilities and creates (then closes)
//! a throwaway session in an isolated probe directory. It makes no model call.

use std::sync::Arc;

use crate::json::Json;

use super::engine::{AuthMode, EngineId, ModelSource};
use super::engine_state;
use super::error::CodingError;
use super::pool;
use super::protocol;
use super::{CodingWorkspace, ProcessKey, lock};

pub(crate) fn probe_engine(
    service: &Arc<CodingWorkspace>,
    engine: EngineId,
) -> Result<Json, CodingError> {
    let auth_mode = match probe_auth_mode(service, engine) {
        Some(mode) => mode,
        None => {
            let payload = failure(
                engine,
                "engine_auth_required",
                "No supported authentication is available; sign in to the engine or connect a provider.",
            );
            remember_probe(service, engine, &payload);
            return Ok(payload);
        }
    };
    let workspace = service
        .app_data
        .join("coding")
        .join("probe")
        .join(engine.as_str());
    std::fs::create_dir_all(&workspace)
        .map_err(|error| CodingError::backend(format!("cannot create probe workspace: {error}")))?;
    let workspace = std::fs::canonicalize(&workspace)
        .map_err(|error| CodingError::backend(error.to_string()))?;
    let model_source = if auth_mode == AuthMode::Proxy {
        ModelSource::HutchRouter
    } else {
        ModelSource::EngineNative
    };
    let key = ProcessKey {
        engine,
        workspace: workspace.clone(),
        auth_mode,
        model_source,
        trusted: false,
    };
    let key_id = key.id();
    match run_probe(service, &key, engine, &workspace) {
        Ok(result) => {
            pool::shutdown_key(service, &key_id);
            Ok(result)
        }
        Err(error) => {
            pool::shutdown_key(service, &key_id);
            let payload = Json::object(vec![
                ("ok", Json::from(false)),
                ("engine", Json::string(engine.as_str())),
                ("code", Json::string(error.code)),
                ("message", Json::string(error.message)),
                ("auth_mode", Json::string(auth_mode.as_str())),
            ]);
            remember_probe(service, engine, &payload);
            Ok(payload)
        }
    }
}

fn probe_auth_mode(service: &CodingWorkspace, engine: EngineId) -> Option<AuthMode> {
    match engine {
        EngineId::OpenCode => {
            if engine_state::router_model_available(service) {
                Some(AuthMode::Proxy)
            } else {
                Some(AuthMode::External)
            }
        }
        EngineId::CommandCode => {
            if engine_state::command_code_key_available(service) {
                Some(AuthMode::PlanKey)
            } else if super::commandcode::external_login_present() {
                Some(AuthMode::External)
            } else {
                None
            }
        }
    }
}

fn run_probe(
    service: &Arc<CodingWorkspace>,
    key: &ProcessKey,
    engine: EngineId,
    workspace: &std::path::Path,
) -> Result<Json, CodingError> {
    let process = pool::ensure_process(service, key)?;
    let receiver = process.send_request(
        "session/new",
        protocol::session_new_params(workspace, Vec::new()),
    )?;
    let result = pool::wait_reply(receiver, service.settings.start_timeout, "session/new")?;
    let session_id = result
        .get("sessionId")
        .and_then(Json::as_str)
        .ok_or_else(|| CodingError::backend("session/new returned no sessionId"))?
        .to_string();
    let options = super::caps::SessionOptions::parse(&result);
    if let Ok(receiver) =
        process.send_request("session/close", protocol::session_ref_params(&session_id))
    {
        let _ = pool::wait_reply(receiver, service.settings.teardown_timeout, "session/close");
    }
    let capabilities = process
        .capabilities()
        .map(|caps| caps.to_json())
        .unwrap_or(Json::Null);
    let payload = Json::object(vec![
        ("ok", Json::from(true)),
        ("engine", Json::string(engine.as_str())),
        ("auth_mode", Json::string(key.auth_mode.as_str())),
        ("binary", Json::from(key_runtime_binary(service, engine))),
        ("capabilities", capabilities),
        ("session_options", options.to_json()),
        ("session_id", Json::string(session_id)),
        ("probed_at", Json::string(crate::time::now_rfc3339())),
    ]);
    lock(&service.inner)
        .probes
        .insert(engine.as_str().to_string(), payload.clone());
    Ok(payload)
}

fn remember_probe(service: &CodingWorkspace, engine: EngineId, payload: &Json) {
    lock(&service.inner)
        .probes
        .insert(engine.as_str().to_string(), payload.clone());
}

fn key_runtime_binary(service: &CodingWorkspace, engine: EngineId) -> Option<String> {
    let configured = match engine {
        EngineId::OpenCode => service.settings.opencode_binary.as_deref(),
        EngineId::CommandCode => service.settings.command_code_binary.as_deref(),
    };
    super::engine::resolve_binary(engine, configured)
        .ok()
        .map(|path| path.to_string_lossy().to_string())
}

fn failure(engine: EngineId, code: &'static str, message: &str) -> Json {
    Json::object(vec![
        ("ok", Json::from(false)),
        ("engine", Json::string(engine.as_str())),
        ("code", Json::string(code)),
        ("message", Json::string(message)),
    ])
}
