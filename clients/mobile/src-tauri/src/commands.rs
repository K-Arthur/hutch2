//! Tauri commands for the push proof test screen.
//!
//! The FCM device token stays in Rust state and is never returned to the
//! webview, logged, or persisted. Channel calls use [`daemon_client`].

use std::sync::Mutex;

use serde_json::{Value, json};
use tauri::{AppHandle, State};
use tauri_plugin_notifications::{
    Action, ActionType, Channel, Importance, NotificationsExt, Visibility,
};

use crate::daemon_client;

const ACTION_TYPE_ID: &str = "hutch-approval";
const CHANNEL_ID: &str = "hutch_approvals";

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

#[tauri::command]
pub fn configure_notifications(app: AppHandle) -> Result<Value, String> {
    let notifications = app.notifications();
    let channel = Channel::builder(CHANNEL_ID, "Approvals")
        .description("Hutch approval requests")
        .importance(Importance::High)
        .visibility(Visibility::Private)
        .build();
    notifications
        .create_channel(channel)
        .map_err(|error| error.to_string())?;
    let actions = vec![
        Action::new("approve_once", "Approve", false),
        Action::new("deny", "Deny", false),
    ];
    notifications
        .register_action_types(vec![ActionType::new(ACTION_TYPE_ID, actions)])
        .map_err(|error| error.to_string())?;
    Ok(json!({"configured": true, "channel_id": CHANNEL_ID, "action_type_id": ACTION_TYPE_ID}))
}

#[tauri::command]
pub async fn register_push(app: AppHandle, state: State<'_, ProofState>) -> Result<Value, String> {
    let token = app
        .notifications()
        .register_for_push_notifications()
        .await
        .map_err(|error| error.to_string())?;
    if token.trim().is_empty() {
        return Err("the push plugin returned an empty device token".to_string());
    }
    let length = token.len();
    *state
        .device_token
        .lock()
        .map_err(|_| "the proof state is unavailable".to_string())? = Some(token);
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

#[tauri::command]
pub async fn show_approval_notification(
    app: AppHandle,
    title: String,
    body: String,
    approval_id: String,
    action_class: String,
    summary: String,
    expires_at: String,
) -> Result<Value, String> {
    app.notifications()
        .builder()
        .title(title)
        .body(body)
        .channel_id(CHANNEL_ID)
        .action_type_id(ACTION_TYPE_ID)
        .auto_cancel()
        .extra("kind", "hutch_approval")
        .extra("approval_id", approval_id)
        .extra("action_class", action_class)
        .extra("summary", summary)
        .extra("expires_at", expires_at)
        .show()
        .await
        .map_err(|error| error.to_string())?;
    Ok(json!({"shown": true}))
}
