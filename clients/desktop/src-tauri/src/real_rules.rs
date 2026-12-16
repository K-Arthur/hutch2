use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{Value, json};

use crate::channel::DaemonClient;
use crate::{keychain, local_models, settings_providers, setup};

const TIMEOUT: Duration = Duration::from_secs(5);

pub fn list_standing_rules(client: Option<&DaemonClient>) -> Result<Value, String> {
    let client = client.ok_or_else(|| "The Hutch engine is not connected.".to_string())?;
    client.get("/v1/standing-rules", TIMEOUT)
}

pub fn edit_standing_rule(
    client: Option<&DaemonClient>,
    rule_id: &str,
    patch: &Value,
) -> Result<Value, String> {
    let client = client.ok_or_else(|| "The Hutch engine is not connected.".to_string())?;
    client.request(
        "PATCH",
        &format!("/v1/standing-rules/{rule_id}"),
        Some(patch),
        TIMEOUT,
    )
}

pub fn revoke_standing_rule(client: Option<&DaemonClient>, rule_id: &str) -> Result<Value, String> {
    let client = client.ok_or_else(|| "The Hutch engine is not connected.".to_string())?;
    client.post(
        &format!("/v1/standing-rules/{rule_id}/revoke"),
        Some(&json!({})),
        TIMEOUT,
    )
}

pub fn list_skills(client: Option<&DaemonClient>, app_data: &Path) -> Value {
    let skills = client
        .and_then(|c| c.get("/v1/skills", TIMEOUT).ok())
        .filter(|v| v.is_array())
        .unwrap_or_else(|| json!([]));
    let mcp = list_mcp_servers(app_data);
    json!({
        "skills": skills,
        "mcp_servers": mcp,
        "skills_dir": app_data.join("skills").to_string_lossy(),
    })
}

pub fn get_skill(client: Option<&DaemonClient>, skill_id: &str) -> Result<Value, String> {
    let client = client.ok_or_else(|| "The Hutch engine is not connected.".to_string())?;
    client.get(&format!("/v1/skills/{skill_id}"), TIMEOUT)
}

pub fn pass_skill_gate(
    client: Option<&DaemonClient>,
    skill_id: &str,
    digest: &str,
) -> Result<Value, String> {
    let client = client.ok_or_else(|| "The Hutch engine is not connected.".to_string())?;
    client.post(
        &format!("/v1/skills/{skill_id}/gate"),
        Some(&json!({ "digest": digest })),
        TIMEOUT,
    )
}

pub fn list_mcp_servers(app_data: &Path) -> Vec<Value> {
    let dir = app_data.join("mcp");
    let Ok(entries) = fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) == Some("json")
            && let Ok(text) = fs::read_to_string(&path)
            && let Ok(val) = serde_json::from_str::<Value>(&text)
        {
            out.push(val);
        }
    }
    out
}

pub fn get_coding_diff(client: Option<&DaemonClient>, run_id: &str) -> Result<Value, String> {
    let client = client.ok_or_else(|| "The Hutch engine is not connected.".to_string())?;
    client.get(&format!("/v1/coding/runs/{run_id}/diff"), TIMEOUT)
}

pub fn coding_diff_action(
    client: Option<&DaemonClient>,
    run_id: &str,
    action: &str,
) -> Result<Value, String> {
    if !matches!(action, "apply" | "discard") {
        return Err(format!("unknown coding diff action {action}"));
    }
    let client = client.ok_or_else(|| "The Hutch engine is not connected.".to_string())?;
    client.post(
        &format!("/v1/coding/runs/{run_id}/diff/{action}"),
        Some(&json!({})),
        TIMEOUT,
    )
}

pub fn models_catalog(client: Option<&DaemonClient>, app_data: &Path) -> Result<Value, String> {
    let providers = settings_providers::list(app_data)?;
    let local = local_models::detect();
    let setup_state = client.and_then(|c| c.get("/v1/setup", TIMEOUT).ok());
    let subscriptions = client.and_then(|c| c.get("/v1/setup/subscriptions", TIMEOUT).ok());
    Ok(json!({
        "providers": providers,
        "local": local,
        "setup": setup_state,
        "subscriptions": subscriptions,
    }))
}

fn channels_path(app_data: &Path) -> PathBuf {
    app_data.join("channels").join("channels.json")
}

pub fn list_channels(app_data: &Path) -> Value {
    let raw = fs::read_to_string(channels_path(app_data))
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .unwrap_or_else(|| json!({}));
    let telegram = raw.get("telegram").cloned().unwrap_or_else(|| json!({}));
    let email = raw.get("email").cloned().unwrap_or_else(|| json!({}));
    let tg_ref = keychain::reference("channel-telegram");
    let tg_has_token = keychain::exists(&tg_ref);
    json!({
        "telegram": {
            "enabled": telegram.get("enabled").and_then(Value::as_bool).unwrap_or(false),
            "bot_username": telegram.get("bot_username").and_then(Value::as_str).unwrap_or(""),
            "allowed_accounts": telegram.get("allowed_accounts").cloned().unwrap_or_else(|| json!([])),
            "token_in_keychain": tg_has_token,
            "key_ref": tg_ref,
        },
        "email": {
            "enabled": email.get("enabled").and_then(Value::as_bool).unwrap_or(false),
            "address": email.get("address").and_then(Value::as_str).unwrap_or(""),
            "allowed_senders": email.get("allowed_senders").cloned().unwrap_or_else(|| json!([])),
        },
        "rules": [
            { "label": "Start a job", "value": "Yes", "note": "Your message becomes a job chat. Never auto-approves." },
            { "label": "Answer an approval", "value": "Never", "note": "A reply like \"yes\" is ignored. Approvals stay on desktop or paired phone." },
            { "label": "Send results back", "value": "Summary only", "note": "Files and drafts open only on your devices." }
        ]
    })
}

pub fn save_channel(app_data: &Path, payload: &Value) -> Result<Value, String> {
    let kind = payload
        .get("kind")
        .and_then(Value::as_str)
        .ok_or_else(|| "channel kind is required".to_string())?;
    let mut doc = fs::read_to_string(channels_path(app_data))
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}));
    match kind {
        "telegram" => {
            if let Some(token) = payload.get("token").and_then(Value::as_str)
                && !token.trim().is_empty()
            {
                let reference = keychain::reference("channel-telegram");
                keychain::store_secret(&reference, "Hutch Telegram Bot", token.trim())?;
            }
            let entry = json!({
                "enabled": payload.get("enabled").and_then(Value::as_bool).unwrap_or(true),
                "bot_username": payload.get("bot_username").and_then(Value::as_str).unwrap_or("").trim(),
                "allowed_accounts": payload.get("allowed_accounts").cloned().unwrap_or_else(|| json!([])),
            });
            if let Some(map) = doc.as_object_mut() {
                map.insert("telegram".to_string(), entry);
            }
        }
        "email" => {
            let entry = json!({
                "enabled": payload.get("enabled").and_then(Value::as_bool).unwrap_or(true),
                "address": payload.get("address").and_then(Value::as_str).unwrap_or("").trim(),
                "allowed_senders": payload.get("allowed_senders").cloned().unwrap_or_else(|| json!([])),
            });
            if let Some(map) = doc.as_object_mut() {
                map.insert("email".to_string(), entry);
            }
        }
        other => return Err(format!("unsupported channel kind {other}")),
    }
    let encoded = serde_json::to_string_pretty(&doc)
        .map_err(|error| format!("cannot encode channels: {error}"))?;
    setup::write_atomic(&channels_path(app_data), &(encoded + "\n"))?;
    Ok(list_channels(app_data))
}
