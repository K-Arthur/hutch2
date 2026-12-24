use std::path::Path;
use std::time::Duration;

use serde_json::{Value, json};

use crate::channel::DaemonClient;
use crate::provider_catalog;
use crate::{keychain, setup};

const TIMEOUT: Duration = Duration::from_secs(120);

/// Local view of the configured provider, used by onboarding status. It reads
/// the files the daemon writes; connection and failure states come from the
/// live daemon view.
pub fn summary(app_data: &Path) -> Value {
    let engine = setup::selected_engine(app_data);
    let marker = setup::load_marker(app_data);
    let provider_id = engine
        .as_ref()
        .and_then(|engine| engine.get("provider"))
        .and_then(Value::as_str);
    let record = provider_id.and_then(|id| {
        setup::read_json(&setup::providers_dir(app_data).join(format!("{id}.json")))
    });
    let auth_method = record
        .as_ref()
        .and_then(|record| record.pointer("/provider/auth/method"))
        .and_then(Value::as_str);
    let reference = record
        .as_ref()
        .and_then(|record| record.pointer("/provider/auth/credential_ref"))
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| provider_id.map(keychain::reference));
    let local = engine
        .as_ref()
        .and_then(|engine| engine.get("kind"))
        .and_then(Value::as_str)
        .is_some_and(|kind| matches!(kind, "ollama" | "lmstudio" | "local"))
        || auth_method == Some("none");
    let key_present = if local || auth_method == Some("none") {
        false
    } else {
        reference.as_deref().is_some_and(credential_present)
    };
    let test_run = setup::marker_string(&marker, "test_run_id");
    let connected = engine.is_some() && (key_present || local) && test_run.is_some();
    json!({
        "configured": engine.is_some(),
        "connected": connected,
        "provider": engine.as_ref().and_then(|engine| engine.get("provider")).cloned().unwrap_or(Value::Null),
        "model": engine.as_ref().and_then(|engine| engine.get("model")).cloned().unwrap_or(Value::Null),
        "kind": engine.as_ref().and_then(|engine| engine.get("kind")).cloned().unwrap_or(Value::Null),
        "key_ref": reference,
        "key_present": key_present,
        "test_run_id": test_run,
    })
}

fn credential_present(reference: &str) -> bool {
    if let Some(name) = reference.strip_prefix("env:") {
        return std::env::var(name).is_ok_and(|value| !value.is_empty());
    }
    keychain::exists(reference)
}

/// Connect a hosted provider key through the live daemon setup route. The key
/// goes only in the token-gated loopback request body; the daemon stores it,
/// fetches live metadata, writes the router and records its real test run.
pub fn connect_own_key(
    client: &DaemonClient,
    app_data: &Path,
    provider_id: &str,
    secret: &str,
    model: &str,
) -> Result<Value, String> {
    provider_catalog::hosted(client, provider_id)?;
    let mut body = json!({ "provider": provider_id, "key": secret });
    let model = model.trim();
    if !model.is_empty() {
        body["model"] = json!(model);
    }
    let outcome = client
        .post("/v1/setup/provider/key", Some(&body), TIMEOUT)
        .map_err(|error| redact(&error, secret))?;
    ensure_policy(app_data)?;
    Ok(with_marker(app_data, outcome))
}

/// Connect a plan key through the Phase 2 subscription route so plan
/// verification, usage record and test call all run in the daemon.
pub fn connect_plan_key(
    client: &DaemonClient,
    app_data: &Path,
    plan_id: &str,
    secret: &str,
) -> Result<Value, String> {
    let path = format!("/v1/setup/subscriptions/{plan_id}/key");
    let outcome = client
        .post(&path, Some(&json!({ "key": secret })), TIMEOUT)
        .map_err(|error| redact(&error, secret))?;
    ensure_policy(app_data)?;
    Ok(with_marker(app_data, outcome))
}

/// Connect a local model through the daemon, probe or connect as requested.
pub fn connect_local(
    client: &DaemonClient,
    app_data: &Path,
    provider_id: &str,
    api_base: &str,
    model: &str,
) -> Result<Value, String> {
    if !matches!(provider_id, "ollama" | "lmstudio") {
        return Err(format!("unknown local provider {provider_id}"));
    }
    let model = model.trim();
    if model.is_empty() {
        return Err("Choose a local model.".to_string());
    }
    let body = json!({ "provider": provider_id, "api_base": api_base, "model": model });
    let outcome = client.post("/v1/setup/provider/local", Some(&body), TIMEOUT)?;
    ensure_policy(app_data)?;
    Ok(with_marker(app_data, outcome))
}

/// Validate a stored provider key through the daemon. With `test` true the
/// daemon also runs one live chat call through the router.
pub fn check_provider(
    client: &DaemonClient,
    provider_id: &str,
    model: Option<&str>,
    test: bool,
) -> Result<Value, String> {
    let mut body = json!({ "provider": provider_id, "test": test });
    if let Some(model) = model.map(str::trim).filter(|value| !value.is_empty()) {
        body["model"] = json!(model);
    }
    client.post("/v1/setup/provider/check", Some(&body), TIMEOUT)
}

/// Remove a provider key or plan login through the daemon's setup route.
pub fn remove_provider(client: &DaemonClient, provider_id: &str) -> Result<Value, String> {
    client.request(
        "DELETE",
        "/v1/setup/provider/key",
        Some(&json!({ "provider": provider_id })),
        TIMEOUT,
    )
}

/// Create the daemon's configured main bot if it is not on disk yet.
pub fn ensure_main_bot(client: &DaemonClient) -> Result<Value, String> {
    client.post("/v1/setup/bot", Some(&json!({})), Duration::from_secs(10))
}

/// Persist the onboarding workspace through the daemon so policy and marker are
/// written by the same code path Settings and the daemon read.
pub fn set_workspace(client: &DaemonClient, path: &str) -> Result<Value, String> {
    client.post(
        "/v1/setup/workspace",
        Some(&json!({ "path": path })),
        Duration::from_secs(10),
    )
}

fn with_marker(app_data: &Path, outcome: Value) -> Value {
    let mut view = outcome;
    if let Some(map) = view.as_object_mut() {
        map.insert("marker".to_string(), setup::load_marker(app_data));
    }
    view
}

pub(crate) fn ensure_policy(app_data: &Path) -> Result<(), String> {
    if setup::policy_path(app_data).exists() {
        return Ok(());
    }
    setup::write_workspace_policy(app_data, &setup::default_workspace()).map(|_| ())
}

pub(crate) fn redact(text: &str, secret: &str) -> String {
    if secret.is_empty() {
        return text.to_string();
    }
    text.replace(secret, "[redacted]")
}

#[cfg(test)]
#[path = "provider_setup_tests.rs"]
mod tests;
