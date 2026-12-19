use std::time::Duration;

use serde_json::Value;
use tauri::{AppHandle, Emitter, State};

use crate::AppState;
use crate::{commands_run, settings, settings_delete, settings_export, settings_providers};

#[tauri::command(async)]
pub fn settings_view(state: State<'_, AppState>) -> Result<Value, String> {
    settings::view(&state.app_data)
}

#[tauri::command(async)]
pub fn settings_save_key(
    provider_id: String,
    key: String,
    model: String,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    settings_providers::save_key(&state.app_data, &provider_id, &key, &model)
}

#[tauri::command(async)]
pub fn settings_remove_key(
    provider_id: String,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    settings_providers::remove_key(&state.app_data, &provider_id)
}

#[tauri::command(async)]
pub fn settings_test_key(provider_id: String, state: State<'_, AppState>) -> Result<Value, String> {
    settings_providers::test_key(&state.app_data, &provider_id)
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
