use std::time::Duration;

use serde_json::{Value, json};

use crate::channel::DaemonClient;
use crate::model::{ConnectResult, Problem};

pub fn connect_plan_key(
    client: &DaemonClient,
    provider: &str,
    key: &str,
) -> Result<ConnectResult, Problem> {
    let body = json!({ "key": key });
    let value = client.post(
        &format!("/v1/setup/subscriptions/{provider}/key"),
        Some(&body),
        Duration::from_secs(120),
    )?;
    Ok(ConnectResult {
        connected: value
            .get("connected")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        running: false,
        provider: value
            .get("provider")
            .and_then(Value::as_str)
            .unwrap_or(provider)
            .to_string(),
        model: value
            .get("model")
            .and_then(Value::as_str)
            .map(str::to_string),
        kind: None,
        local: false,
        models: Vec::new(),
    })
}

pub fn check_provider_key(client: &DaemonClient, provider: &str) -> Result<Value, Problem> {
    let body = json!({ "provider": provider, "test": true });
    client.post(
        "/v1/setup/provider/check",
        Some(&body),
        Duration::from_secs(120),
    )
}

pub fn remove_provider_key(client: &DaemonClient, provider: &str) -> Result<Value, Problem> {
    let body = json!({ "provider": provider });
    client.request(
        "DELETE",
        "/v1/setup/provider/key",
        Some(&body),
        Duration::from_secs(30),
    )
}
