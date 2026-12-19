use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tauri::{AppHandle, State};

use crate::AppState;
use crate::{local_models, platform, practice, provider_catalog, provider_setup, service, setup};

#[tauri::command(async)]
pub fn onboarding_status(state: State<'_, AppState>) -> Value {
    setup::status(&state.app_data)
}

#[tauri::command(async)]
pub fn onboarding_options(state: State<'_, AppState>) -> Value {
    let (providers, subscriptions, catalog_error) = match provider_catalog::catalog(&state.app_data)
    {
        Ok(catalog) => (
            provider_catalog::hosted_options(&catalog),
            catalog.get("subscriptions").cloned().unwrap_or(json!([])),
            Value::Null,
        ),
        Err(error) => (json!([]), json!([]), json!(error)),
    };
    json!({
        "providers": providers,
        "subscriptions": subscriptions,
        "catalog_error": catalog_error,
        "default_workspace": setup::default_workspace().to_string_lossy(),
        "permissions": platform::permissions(&state.app_data),
        "first_run_prompt": "Reply with one short sentence about what you can help with. Do not call any tools.",
        "download_suggestions": [
            { "model": "qwen2.5:0.5b", "note": "Small and quick; good for a first local run." },
            { "model": "llama3.2:1b", "note": "A little larger; better answers." }
        ],
    })
}

#[tauri::command(async)]
pub fn onboarding_connect_own_key(
    provider_id: String,
    key: String,
    model: String,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let result = provider_setup::connect_own_key(&state.app_data, &provider_id, &key, &model)?;
    Ok(json!({ "result": result, "status": setup::status(&state.app_data) }))
}

#[tauri::command(async)]
pub fn onboarding_connect_local(
    provider_id: String,
    api_base: String,
    model: String,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let result = provider_setup::connect_local(&state.app_data, &provider_id, &api_base, &model)?;
    Ok(json!({ "result": result, "status": setup::status(&state.app_data) }))
}

#[tauri::command(async)]
pub fn onboarding_local_detect() -> Value {
    local_models::detect()
}

#[tauri::command(async)]
pub fn onboarding_local_size(model: String) -> Result<Value, String> {
    local_models::download_size(&model)
}

#[tauri::command(async)]
pub fn onboarding_local_download(model: String, state: State<'_, AppState>) -> Value {
    local_models::start_download(Arc::clone(&state.download), model);
    local_models::snapshot(&state.download)
}

#[tauri::command(async)]
pub fn onboarding_download_status(state: State<'_, AppState>) -> Value {
    local_models::snapshot(&state.download)
}

#[tauri::command(async)]
pub fn onboarding_workspace_default() -> Value {
    let path = setup::default_workspace();
    json!({
        "path": path.to_string_lossy(),
        "exists": path.exists(),
    })
}

#[tauri::command(async)]
pub fn onboarding_choose_workspace() -> Result<Value, String> {
    platform::choose_workspace().map(|path| json!({ "path": path }))
}

#[tauri::command(async)]
pub fn onboarding_set_workspace(path: String, state: State<'_, AppState>) -> Result<Value, String> {
    let policy = setup::write_workspace_policy(&state.app_data, std::path::Path::new(&path))?;
    setup::update_marker(
        &state.app_data,
        json!({ "workspace": policy.get("workspace").cloned() }),
    )?;
    Ok(json!({ "policy": policy, "status": setup::status(&state.app_data) }))
}

#[tauri::command(async)]
pub fn onboarding_permissions(state: State<'_, AppState>) -> Value {
    platform::permissions(&state.app_data)
}

#[tauri::command(async)]
pub fn onboarding_practice_start(state: State<'_, AppState>) -> Result<Value, String> {
    stop_practice(&state);
    let session = practice::start(&state.app_data)?;
    let practice_status = practice::status(&session);
    setup::update_marker(
        &state.app_data,
        json!({
            "practice_run_id": session.run_id(),
            "practice_approval_id": session.approval_id(),
            "practice_decision": Value::Null,
        }),
    )?;
    *state
        .practice
        .lock()
        .map_err(|error| format!("the practice slot is unavailable: {error}"))? = Some(session);
    Ok(json!({
        "practice": practice_status,
        "status": setup::status(&state.app_data),
    }))
}

