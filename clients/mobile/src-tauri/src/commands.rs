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

struct PairingInput {
    base_url: String,
    session_id: String,
    code: String,
    channel_token: String,
    device_name: String,
}

fn parse_pairing_input(
    pairing_payload: &str,
    device_name: &str,
    channel_token: &str,
) -> Result<PairingInput, String> {
    let (base_url, session_id, code) = daemon_client::parse_pairing_payload(pairing_payload)?;
    daemon_client::DaemonAddress::parse(&base_url)?;
    if channel_token.trim().is_empty() || channel_token.chars().any(char::is_control) {
        return Err("enter the channel token from the daemon first".to_string());
    }
    let name = device_name.trim();
    if name.is_empty() || name.chars().count() > 64 || name.chars().any(char::is_control) {
        return Err("the device name must be between 1 and 64 characters".to_string());
    }
    Ok(PairingInput {
        base_url,
        session_id,
        code,
        channel_token: channel_token.trim().to_string(),
        device_name: name.to_string(),
    })
}

fn persist_pairing(
    app: &AppHandle,
    input: &PairingInput,
    device_id: &str,
    paired_at: &str,
) -> Result<(), String> {
    let app_data = crate::session::app_data_dir(app)?;
    crate::session::save(
        &app_data,
        &crate::session::PairedSession {
            base_url: input.base_url.trim().trim_end_matches('/').to_string(),
            device_id: device_id.to_string(),
            device_name: input.device_name.clone(),
            paired_at: paired_at.to_string(),
        },
    )
}

/// Parse, validate and complete a pairing session from the desktop QR payload.
/// The phone's public key comes from the native DeviceKey seam; the private key
/// stays on the phone and the token is never logged or returned.
#[tauri::command]
pub fn pair_phone(
    app: AppHandle,
    state: State<'_, ProofState>,
    pairing_payload: String,
    device_name: String,
    channel_token: String,
) -> Result<Value, String> {
    let input = parse_pairing_input(&pairing_payload, &device_name, &channel_token)?;
    let token = state
        .token()?
        .ok_or_else(|| "register for push notifications before pairing".to_string())?;
    let public_key = hutch_push::public_key(&app)?.public_key;
    let body = json!({
        "session_id": input.session_id,
        "code": input.code,
        "platform": "android",
        "token": token,
        "public_key": public_key,
        "device_name": input.device_name,
    });
    let response = daemon_client::request(
        &input.base_url,
        "POST",
        "/v1/pairing/complete",
        &input.channel_token,
        &[],
        Some(&body),
    )?;
    if response.status != 200 {
        return Ok(json!({"status": response.status, "body": response.body}));
    }
    let device_id = response
        .body
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .ok_or_else(|| "the daemon pairing response has no device id".to_string())?
        .to_string();
    let paired_at = response
        .body
        .get("paired_at")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let configured =
        hutch_push::configure(&app, input.base_url.clone(), input.channel_token.clone())?;
    hutch_push::set_device_id(&app, device_id.clone())?;
    persist_pairing(&app, &input, &device_id, &paired_at)?;
    Ok(json!({
        "status": response.status,
        "body": response.body,
        "configured": configured.configured,
    }))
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

/// Send one signed approval decision through the native DeviceKey seam. The
/// daemon records `decided_by: "phone"` only when the signature verifies.
#[tauri::command]
pub fn decide(
    app: AppHandle,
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
    let response = hutch_push::decide_signed(
        &app,
        hutch_push::DecideRequest {
            base_url,
            channel_token,
            approval_id,
            decision,
        },
    )?;
    let body: Value =
        serde_json::from_str(&response.body).unwrap_or_else(|_| json!({"detail": response.body}));
    Ok(json!({"status": response.status, "body": body}))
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
