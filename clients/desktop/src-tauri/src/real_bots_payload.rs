use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Map, Value, json};

use crate::setup;

/// Daemon-facing bot body for create/patch calls. The desktop UI talks in
/// friendly field names (`description`, `capabilities`, a model string) while
/// the daemon contract uses `job_description`, `tools` and a sticky model
/// object, so every write is translated here and never sent raw.
pub fn to_daemon_body(payload: &Value, app_data: &Path, create: bool) -> Value {
    let Some(source) = payload.as_object() else {
        return json!({});
    };
    let mut body = if create {
        create_base(source, app_data)
    } else {
        Map::new()
    };
    copy_text(source, &mut body, "name", "name");
    copy_text(source, &mut body, "face", "face");
    copy_text(source, &mut body, "job_description", "job_description");
    copy_text(source, &mut body, "description", "job_description");
    copy_text(source, &mut body, "persona", "persona");
    if create {
        fill_create_defaults(&mut body);
    } else {
        copy_optional_fields(source, &mut body);
    }
    if let Some(model) = source.get("model") {
        insert_model(&mut body, model);
    }
    Value::Object(body)
}

fn create_base(source: &Map<String, Value>, app_data: &Path) -> Map<String, Value> {
    let mut body = Map::new();
    let id = source
        .get("id")
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| generated_id(source));
    body.insert("id".to_string(), json!(id));
    let workspace = setup::read_workspace(app_data)
        .unwrap_or_else(|| setup::default_workspace().to_string_lossy().to_string());
    body.insert(
        "workspace".to_string(),
        source.get("workspace").cloned().unwrap_or(json!(workspace)),
    );
    body.insert(
        "tools".to_string(),
        source
            .get("tools")
            .or_else(|| source.get("capabilities"))
            .cloned()
            .unwrap_or_else(|| json!([])),
    );
    body.insert(
        "schedule".to_string(),
        source
            .get("schedule")
            .cloned()
            .unwrap_or_else(|| json!({ "kind": "manual" })),
    );
    body.insert(
        "triggers".to_string(),
        source.get("triggers").cloned().unwrap_or_else(|| json!([])),
    );
    body.insert(
        "memory".to_string(),
        source
            .get("memory")
            .cloned()
            .unwrap_or_else(|| json!({ "shared_with": [] })),
    );
    body
}

fn fill_create_defaults(body: &mut Map<String, Value>) {
    let job = body
        .get("job_description")
        .and_then(Value::as_str)
        .unwrap_or("Helpful assistant.")
        .to_string();
    let persona = body
        .get("persona")
        .and_then(Value::as_str)
        .unwrap_or(&job)
        .to_string();
    body.entry("persona".to_string()).or_insert(json!(job));
    body.entry("job_description".to_string())
        .or_insert(json!(persona));
}

fn copy_optional_fields(source: &Map<String, Value>, body: &mut Map<String, Value>) {
    for key in ["tools", "workspace", "schedule", "triggers", "memory"] {
        if let Some(value) = source.get(key) {
            body.insert(key.to_string(), value.clone());
        }
    }
    if let Some(value) = source.get("capabilities") {
        body.insert("tools".to_string(), value.clone());
    }
    if let Some(paused) = source.get("paused").and_then(Value::as_bool) {
        body.insert("paused".to_string(), json!(paused));
    }
}

fn copy_text(source: &Map<String, Value>, target: &mut Map<String, Value>, from: &str, to: &str) {
    if let Some(Value::String(text)) = source.get(from) {
        target.insert(to.to_string(), json!(text));
    }
}

fn insert_model(body: &mut Map<String, Value>, model: &Value) {
    match model {
        Value::Null => {
            body.remove("model");
        }
        Value::String(text) if text.trim().is_empty() => {
            body.remove("model");
        }
        Value::String(text) => {
            body.insert(
                "model".to_string(),
                json!({ "sticky": true, "provider": Value::Null, "model": text.trim() }),
            );
        }
        Value::Object(_) => {
            body.insert("model".to_string(), model.clone());
        }
        _ => {}
    }
}

fn generated_id(source: &Map<String, Value>) -> String {
    let name = source
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("assistant");
    let slug: String = name
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() {
                ch.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let mut slug = slug.trim_matches('-').to_string();
    if slug.is_empty()
        || !slug
            .chars()
            .next()
            .is_some_and(|ch| ch.is_ascii_alphanumeric())
    {
        slug = format!("bot-{slug}");
    }
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() % 1_000_000)
        .unwrap_or(0);
    let trimmed: String = slug.chars().take(40).collect();
    format!("{}-{millis}", trimmed.trim_end_matches('-'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translates_friendly_fields_to_the_daemon_contract() {
        let dir = std::env::temp_dir().join(format!("hutch-botbody-{}", std::process::id()));
        let body = to_daemon_body(
            &json!({
                "name": "Research Scout",
                "face": "research",
                "description": "Reads papers",
                "capabilities": ["workspace.read", "web.search"],
                "model": "deepseek/model"
            }),
            &dir,
            true,
        );
        assert_eq!(body["name"], "Research Scout");
        assert_eq!(body["job_description"], "Reads papers");
        assert_eq!(body["tools"], json!(["workspace.read", "web.search"]));
        assert_eq!(body["model"]["model"], "deepseek/model");
        assert_eq!(body["model"]["sticky"], true);
        assert!(body["id"].as_str().unwrap().starts_with("research-scout-"));
        assert_eq!(body["schedule"]["kind"], "manual");
        assert_eq!(body["memory"]["shared_with"], json!([]));
    }

    #[test]
    fn patch_maps_description_and_drops_a_null_model() {
        let dir = std::env::temp_dir().join(format!("hutch-botpatch-{}", std::process::id()));
        let body = to_daemon_body(
            &json!({
                "name": "Mail",
                "description": "Reads email",
                "daily_cap_usd": 2.0,
                "model": null
            }),
            &dir,
            false,
        );
        assert_eq!(body["job_description"], "Reads email");
        assert!(body.get("daily_cap_usd").is_none());
        assert!(body.get("model").is_none());
        assert!(body.get("id").is_none());
    }

    #[test]
    fn patch_forwards_a_boolean_paused_and_nothing_else_for_it() {
        let dir = std::env::temp_dir().join(format!("hutch-botpause-{}", std::process::id()));
        let body = to_daemon_body(&json!({"paused": true}), &dir, false);
        assert_eq!(body, json!({"paused": true}));
        let body = to_daemon_body(&json!({"paused": false, "name": "Mail"}), &dir, false);
        assert_eq!(body["paused"], false);
        let body = to_daemon_body(&json!({"paused": "yes"}), &dir, false);
        assert!(
            body.get("paused").is_none(),
            "a non-boolean is never forwarded"
        );
    }

    #[test]
    fn create_never_sends_paused() {
        let dir = std::env::temp_dir().join(format!("hutch-botcreate-{}", std::process::id()));
        let body = to_daemon_body(&json!({"name": "Mail", "paused": true}), &dir, true);
        assert!(body.get("paused").is_none());
    }
}
