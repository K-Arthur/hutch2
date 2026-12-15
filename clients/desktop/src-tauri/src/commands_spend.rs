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

const RUN_LIMIT: usize = 200;

fn fetch_details(client: &DaemonClient) -> Result<(Vec<Value>, bool), String> {
    let runs = client.get(
        &format!("/v1/runs?limit={RUN_LIMIT}"),
        Duration::from_secs(5),
    )?;
    let list = runs
        .as_array()
        .ok_or_else(|| "the daemon returned a non-array run list".to_string())?;
    let truncated = list.len() >= RUN_LIMIT;
    let mut details = Vec::with_capacity(list.len());
    for run in list {
        let id = run
            .get("id")
            .and_then(Value::as_str)
            .ok_or_else(|| "a run in the list has no id".to_string())?;
        let detail = client.get(&format!("/v1/runs/{id}/detail"), Duration::from_secs(5))?;
        details.push(detail);
    }
    Ok((details, truncated))
}

fn fetch_caps(client: &DaemonClient) -> Value {
    match client.get("/v1/policy/caps", Duration::from_secs(5)) {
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
    match client.get("/v1/providers/keys", Duration::from_secs(5)) {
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

pub fn spend_view_from(state: &AppState) -> Result<Value, String> {
    let client = client(state)?;
    let (details, truncated) = fetch_details(&client)?;
    let mut view = spend::aggregate_details(&details);
    let object = view
        .as_object_mut()
        .ok_or_else(|| "the spend view could not be assembled".to_string())?;
    object.insert("truncated".to_string(), json!(truncated));
    object.insert("run_limit".to_string(), json!(RUN_LIMIT));
    object.insert("caps".to_string(), fetch_caps(&client));
    object.insert(
        "provider_reconciliation".to_string(),
        json!({
            "active": false,
            "reason": "Live OpenRouter usage comparison is not wired in this build. The fixture preview proves matched, mismatch and pending behaviour only."
        }),
    );
    object.insert("provider_key_limits".to_string(), fetch_key_limits(&client));
    Ok(view)
}

#[tauri::command]
pub fn spend_view(state: State<'_, AppState>) -> Result<Value, String> {
    spend_view_from(&state)
}

#[tauri::command]
pub fn set_caps(caps: Value, state: State<'_, AppState>) -> Result<Value, String> {
    let client = client(&state)?;
    client.request(
        "PUT",
        "/v1/policy/caps",
        Some(&caps),
        Duration::from_secs(5),
    )
}
