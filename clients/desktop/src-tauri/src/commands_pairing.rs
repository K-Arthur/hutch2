//! Desktop-side calls for the S3.2 paired phones surface (Desktop 15 and 15b).
//!
//! These commands proxy the daemon pairing routes over the existing loopback
//! DaemonClient. The desktop never sees or stores a phone private key; pairing
//! displays the short-lived payload for the phone and removal revokes the
//! device key in the daemon at once.

use std::time::Duration;

use serde_json::{Value, json};
use tauri::State;

use crate::AppState;
use crate::commands_run::client_wait;

const PAIRING_TIMEOUT: Duration = Duration::from_secs(5);

fn valid_device_id(device_id: &str) -> bool {
    !device_id.is_empty()
        && device_id.len() <= 80
        && device_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

#[tauri::command(async)]
pub fn pairing_list(state: State<'_, AppState>) -> Result<Value, String> {
    let client = client_wait(&state, PAIRING_TIMEOUT)?;
    let phones = client.get("/v1/pairing/devices", PAIRING_TIMEOUT)?;
    Ok(json!({ "phones": phones }))
}

#[tauri::command(async)]
pub fn pairing_start(state: State<'_, AppState>) -> Result<Value, String> {
    let client = client_wait(&state, PAIRING_TIMEOUT)?;
    client.post("/v1/pairing/sessions", Some(&json!({})), PAIRING_TIMEOUT)
}

#[tauri::command(async)]
pub fn pairing_remove(device_id: String, state: State<'_, AppState>) -> Result<Value, String> {
    if !valid_device_id(&device_id) {
        return Err("the paired device id is malformed".to_string());
    }
    let client = client_wait(&state, PAIRING_TIMEOUT)?;
    client.request(
        "DELETE",
        &format!("/v1/pairing/devices/{device_id}"),
        None,
        PAIRING_TIMEOUT,
    )
}
