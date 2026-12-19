use std::time::Duration;

use serde_json::{Value, json};
use tauri::State;

use crate::AppState;
use crate::channel::DaemonClient;
use crate::spend;

fn client(state: &AppState) -> Result<DaemonClient, String> {
    state
        .channel
        .lock()
        .map_err(|error| format!("the channel is unavailable: {error}"))?
        .clone()
        .ok_or_else(|| "The Hutch engine service is not connected.".to_string())
}

const SPEND_TIMEOUT: Duration = Duration::from_secs(5);

fn fetch_spend(client: &DaemonClient) -> Result<Value, String> {
    let route = client.get_cached("/v1/spend", SPEND_TIMEOUT)?;
    spend::from_route(route)
}

fn fetch_caps(client: &DaemonClient) -> Value {
    match client.get_cached("/v1/policy/caps", Duration::from_secs(5)) {
        Ok(value) => value,
        Err(error) => json!({
            "available": false,
            "unavailable_reason": format!("The cap route could not be read: {error}"),
            "caps": {
                "per_run_usd": Value::Null,
                "per_day_usd": Value::Null,
                "per_action_class_usd": {}
            }
        }),
    }
}

fn fetch_key_limits(client: &DaemonClient) -> Value {
    match client.get_cached("/v1/providers/keys", Duration::from_secs(5)) {
        Ok(value) => json!({
            "active": value.get("active").and_then(Value::as_bool).unwrap_or(true),
            "records": value.get("records").cloned().unwrap_or_else(|| json!([])),
            "zdr": value.get("zdr").cloned().unwrap_or_else(|| json!([])),
            "source": "Provider configuration records from /v1/providers/keys (configured limits, not live usage).",
        }),
        Err(error) => json!({
            "active": false,
            "records": [],
            "reason": format!("The provider key limits route could not be read: {error}"),
        }),
    }
}

/// Read spend totals, days, bots, providers, action classes and the public run
/// list from `GET /v1/spend`, then attach caps and provider-limit context. A
/// stopped daemon or a failed route returns an error for the unavailable state.
pub fn spend_view_from(state: &AppState) -> Result<Value, String> {
    let client = client(state)?;
    let mut view = fetch_spend(&client)?;
    let object = view
        .as_object_mut()
        .ok_or_else(|| "the spend view could not be assembled".to_string())?;
    object.insert("caps".to_string(), fetch_caps(&client));
    object.insert(
        "provider_reconciliation".to_string(),
        json!({
            "active": false,
            "reason": "OpenRouter per-key usage reconciliation is not wired in this build; it runs when an OpenRouter provisioning key is configured."
        }),
    );
    object.insert("provider_key_limits".to_string(), fetch_key_limits(&client));
    Ok(view)
}

#[tauri::command(async)]
pub fn spend_view(state: State<'_, AppState>) -> Result<Value, String> {
    spend_view_from(&state)
}

/// Reads the policy caps without loading the whole spend rollup, so the chat
/// composer always shows the real per-run cap currently in force.
#[tauri::command(async)]
pub fn caps_view(state: State<'_, AppState>) -> Value {
    match client(&state) {
        Ok(client) => fetch_caps(&client),
        Err(error) => json!({
            "available": false,
            "unavailable_reason": error,
            "caps": {
                "per_run_usd": Value::Null,
                "per_day_usd": Value::Null,
                "per_action_class_usd": {}
            }
        }),
    }
}

#[tauri::command(async)]
pub fn set_caps(caps: Value, state: State<'_, AppState>) -> Result<Value, String> {
    let client = client(&state)?;
    client.request(
        "PUT",
        "/v1/policy/caps",
        Some(&caps),
        Duration::from_secs(5),
    )
}
