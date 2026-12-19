use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use serde_json::{Value, json};

pub(crate) use crate::provider_catalog::{hosted, options};
use crate::{keychain, setup};

pub fn summary(app_data: &Path) -> Value {
    let engine = setup::selected_engine(app_data);
    let marker = setup::load_marker(app_data);
    let reference = engine
        .as_ref()
        .and_then(|engine| engine.get("provider"))
        .and_then(Value::as_str)
        .map(keychain::reference);
    let key_present = reference.as_deref().map(keychain::exists).unwrap_or(false);
    let local = engine
        .as_ref()
        .and_then(|engine| engine.get("kind"))
        .and_then(Value::as_str)
        .is_some_and(|kind| matches!(kind, "ollama" | "lmstudio" | "local"));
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

pub fn connect_own_key(
    app_data: &Path,
    provider_id: &str,
    secret: &str,
    model: &str,
) -> Result<Value, String> {
    hosted(app_data, provider_id)?;
    let outcome = connect_key(app_data, provider_id, secret, model)?;
    ensure_policy(app_data)?;
    Ok(json!({
        "connected": outcome.get("connected").and_then(Value::as_bool).unwrap_or(false),
        "provider": provider_id,
        "model": outcome.get("model").cloned().unwrap_or(Value::Null),
        "key_ref": outcome.get("key_ref").cloned().unwrap_or(Value::Null),
        "test_run": outcome.get("test_run").cloned().unwrap_or(Value::Null),
        "marker": setup::load_marker(app_data),
    }))
}

/// Connects a hosted provider through the daemon's own setup code. The key goes
/// to the daemon on standard input, never as an argument, and the daemon stores
/// it in the keychain, reads live metadata, writes the router and records the
/// real test run in the shared setup marker. An empty model lets the daemon
/// choose its suggested model.
pub(crate) fn connect_key(
    app_data: &Path,
    provider_id: &str,
    secret: &str,
    model: &str,
) -> Result<Value, String> {
    let mut args = vec![
        "setup".to_string(),
        "connect-key".to_string(),
        "--app-data".to_string(),
        app_data.to_string_lossy().to_string(),
        "--provider".to_string(),
        provider_id.to_string(),
    ];
    let model = model.trim();
    if !model.is_empty() {
        args.push("--model".to_string());
        args.push(model.to_string());
    }
    let (stdout, _) =
        run_cli_with_input(&args, Some(secret)).map_err(|error| redact(&error, secret))?;
    serde_json::from_str(&stdout)
        .map_err(|error| format!("the connect call returned no usable result: {error}"))
}

pub fn connect_local(
    app_data: &Path,
    provider_id: &str,
    api_base: &str,
    model: &str,
) -> Result<Value, String> {
    let kind = match provider_id {
        "ollama" | "lmstudio" => provider_id,
        other => return Err(format!("unknown local provider {other}")),
    };
    let model = model.trim();
    if model.is_empty() {
        return Err("Choose a local model.".to_string());
    }
    let record = fetch_local(app_data, kind, api_base, model)?;
    write_router(app_data, &record)?;
    ensure_policy(app_data)?;
    let test = test_call(app_data, provider_id, model, "")?;
    let marker = setup::update_marker(
        app_data,
        json!({
            "provider": provider_id,
            "model": model,
            "test_run_id": test.get("run_id").cloned().unwrap_or(Value::Null),
            "connected_at": setup::now_unix(),
            "skipped_at": Value::Null,
        }),
    )?;
    Ok(json!({
        "connected": true,
        "provider": provider_id,
        "model": model,
        "test_run": test,
        "marker": marker,
    }))
}

fn fetch_local(app_data: &Path, kind: &str, api_base: &str, model: &str) -> Result<Value, String> {
    let args = vec![
        "provider".to_string(),
        "fetch".to_string(),
        "--app-data".to_string(),
        app_data.to_string_lossy().to_string(),
        "--provider".to_string(),
        kind.to_string(),
        "--kind".to_string(),
        kind.to_string(),
        "--display-name".to_string(),
        local_name(kind).to_string(),
        "--api-base".to_string(),
        api_base.to_string(),
        "--auth-method".to_string(),
        "none".to_string(),
        "--model".to_string(),
        model.to_string(),
        "--json".to_string(),
    ];
    let (stdout, stderr) = run_cli(&args)?;
    serde_json::from_str(&stdout).map_err(|error| {
        format!(
            "the local model call returned no usable record: {error}; {}",
            short(&stderr)
        )
    })
}

fn local_name(kind: &str) -> &'static str {
    if kind == "ollama" {
        "Ollama"
    } else {
        "LM Studio"
    }
}

