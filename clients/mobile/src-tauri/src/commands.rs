//! Tauri commands for the push proof test screen.
//!
//! The FCM device token stays in Rust state and is never returned to the
//! webview, logged, or persisted. Android owns FCM receipt, display and the
//! lock-screen actions; channel calls use [`daemon_client`].

use std::sync::Mutex;

use serde_json::{Value, json};
use tauri::{AppHandle, State};

use crate::daemon_client;

#[derive(Default)]
pub struct ProofState {
    device_token: Mutex<Option<String>>,
}

impl ProofState {
    fn token(&self) -> Result<Option<String>, String> {
        self.device_token
            .lock()
            .map(|guard| guard.clone())
            .map_err(|_| "the proof state is unavailable".to_string())
    }
}

/// Store the loopback transport the native action receiver will use.
#[tauri::command]
pub fn configure_bridge(
    app: AppHandle,
    base_url: String,
    channel_token: String,
) -> Result<Value, String> {
    let response = hutch_push::configure(&app, base_url, channel_token)?;
    Ok(json!({
        "configured": response.configured,
        "notifications_enabled": response.notifications_enabled,
    }))
}

/// Fetch the FCM token natively and keep it in Rust state.
#[tauri::command]
pub async fn register_push(app: AppHandle, state: State<'_, ProofState>) -> Result<Value, String> {
    let response = hutch_push::register_push(&app)?;
    if response.token.trim().is_empty() {
        return Err("the push bridge returned an empty device token".to_string());
    }
    let length = response.token.len();
    *state
        .device_token
        .lock()
        .map_err(|_| "the proof state is unavailable".to_string())? = Some(response.token);
    Ok(json!({"registered": true, "token_length": length}))
}

#[tauri::command]
pub fn registration_state(state: State<'_, ProofState>) -> Result<Value, String> {
    let token = state.token()?;
    Ok(json!({
        "registered": token.is_some(),
        "token_length": token.map(|value| value.len()),
    }))
}

#[tauri::command]
pub fn register_device(
    state: State<'_, ProofState>,
    base_url: String,
    channel_token: String,
) -> Result<Value, String> {
    let token = state
        .token()?
        .ok_or_else(|| "register for push notifications first".to_string())?;
    let body = json!({"platform": "android", "token": token});
    let response = daemon_client::request(
        &base_url,
        "POST",
        "/v1/push/devices",
        &channel_token,
        &[],
        Some(&body),
    )?;
    Ok(json!({"status": response.status, "body": response.body}))
}

#[tauri::command]
pub fn trigger_test_approval(
    base_url: String,
    channel_token: String,
    summary: Option<String>,
) -> Result<Value, String> {
    let body = match summary.map(|value| value.trim().to_string()) {
        Some(value) if !value.is_empty() => json!({"summary": value}),
        _ => json!({}),
    };
    let key = daemon_client::new_idempotency_key("push-proof");
    let response = daemon_client::request(
        &base_url,
        "POST",
        "/v1/push/test",
        &channel_token,
        &[("Idempotency-Key", &key)],
        Some(&body),
    )?;
    Ok(json!({"status": response.status, "body": response.body}))
}

#[tauri::command]
pub fn decide(
    base_url: String,
    channel_token: String,
    approval_id: String,
    decision: String,
) -> Result<Value, String> {
    if !matches!(decision.as_str(), "approve_once" | "deny") {
        return Err("the phone actions are approve_once and deny only".to_string());
    }
    if approval_id.is_empty()
        || !approval_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
    {
        return Err("the approval id contains invalid characters".to_string());
    }
    let key = daemon_client::new_idempotency_key("phone-decision");
    let body = json!({"decision": decision});
    let response = daemon_client::request(
        &base_url,
        "POST",
        &format!("/v1/approvals/{approval_id}/decision"),
        &channel_token,
        &[("X-Hutch-Client", "android"), ("Idempotency-Key", &key)],
        Some(&body),
    )?;
    Ok(json!({"status": response.status, "body": response.body}))
}

/// Post a local approval notification through the native bridge.
#[tauri::command]
pub fn show_approval_notification(
    app: AppHandle,
    title: String,
    body: String,
    approval_id: String,
    action_class: String,
    summary: String,
    expires_at: String,
) -> Result<Value, String> {
    let response = hutch_push::show_approval(
        &app,
        hutch_push::ShowApprovalRequest {
            approval_id,
            title,
            body,
            action_class,
            summary,
            expires_at,
        },
    )?;
    Ok(json!({"shown": response.shown}))
}

/// The last outcome the native action receiver recorded (redacted).
#[tauri::command]
pub fn last_action_result(app: AppHandle) -> Result<Value, String> {
    let response = hutch_push::last_action_result(&app)?;
    Ok(json!({"result": response.result}))
}
