//! Tauri commands for the S3.4 mobile shell.
//!
//! Commands resolve the paired session and channel token, call the existing
//! C1 channel routes through [`crate::c1`], and never return the bearer token
//! or device private key to the webview. Failures keep a stable code prefix
//! that the webview maps to designed unpaired, offline or refusal states.

use serde_json::{Value, json};
use tauri::{AppHandle, State};

use crate::c1::{Api, ApiError};
use crate::session::{self, PairedSession};
use crate::watch::WatchState;

pub(crate) struct Context {
    pub(crate) paired: PairedSession,
    pub(crate) token: String,
    pub(crate) api: Api,
}

/// Resolve the paired session, channel token and validated API handle.
pub(crate) fn context(app: &AppHandle) -> Result<Context, String> {
    let app_data = session::app_data_dir(app).map_err(unpaired)?;
    let paired = session::load_or_migrate(app, &app_data)
        .map_err(unpaired)?
        .ok_or_else(|| "unpaired:this phone is not paired yet".to_string())?;
    let token = channel_token(app)?;
    let api = Api::new(&paired.base_url, &token).map_err(unpaired)?;
    Ok(Context { paired, token, api })
}

fn channel_token(app: &AppHandle) -> Result<String, String> {
    let response =
        hutch_secure_storage::credential_get(app, "channel_token".to_string()).map_err(unpaired)?;
    response
        .value
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| "unpaired:this phone is not paired yet".to_string())
}

fn unpaired(message: impl std::fmt::Display) -> String {
    format!("unpaired:{message}")
}

/// Current pairing state for launch routing and the Settings screen.
#[tauri::command]
pub fn shell_state(app: AppHandle) -> Result<Value, String> {
    let app_data = session::app_data_dir(&app)?;
    match session::load_or_migrate(&app, &app_data)? {
        Some(paired) => Ok(json!({
            "paired": true,
            "base_url": paired.base_url,
            "device_id": paired.device_id,
            "device_name": paired.device_name,
            "paired_at": paired.paired_at,
        })),
        None => Ok(json!({"paired": false})),
    }
}

/// GET /v1/bots for the Assistants list.
#[tauri::command]
pub fn list_bots(app: AppHandle) -> Result<Value, String> {
    let ctx = context(&app)?;
    ctx.api.bots().map_err(ApiError::into_command_string)
}

/// GET /v1/runs for chat history and the Activity Tasks view.
#[tauri::command]
pub fn list_runs(app: AppHandle, limit: Option<u32>) -> Result<Value, String> {
    let ctx = context(&app)?;
    ctx.api.runs(limit).map_err(ApiError::into_command_string)
}

/// GET /v1/runs/{id}/detail for the job chat and final run content.
#[tauri::command]
pub fn get_run_detail(app: AppHandle, run_id: String) -> Result<Value, String> {
    let ctx = context(&app)?;
    ctx.api
        .run_detail(&run_id)
        .map_err(ApiError::into_command_string)
}

/// POST /v1/runs to send one message from the phone.
#[tauri::command]
pub fn send_message(app: AppHandle, bot_id: String, prompt: String) -> Result<Value, String> {
    let ctx = context(&app)?;
    ctx.api
        .send_message(&bot_id, &prompt)
        .map_err(ApiError::into_command_string)
}

/// POST /v1/runs/{id}/cancel; the ack is not completion.
#[tauri::command]
pub fn cancel_run(app: AppHandle, run_id: String) -> Result<Value, String> {
    let ctx = context(&app)?;
    ctx.api
        .cancel(&run_id)
        .map_err(ApiError::into_command_string)
}

/// GET /v1/daemon/status for the Computer tab.
#[tauri::command]
pub fn daemon_status(app: AppHandle) -> Result<Value, String> {
    let ctx = context(&app)?;
    ctx.api
        .daemon_status()
        .map_err(ApiError::into_command_string)
}

/// Start watching one run's SSE stream; events arrive on `run-watch`.
#[tauri::command]
pub fn watch_run(
    app: AppHandle,
    state: State<'_, WatchState>,
    run_id: String,
    after: Option<u32>,
) -> Result<Value, String> {
    crate::c1::validate_run_id(&run_id).map_err(ApiError::into_command_string)?;
    let ctx = context(&app)?;
    state.start(
        app,
        ctx.paired.base_url,
        ctx.token,
        run_id,
        after.unwrap_or(0),
    );
    Ok(json!({"watching": true}))
}

/// Stop watching the active run, if any.
#[tauri::command]
pub fn unwatch_run(state: State<'_, WatchState>) -> Result<Value, String> {
    state.stop();
    Ok(json!({"watching": false}))
}

/// Unpair this phone through the shipped pairing route, then clear local state.
#[tauri::command]
pub fn unpair_phone(app: AppHandle, state: State<'_, WatchState>) -> Result<Value, String> {
    state.stop();
    let ctx = context(&app)?;
    let result = ctx.api.unpair(&ctx.paired.device_id);
    match result {
        Ok(_) => finish_unpair(&app),
        Err(ApiError::Problem { status: 404, .. }) => finish_unpair(&app),
        Err(error) => Err(error.into_command_string()),
    }
}

fn finish_unpair(app: &AppHandle) -> Result<Value, String> {
    let app_data = session::app_data_dir(app)?;
    session::clear(&app_data)?;
    let token_cleared =
        match hutch_secure_storage::credential_delete(app, "channel_token".to_string()) {
            Ok(response) => response.deleted,
            Err(_) => false,
        };
    let surfaces_cleared = hutch_push::clear_surfaces(app)
        .map(|response| response.updated)
        .unwrap_or(false);
    Ok(json!({
        "removed": true,
        "token_cleared": token_cleared,
        "surfaces_cleared": surfaces_cleared
    }))
}