pub(crate) fn write_router(app_data: &Path, record: &Value) -> Result<(), String> {
    let provider = record
        .get("provider")
        .and_then(|value| value.get("id"))
        .and_then(Value::as_str)
        .ok_or("the provider record has no id")?;
    let model = record
        .get("models")
        .and_then(Value::as_array)
        .and_then(|models| models.first())
        .ok_or("the provider record has no model")?;
    let model_id = model
        .get("id")
        .and_then(Value::as_str)
        .ok_or("the provider model has no id")?;
    let tier = model
        .get("tier")
        .and_then(Value::as_str)
        .unwrap_or("balanced");
    let document = json!({
        "contract_version": "1.0.0",
        "provider_order": [provider],
        "difficulty_rules": [{
            "id": "standard-onboarding",
            "difficulty": "standard",
            "tier": tier,
            "provider": provider,
            "model": model_id,
            "reason": "First-run default; routing can be edited later."
        }],
        "bots": {
            "default": {
                "sticky": true,
                "provider": provider,
                "model": model_id,
                "variant": Value::Null,
                "zdr": Value::Null,
            }
        },
        "pinned_notes": {}
    });
    setup::write_atomic(
        &setup::router_path(app_data),
        &(document.to_string() + "\n"),
    )
}

pub(crate) fn ensure_policy(app_data: &Path) -> Result<(), String> {
    if setup::policy_path(app_data).exists() {
        return Ok(());
    }
    setup::write_workspace_policy(app_data, &setup::default_workspace()).map(|_| ())
}

pub(crate) fn test_call(
    app_data: &Path,
    provider_id: &str,
    model: &str,
    secret: &str,
) -> Result<Value, String> {
    let args = vec![
        "provider".to_string(),
        "run".to_string(),
        "--app-data".to_string(),
        app_data.to_string_lossy().to_string(),
        "--provider".to_string(),
        provider_id.to_string(),
        "--model".to_string(),
        model.to_string(),
        "--prompt".to_string(),
        "Connection test only. Reply with the single word OK.".to_string(),
        "--max-tokens".to_string(),
        "32".to_string(),
        "--json".to_string(),
    ];
    match run_cli(&args) {
        Ok((stdout, _)) => serde_json::from_str(&stdout)
            .map_err(|error| format!("the test call returned no usable result: {error}")),
        Err(error) => Err(redact(&error, secret)),
    }
}

pub fn run_cli(args: &[String]) -> Result<(String, String), String> {
    run_cli_with_input(args, None)
}

pub fn run_cli_with_input(
    args: &[String],
    input: Option<&str>,
) -> Result<(String, String), String> {
    let binary = crate::daemon_service::find_binary();
    let mut child = Command::new(&binary)
        .args(args)
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("cannot run {}: {error}", binary.display()))?;
    if let (Some(text), Some(mut stdin)) = (input, child.stdin.take()) {
        stdin
            .write_all(text.as_bytes())
            .map_err(|error| format!("cannot pass input to {}: {error}", binary.display()))?;
    }
    let output = child
        .wait_with_output()
        .map_err(|error| format!("cannot run {}: {error}", binary.display()))?;
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    if output.status.success() {
        return Ok((stdout, stderr));
    }
    let detail = if stderr.is_empty() { stdout } else { stderr };
    Err(format!(
        "the provider call failed (exit {}): {}",
        output.status.code().unwrap_or(-1),
        short(&detail)
    ))
}

pub(crate) fn short(text: &str) -> String {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        "no detail".to_string()
    } else {
        trimmed.chars().take(600).collect()
    }
}

pub(crate) fn redact(text: &str, secret: &str) -> String {
    if secret.is_empty() {
        return text.to_string();
    }
    text.replace(secret, "[redacted]")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_a_secret_in_a_provider_error() {
        assert_eq!(
            redact("bad key sk-test-123", "sk-test-123"),
            "bad key [redacted]"
        );
    }
}
