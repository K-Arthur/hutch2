use std::fs;
use std::path::Path;
use std::time::Duration;

use serde_json::{Value, json};

use crate::channel::DaemonClient;
use crate::{local_models, settings_providers};

const TIMEOUT: Duration = Duration::from_secs(5);

pub fn list_standing_rules(client: Option<&DaemonClient>) -> Result<Value, String> {
    let client = client.ok_or_else(|| "The Hutch engine is not connected.".to_string())?;
    let value = client.get_cached("/v1/standing-rules", TIMEOUT)?;
    match value {
        Value::Array(items) => Ok(Value::Array(items.into_iter().map(enrich_rule).collect())),
        other => Ok(other),
    }
}

/// Adds the display words the desktop needs to the daemon's raw RuleView
/// shape without altering the fields a PATCH must send back.
pub fn enrich_rule(rule: Value) -> Value {
    let mut rule = rule;
    let Some(map) = rule.as_object_mut() else {
        return rule;
    };
    let class = map
        .get("action_class")
        .and_then(Value::as_str)
        .unwrap_or("action")
        .to_string();
    let scope = map.get("scope").cloned().unwrap_or(Value::Null);
    let scope_label = match scope.get("value").and_then(Value::as_str) {
        Some(value) if !value.is_empty() => format!(
            "{}: {}",
            scope.get("kind").and_then(Value::as_str).unwrap_or("scope"),
            value
        ),
        _ => "All assistants".to_string(),
    };
    let state = map
        .get("state")
        .and_then(Value::as_str)
        .unwrap_or("active")
        .to_string();
    map.insert(
        "label".to_string(),
        json!(format!("{} · {}", class, scope_label)),
    );
    map.insert(
        "effect".to_string(),
        json!(if state == "active" {
            "allow".to_string()
        } else {
            state
        }),
    );
    map.insert("scope_label".to_string(), json!(scope_label));
    rule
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

/// The skill catalog from the daemon. A failed read is an error, never an empty
/// catalog: "No skills installed" would be false.
pub fn list_skills(client: Option<&DaemonClient>, app_data: &Path) -> Result<Value, String> {
    let client = client.ok_or_else(|| "The Hutch engine is not connected.".to_string())?;
    let skills = client
        .get("/v1/skills", TIMEOUT)
        .map_err(|error| format!("The skill list could not be read: {error}"))?;
    if !skills.is_array() {
        return Err(
            "The skill list came back in a shape this app does not understand.".to_string(),
        );
    }
    let mcp = client
        .get("/v1/mcp/servers", TIMEOUT)
        .unwrap_or_else(|_| Value::Array(list_mcp_servers(app_data)));
    Ok(json!({
        "skills": skills,
        "mcp_servers": mcp,
        "skills_dir": app_data.join("skills").to_string_lossy(),
    }))
}

fn valid_skill_id(skill_id: &str) -> Result<(), String> {
    let mut chars = skill_id.chars();
    let Some(first) = chars.next() else {
        return Err("A skill id is required.".to_string());
    };
    if !first.is_ascii_alphanumeric()
        || !chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
    {
        return Err(format!("{skill_id:?} is not a skill id."));
    }
    Ok(())
}

/// Enable or disable one discovered skill through the daemon without deleting
/// its folder; the catalog reload stays daemon-owned.
pub fn set_skill_enabled(
    client: Option<&DaemonClient>,
    skill_id: &str,
    enabled: bool,
) -> Result<Value, String> {
    let client = client.ok_or_else(|| "The Hutch engine is not connected.".to_string())?;
    valid_skill_id(skill_id)?;
    let action = if enabled { "enable" } else { "disable" };
    client.post(
        &format!("/v1/skills/{skill_id}/{action}"),
        Some(&json!({})),
        TIMEOUT,
    )
}

/// Re-scan the layered skill roots and refresh the daemon catalog.
pub fn reload_skills(client: Option<&DaemonClient>) -> Result<Value, String> {
    let client = client.ok_or_else(|| "The Hutch engine is not connected.".to_string())?;
    client.post("/v1/skills/reload", Some(&json!({})), TIMEOUT)
}

/// Activate one gated skill on demand and return its SKILL.md instructions.
pub fn activate_skill(client: Option<&DaemonClient>, skill_id: &str) -> Result<Value, String> {
    let client = client.ok_or_else(|| "The Hutch engine is not connected.".to_string())?;
    valid_skill_id(skill_id)?;
    client.post(
        &format!("/v1/skills/{skill_id}/activate"),
        Some(&json!({})),
        TIMEOUT,
    )
}

/// Read one references/ or assets/ text file of a skill on demand.
pub fn read_skill_reference(
    client: Option<&DaemonClient>,
    skill_id: &str,
    path: &str,
) -> Result<Value, String> {
    let client = client.ok_or_else(|| "The Hutch engine is not connected.".to_string())?;
    valid_skill_id(skill_id)?;
    client.post(
        &format!("/v1/skills/{skill_id}/read"),
        Some(&json!({ "path": path })),
        TIMEOUT,
    )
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

/// The assistants Hutch ships (Studio and Planner) and whether each is added.
pub fn list_ready_made(client: Option<&DaemonClient>) -> Result<Value, String> {
    let client = client.ok_or_else(|| "The Hutch engine is not connected.".to_string())?;
    let items = client
        .get("/v1/ready-made", TIMEOUT)
        .map_err(|error| format!("The ready-made list could not be read: {error}"))?;
    if !items.is_array() {
        return Err(
            "The ready-made list came back in a shape this app does not understand.".to_string(),
        );
    }
    Ok(items)
}

/// Adds one ready-made assistant. It writes its skills and the assistant, and
/// allows nothing: each skill is still reviewed through the first-use gate.
pub fn add_ready_made(client: Option<&DaemonClient>, id: &str) -> Result<Value, String> {
    let client = client.ok_or_else(|| "The Hutch engine is not connected.".to_string())?;
    if id.is_empty()
        || !id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    {
        return Err(format!("{id:?} is not a ready-made assistant id."));
    }
    client.post(
        &format!("/v1/ready-made/{id}/add"),
        Some(&json!({})),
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
            && let Ok(mut val) = serde_json::from_str::<Value>(&text)
        {
            if let Some(env) = val.get_mut("env").and_then(Value::as_object_mut) {
                for value in env.values_mut() {
                    *value = json!("[redacted]");
                }
            }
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
    let (providers, catalog_error) = settings_providers::list(client, app_data);
    let local = local_models::detect();
    let setup_state = client.and_then(|c| c.get("/v1/setup", TIMEOUT).ok());
    let subscriptions = client.and_then(|c| c.get("/v1/setup/subscriptions", TIMEOUT).ok());
    Ok(json!({
        "providers": providers,
        "catalog_error": catalog_error,
        "local": local,
        "setup": setup_state,
        "subscriptions": subscriptions,
    }))
}

#[cfg(test)]
#[path = "real_rules_tests.rs"]
mod tests;