#[tauri::command(async)]
pub fn onboarding_practice_status(state: State<'_, AppState>) -> Value {
    let session = state.practice.lock().ok().and_then(|slot| {
        slot.as_ref()
            .map(|session| (practice::status(session), session.pid()))
    });
    match session {
        Some((status, pid)) => json!({ "active": true, "pid": pid, "practice": status }),
        None => {
            let marker = setup::load_marker(&state.app_data);
            json!({
                "active": false,
                "practice": {
                    "run_id": marker.get("practice_run_id").cloned().unwrap_or(Value::Null),
                    "approval_id": marker.get("practice_approval_id").cloned().unwrap_or(Value::Null),
                    "decision": marker.get("practice_decision").cloned().unwrap_or(Value::Null),
                }
            })
        }
    }
}

#[tauri::command(async)]
pub fn onboarding_skip(state: State<'_, AppState>) -> Result<Value, String> {
    stop_practice(&state);
    let marker = setup::mark_skipped(&state.app_data)?;
    Ok(json!({ "marker": marker, "status": setup::status(&state.app_data) }))
}

#[tauri::command(async)]
pub fn onboarding_engine_start(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let daemon = service::start_engine(&app, &state.app_data)?;
    Ok(json!({ "daemon": daemon, "status": setup::status(&state.app_data) }))
}

#[tauri::command(async)]
pub fn onboarding_first_run(
    app: AppHandle,
    prompt: String,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    if !setup::provider_configured(&state.app_data) {
        return Err("Connect a provider before starting the first run.".to_string());
    }
    let marker = setup::load_marker(&state.app_data);
    let practice_done = marker
        .get("practice_decision")
        .is_some_and(|value| !value.is_null());
    if !practice_done {
        return Err("Decide the practice approval before the first real task.".to_string());
    }
    let _ = service::start_engine(&app, &state.app_data)?;
    let client = crate::commands_run::client_wait(&state, Duration::from_secs(5))?;
    let run = client.post(
        "/v1/runs",
        Some(&json!({ "prompt": prompt, "bot_id": "hutch" })),
        Duration::from_secs(20),
    )?;
    let run_id = run
        .get("id")
        .and_then(Value::as_str)
        .ok_or("the first run was not created")?
        .to_string();
    let detail = wait_terminal(&client, &run_id, Duration::from_secs(180))?;
    let completed = detail
        .get("run")
        .and_then(|run| run.get("state"))
        .and_then(Value::as_str)
        == Some("completed");
    let marker = if completed {
        stop_practice(&state);
        Some(setup::mark_completed(&state.app_data)?)
    } else {
        None
    };
    Ok(json!({
        "run_id": run_id,
        "completed": completed,
        "detail": detail,
        "marker": marker,
        "status": setup::status(&state.app_data),
    }))
}

#[tauri::command(async)]
pub fn onboarding_complete(state: State<'_, AppState>) -> Result<Value, String> {
    stop_practice(&state);
    let marker = setup::mark_completed(&state.app_data)?;
    Ok(json!({ "marker": marker, "status": setup::status(&state.app_data) }))
}

fn wait_terminal(
    client: &crate::channel::DaemonClient,
    run_id: &str,
    timeout: Duration,
) -> Result<Value, String> {
    let deadline = Instant::now() + timeout;
    loop {
        let detail = client.get(
            &format!("/v1/runs/{run_id}/detail"),
            Duration::from_secs(10),
        )?;
        let terminal = detail
            .get("run")
            .and_then(|run| run.get("terminal"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if terminal {
            return Ok(detail);
        }
        if Instant::now() >= deadline {
            return Err(
                "the first run did not finish in time; it is still in the store.".to_string(),
            );
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

pub fn stop_practice(state: &AppState) {
    if let Some(session) = state.practice.lock().ok().and_then(|mut slot| slot.take()) {
        session.shutdown();
    }
}
