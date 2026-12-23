use std::sync::atomic::Ordering;
use std::time::Duration;

use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::AppState;
use crate::channel::DaemonClient;
use crate::{
    commands_run, platform, service, settings, settings_delete, settings_export, settings_providers,
};

const ACTION_TIMEOUT: Duration = Duration::from_secs(10);

#[tauri::command(async)]
pub fn settings_view(state: State<'_, AppState>) -> Result<Value, String> {
    let client = state.channel.lock().ok().and_then(|slot| slot.clone());
    settings::view(&state.app_data, client.as_ref())
}

fn connected_client(app: &AppHandle, state: &AppState) -> Result<DaemonClient, String> {
    service::ensure_service(app, &state.app_data)?;
    commands_run::client_wait(state, Duration::from_secs(5))
}

#[tauri::command(async)]
pub fn settings_save_key(
    provider_id: String,
    key: String,
    model: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let client = connected_client(&app, &state)?;
    let saved = settings_providers::save_key(&client, &state.app_data, &provider_id, &key, &model)?;
    Ok(with_service_connected(saved))
}

fn with_service_connected(mut value: Value) -> Value {
    if let Some(map) = value.as_object_mut() {
        map.insert("service_connected".to_string(), serde_json::json!(true));
    }
    value
}

#[tauri::command(async)]
pub fn settings_remove_key(
    provider_id: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let client = connected_client(&app, &state)?;
    settings_providers::remove_key(&client, &state.app_data, &provider_id)
}

#[tauri::command(async)]
pub fn settings_test_key(
    provider_id: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let client = connected_client(&app, &state)?;
    settings_providers::test_key(&client, &state.app_data, &provider_id)
}

#[tauri::command(async)]
pub fn subscription_status(
    plan_id: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let client = connected_client(&app, &state)?;
    client.get(
        &format!("/v1/setup/subscriptions/{plan_id}"),
        ACTION_TIMEOUT,
    )
}

#[tauri::command(async)]
pub fn subscription_sign_in(
    plan_id: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let client = connected_client(&app, &state)?;
    let mut view = client.post(
        &format!("/v1/setup/subscriptions/{plan_id}/sign-in"),
        Some(&serde_json::json!({})),
        ACTION_TIMEOUT,
    )?;
    let opened = view
        .get("authorize_url")
        .and_then(Value::as_str)
        .map(platform::open_url);
    if let Some(map) = view.as_object_mut() {
        match opened {
            Some(Ok(())) => {
                map.insert("browser_opened".to_string(), serde_json::json!(true));
            }
            Some(Err(error)) => {
                map.insert("browser_opened".to_string(), serde_json::json!(false));
                map.insert("open_error".to_string(), serde_json::json!(error));
            }
            None => {}
        }
    }
    Ok(view)
}

#[tauri::command(async)]
pub fn subscription_cancel_sign_in(
    plan_id: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let client = connected_client(&app, &state)?;
    client.request(
        "DELETE",
        &format!("/v1/setup/subscriptions/{plan_id}/sign-in"),
        None,
        ACTION_TIMEOUT,
    )
}

#[tauri::command(async)]
pub fn subscription_sign_out(
    plan_id: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let client = connected_client(&app, &state)?;
    client.request(
        "DELETE",
        &format!("/v1/setup/subscriptions/{plan_id}"),
        None,
        ACTION_TIMEOUT,
    )
}

#[tauri::command(async)]
pub fn export_everything(
    destination: Option<String>,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    settings_export::export(&state.app_data, destination.as_deref())
}

#[tauri::command(async)]
pub fn delete_everything(
    confirmation: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    if confirmation != settings_delete::CONFIRMATION {
        return Err(format!(
            "Type {} exactly to confirm. Nothing was deleted.",
            settings_delete::CONFIRMATION
        ));
    }
    stop_engine(&state);
    let result = settings_delete::delete_app_data(&state.app_data)?;
    let state = app.state::<AppState>();
    state.connecting.store(false, Ordering::SeqCst);
    if let Ok(mut slot) = state.service_error.lock() {
        *slot = None;
    }
    let view = commands_run::daemon_view(&state);
    let _ = app.emit("daemon-status", &view);
    Ok(result)
}

fn stop_engine(state: &AppState) {
    let client = state.channel.lock().ok().and_then(|slot| slot.clone());
    if let Some(client) = client {
        let _ = client.post("/v1/daemon/shutdown", None, Duration::from_secs(5));
    }
    commands_run::shutdown(state);
    if let Ok(mut slot) = state.channel.lock() {
        *slot = None;
    }
}
