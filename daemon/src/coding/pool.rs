//! Process pool for ACP coding engines.
//!
//! One process per (engine, workspace, auth/model-source/trust) variant;
//! sessions share it and idle resources are evicted before a slot is refused.
use crate::json::Json;
use crate::provider::proxy::Principal;
use std::sync::Arc;
use std::sync::mpsc::Receiver;
use std::time::Duration;

use super::commandcode;
use super::engine::{AuthMode, EngineId, EngineLaunch, LaunchInput, process_runtime_dir};
use super::error::CodingError;
use super::opencode;
use super::pool_lifecycle::revoke_principal;
use super::process::{Process, RequestRouter};
use super::protocol;
use super::{CodingWorkspace, ProcessKey, lock};

pub(crate) use super::pool_lifecycle::{evict_session_slot, reap_all, reap_idle, shutdown_key};

pub(crate) fn wait_reply(
    receiver: Receiver<Result<Json, String>>,
    timeout: Duration,
    label: &str,
) -> Result<Json, CodingError> {
    match receiver.recv_timeout(timeout) {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(error)) => Err(map_engine_error(&error, label)),
        Err(_) => Err(CodingError::backend(format!("{label} timed out"))),
    }
}

pub(crate) fn map_engine_error(error: &str, label: &str) -> CodingError {
    let lower = error.to_ascii_lowercase();
    if lower.contains("not authenticated")
        || lower.contains("authentication")
        || lower.contains("unauthorized")
    {
        return CodingError::new(
            "engine_auth_required",
            format!("{label}: {error}; sign in to the engine or choose another auth mode"),
        );
    }
    CodingError::backend(format!("{label}: {error}"))
}

pub(crate) fn ensure_process(
    service: &Arc<CodingWorkspace>,
    key: &ProcessKey,
) -> Result<Arc<Process>, CodingError> {
    reap_idle(service);
    let key_id = key.id();
    if let Some(process) = alive_process(service, &key_id) {
        return Ok(process);
    }
    let principal_id = {
        let mut inner = lock(&service.inner);
        let id = inner.next_process;
        inner.next_process += 1;
        format!("coding-proc-{id}")
    };
    let (launch, token_used) = build_launch(service, key, &principal_id)?;
    let _ = token_used;
    if let Err(error) = enforce_pool_limit(service, &key_id) {
        revoke_principal(service, &principal_id);
        return Err(error);
    }
    let runtime_dir = process_runtime_dir(&service.app_data, key.engine, &key.runtime_hash());
    let launch = EngineLaunch {
        runtime_dir,
        ..launch
    };
    let scrubber = service.policy.scrubber();
    let weak = Arc::downgrade(service);
    let router: RequestRouter = Arc::new(move |process, id, method, params| match weak.upgrade() {
        Some(service) => {
            super::runtime_turn::handle_server_request(&service, process, id, method, params)
        }
        None => {
            let response = protocol::error_response_value(&id, -32000, "coding workspace stopped");
            let _ = process.send_response(&response);
        }
    });
    let process = Process::spawn(
        key.engine,
        key.workspace.clone(),
        principal_id.clone(),
        &launch,
        scrubber,
        router,
    )?;
    if let Err(error) = initialize(service, &process) {
        process.shutdown(service.settings.teardown_timeout);
        revoke_principal(service, &principal_id);
        return Err(error);
    }
    lock(&service.inner)
        .processes
        .insert(key_id, Arc::clone(&process));
    Ok(process)
}

fn alive_process(service: &Arc<CodingWorkspace>, key_id: &str) -> Option<Arc<Process>> {
    let mut dead = None;
    let live = {
        let inner = lock(&service.inner);
        inner.processes.get(key_id).cloned()
    };
    match live {
        Some(process) if process.is_alive() => {
            process.touch();
            Some(process)
        }
        Some(process) => {
            dead = Some(process);
            None
        }
        None => None,
    }
    .or_else(|| {
        if let Some(process) = dead {
            let principal = process.principal_id.clone();
            lock(&service.inner).processes.remove(key_id);
            process.shutdown(Duration::from_millis(100));
            revoke_principal(service, &principal);
        }
        None
    })
}

