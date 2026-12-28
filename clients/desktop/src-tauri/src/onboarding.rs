use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tauri::{AppHandle, State};

use crate::AppState;
use crate::channel::DaemonClient;
use crate::{local_models, platform, practice, provider_catalog, provider_setup, service, setup};

fn connected_client(app: &AppHandle, state: &AppState) -> Result<DaemonClient, String> {
    service::ensure_service(app, &state.app_data)?;
    crate::commands_run::client_wait(state, Duration::from_secs(5))
}

#[tauri::command(async)]
pub fn onboarding_status(state: State<'_, AppState>) -> Value {
    setup::status(&state.app_data)
}

#[tauri::command(async)]
pub fn onboarding_options(app: AppHandle, state: State<'_, AppState>) -> Value {
    let client = connected_client(&app, &state);
    let (mut catalog, catalog_error) = match &client {
        Ok(client) => match provider_catalog::catalog(client) {
            Ok(value) => (value, Value::Null),
            Err(error) => (
                json!({ "hosted": [], "local": [], "subscriptions": [] }),
                json!(error),
            ),
        },
        Err(error) => (
            json!({ "hosted": [], "local": [], "subscriptions": [] }),
            json!(error),
        ),
    };
    if let Ok(client) = &client
        && let Ok(live) = client.get("/v1/setup/subscriptions", Duration::from_secs(5))
    {
        merge_subscription_status(&mut catalog, &live);
    }
    json!({
        "providers": provider_catalog::hosted_options(&catalog),
        "subscriptions": catalog.get("subscriptions").cloned().unwrap_or(json!([])),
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

fn merge_subscription_status(catalog: &mut Value, live: &Value) {
    let statuses: BTreeMap<String, Value> = live
        .get("subscriptions")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let id = item.get("id").and_then(Value::as_str)?.to_string();
                    Some((id, item.get("status").cloned().unwrap_or(Value::Null)))
                })
                .collect()
        })
        .unwrap_or_default();
    let Some(plans) = catalog
        .get_mut("subscriptions")
        .and_then(Value::as_array_mut)
    else {
        return;
    };
    for plan in plans {
        let Some(id) = plan.get("id").and_then(Value::as_str).map(str::to_string) else {
            continue;
        };
        if let Some(status) = statuses.get(&id) {
            plan["status"] = status.clone();
        }
    }
}

#[tauri::command(async)]
pub fn onboarding_connect_own_key(
    app: AppHandle,
    provider_id: String,
    key: String,
    model: String,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let client = connected_client(&app, &state)?;
    let result =
        provider_setup::connect_own_key(&client, &state.app_data, &provider_id, &key, &model)?;
    Ok(json!({ "result": result, "status": setup::status(&state.app_data) }))
}

#[tauri::command(async)]
pub fn onboarding_connect_plan_key(
    app: AppHandle,
    plan_id: String,
    key: String,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let client = connected_client(&app, &state)?;
    let result = provider_setup::connect_plan_key(&client, &state.app_data, &plan_id, &key)?;
    Ok(json!({ "result": result, "status": setup::status(&state.app_data) }))
}

#[tauri::command(async)]
pub fn onboarding_connect_local(
    app: AppHandle,
    provider_id: String,
    api_base: String,
    model: String,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let client = connected_client(&app, &state)?;
    let result =
        provider_setup::connect_local(&client, &state.app_data, &provider_id, &api_base, &model)?;
    Ok(json!({ "result": result, "status": setup::status(&state.app_data) }))
}

#[tauri::command(async)]
pub fn onboarding_starter() -> Value {
    crate::starter::describe()
}

/// Opens one of the sites the guided setups send people to. Only these
/// fixed addresses can be opened, never one passed in.
#[tauri::command(async)]
pub fn onboarding_open_site(site: String) -> Result<Value, String> {
    let url = match site.as_str() {
        "ollama" => "https://ollama.com/download",
        "groq" => "https://console.groq.com/keys",
        "botfather" => "https://t.me/BotFather",
        other => return Err(format!("no site called {other} can be opened here")),
    };
    platform::open_url(url)?;
    Ok(json!({ "opened": url }))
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

/// The quick start's folder: the default Hutch folder, made if it is missing,
/// then set as the workspace exactly as the full setup's workspace step does.
#[tauri::command(async)]
pub fn onboarding_use_default_workspace(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let path = setup::default_workspace();
    std::fs::create_dir_all(&path)
        .map_err(|error| format!("cannot make the Hutch folder {}: {error}", path.display()))?;
    let client = connected_client(&app, &state)?;
    let policy = provider_setup::set_workspace(&client, &path.to_string_lossy())?;
    Ok(json!({
        "path": path.to_string_lossy(),
        "policy": policy,
        "status": setup::status(&state.app_data),
    }))
}

#[tauri::command(async)]
pub fn onboarding_choose_workspace() -> Result<Value, String> {
    platform::choose_workspace().map(|path| json!({ "path": path }))
}

#[tauri::command(async)]
pub fn onboarding_set_workspace(
    app: AppHandle,
    path: String,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let client = connected_client(&app, &state)?;
    let policy = provider_setup::set_workspace(&client, &path)?;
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
    let client = connected_client(&app, &state)?;
    provider_setup::ensure_main_bot(&client)?;
    let _ = service::start_engine(&app, &state.app_data)?;
    let client = crate::commands_run::client_wait(&state, Duration::from_secs(5))?;
    let run = client.post(
        "/v1/runs",
        Some(&json!({ "prompt": prompt, "bot_id": "default" })),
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
pub fn onboarding_complete(app: AppHandle, state: State<'_, AppState>) -> Result<Value, String> {
    stop_practice(&state);
    if setup::provider_configured(&state.app_data)
        && setup::read_workspace(&state.app_data).is_some()
    {
        let client = connected_client(&app, &state)?;
        provider_setup::ensure_main_bot(&client)?;
    }
    let marker = setup::mark_completed(&state.app_data)?;
    Ok(json!({ "marker": marker, "status": setup::status(&state.app_data) }))
}

fn wait_terminal(client: &DaemonClient, run_id: &str, timeout: Duration) -> Result<Value, String> {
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