fn initialize(service: &Arc<CodingWorkspace>, process: &Arc<Process>) -> Result<(), CodingError> {
    let receiver = process.send_request("initialize", protocol::initialize_params())?;
    let result = wait_reply(receiver, service.settings.start_timeout, "initialize")?;
    process.set_capabilities(super::caps::AgentCapabilities::parse(&result));
    Ok(())
}

fn build_launch(
    service: &Arc<CodingWorkspace>,
    key: &ProcessKey,
    principal_id: &str,
) -> Result<(EngineLaunch, bool), CodingError> {
    let proxy = key.auth_mode == AuthMode::Proxy;
    let proxy_token = if proxy {
        Some(
            service
                .attribution
                .mint(Principal::Run(principal_id.to_string()))
                .map_err(CodingError::backend)?,
        )
    } else {
        None
    };
    let router_model = if proxy {
        let (_, model) =
            crate::supervisor::coding::settings::select_model(&service.app_data, "default")
                .map_err(|error| CodingError::new(error.code, error.message))?;
        Some(model)
    } else {
        None
    };
    let plan_key = if key.engine == EngineId::CommandCode && key.auth_mode == AuthMode::PlanKey {
        Some(resolve_command_code_key(service)?)
    } else {
        None
    };
    let binary = match key.engine {
        EngineId::OpenCode => service.settings.opencode_binary.clone(),
        EngineId::CommandCode => service.settings.command_code_binary.clone(),
    };
    let input = LaunchInput {
        app_data: service.app_data.clone(),
        process_key: key.runtime_hash(),
        binary,
        auth_mode: key.auth_mode,
        trusted: key.trusted,
        zdr: service.settings.zdr,
        proxy_token,
        proxy_base: Some(service.proxy_base.clone()),
        router_model,
        plan_key,
    };
    let launch = match key.engine {
        EngineId::OpenCode => opencode::launch(&input)?,
        EngineId::CommandCode => commandcode::launch(&input)?,
    };
    Ok((launch, proxy))
}

pub(crate) fn resolve_command_code_key(service: &CodingWorkspace) -> Result<String, CodingError> {
    let provider = crate::subscription::plan_key::provider("commandcode")
        .ok_or_else(|| CodingError::backend("Command Code plan descriptor is missing"))?;
    let reference = crate::subscription::plan_key::credential_ref(&provider);
    service.credentials.plan_key_resolve(&reference).map_err(|_| {
        CodingError::new(
            "engine_auth_required",
            "Command Code has no plan key; add one in Coding engines or opt into external login",
        )
    })
}

fn enforce_pool_limit(service: &Arc<CodingWorkspace>, _new_key: &str) -> Result<(), CodingError> {
    let mut candidates = Vec::new();
    {
        let inner = lock(&service.inner);
        let live_keys: Vec<String> = inner
            .live_sessions
            .values()
            .map(|s| s.process_key.clone())
            .collect();
        if inner.processes.len() < service.settings.max_processes {
            return Ok(());
        }
        for (key_id, process) in &inner.processes {
            if live_keys.iter().any(|key| key == key_id) {
                continue;
            }
            candidates.push((key_id.clone(), process.idle_for(), Arc::clone(process)));
        }
    }
    candidates.sort_by_key(|(_, idle, _)| *idle);
    let Some((key_id, _, process)) = candidates.last().cloned() else {
        return Err(CodingError::new(
            "session_pool_full",
            "all coding engine processes are in use; cancel or finish a session first",
        ));
    };
    lock(&service.inner).processes.remove(&key_id);
    let principal = process.principal_id.clone();
    process.shutdown(service.settings.teardown_timeout);
    revoke_principal(service, &principal);
    Ok(())
}

pub(crate) fn auth_warning(engine: EngineId, auth_mode: AuthMode) -> Option<String> {
    if auth_mode != AuthMode::External {
        return None;
    }
    Some(match engine {
        EngineId::OpenCode => {
            "OpenCode engine-native auth uses your OpenCode login and data folder; sessions may appear in OpenCode."
                .to_string()
        }
        EngineId::CommandCode => {
            "Command Code uses your existing Command Code login in ~/.commandcode and shares its sessions and trusted folders; Hutch warns before this opt-in."
                .to_string()
        }
    })
}
