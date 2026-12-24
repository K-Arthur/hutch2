use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

const POLICY_CONFIG_VERSION: &str = "1.1.0";
const ONBOARDING_FILE: &str = "desktop/onboarding.json";
const POLICY_FILE: &str = "policy/policy.json";
const ROUTER_FILE: &str = "router.json";
const PROVIDERS_DIR: &str = "providers";

pub fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

pub fn onboarding_path(app_data: &Path) -> PathBuf {
    app_data.join(ONBOARDING_FILE)
}

pub fn policy_path(app_data: &Path) -> PathBuf {
    app_data.join(POLICY_FILE)
}

pub fn router_path(app_data: &Path) -> PathBuf {
    app_data.join(ROUTER_FILE)
}

pub fn providers_dir(app_data: &Path) -> PathBuf {
    app_data.join(PROVIDERS_DIR)
}

pub fn load_marker(app_data: &Path) -> Value {
    fs::read_to_string(onboarding_path(app_data))
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}))
}

pub fn save_marker(app_data: &Path, marker: &Value) -> Result<(), String> {
    let path = onboarding_path(app_data);
    write_atomic(&path, &(marker.to_string() + "\n"))
}

pub fn update_marker(app_data: &Path, patch: Value) -> Result<Value, String> {
    let mut marker = load_marker(app_data);
    if let (Some(target), Some(source)) = (marker.as_object_mut(), patch.as_object()) {
        for (key, value) in source {
            target.insert(key.clone(), value.clone());
        }
    }
    save_marker(app_data, &marker)?;
    Ok(marker)
}

pub fn mark_skipped(app_data: &Path) -> Result<Value, String> {
    update_marker(app_data, json!({ "skipped_at": now_unix() }))
}

pub fn mark_completed(app_data: &Path) -> Result<Value, String> {
    update_marker(
        app_data,
        json!({
            "completed_at": now_unix(),
            "skipped_at": Value::Null,
        }),
    )
}

pub fn marker_string(marker: &Value, key: &str) -> Option<String> {
    marker.get(key).and_then(Value::as_str).map(str::to_string)
}

pub fn status(app_data: &Path) -> Value {
    let marker = load_marker(app_data);
    let provider = crate::provider_setup::summary(app_data);
    let completed = marker
        .get("completed_at")
        .is_some_and(|value| !value.is_null());
    let skipped = marker
        .get("skipped_at")
        .is_some_and(|value| !value.is_null());
    let state = if completed {
        "complete"
    } else if skipped {
        "skipped"
    } else {
        "new"
    };
    let workspace = read_workspace(app_data);
    json!({
        "state": state,
        "show_onboarding": state == "new",
        "completed": completed,
        "skipped": skipped,
        "connected": provider.get("connected").and_then(Value::as_bool).unwrap_or(false),
        "provider": provider.get("provider").cloned().unwrap_or(Value::Null),
        "model": provider.get("model").cloned().unwrap_or(Value::Null),
        "provider_kind": provider.get("kind").cloned().unwrap_or(Value::Null),
        "test_run_id": marker.get("test_run_id").cloned().unwrap_or(Value::Null),
        "workspace": workspace,
        "policy_path": policy_path(app_data).to_string_lossy(),
        "practice_run_id": marker.get("practice_run_id").cloned().unwrap_or(Value::Null),
        "practice_decision": marker.get("practice_decision").cloned().unwrap_or(Value::Null),
        "permissions": crate::platform::permissions(app_data),
    })
}

pub fn provider_configured(app_data: &Path) -> bool {
    let has_provider = fs::read_dir(providers_dir(app_data))
        .map(|entries| {
            entries.flatten().any(|entry| {
                entry.path().extension().and_then(|value| value.to_str()) == Some("json")
            })
        })
        .unwrap_or(false);
    let marker = load_marker(app_data);
    let tested = marker
        .get("test_run_id")
        .is_some_and(|value| !value.is_null());
    has_provider && router_path(app_data).exists() && policy_path(app_data).exists() && tested
}

pub fn read_workspace(app_data: &Path) -> Option<String> {
    let text = fs::read_to_string(policy_path(app_data)).ok()?;
    let value: Value = serde_json::from_str(&text).ok()?;
    value
        .get("workspace")
        .and_then(Value::as_str)
        .map(str::to_string)
}

pub fn default_workspace() -> PathBuf {
    if let Some(path) = std::env::var_os("HUTCH_DEFAULT_WORKSPACE") {
        return PathBuf::from(path);
    }
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    home.join("Hutch")
}

pub fn write_workspace_policy(app_data: &Path, workspace: &Path) -> Result<Value, String> {
    fs::create_dir_all(workspace)
        .map_err(|error| format!("cannot create {}: {error}", workspace.display()))?;
    let canonical = fs::canonicalize(workspace)
        .map_err(|error| format!("cannot resolve {}: {error}", workspace.display()))?;
    let path = policy_path(app_data);
    let mut document = read_policy_document(&path);
    if let Some(map) = document.as_object_mut() {
        map.insert("policy_version".to_string(), json!(POLICY_CONFIG_VERSION));
        map.insert("workspace".to_string(), json!(canonical.to_string_lossy()));
        map.entry("park_ttl_seconds").or_insert(json!(300));
        map.entry("barred_classes").or_insert(json!(["sign"]));
        map.entry("caps").or_insert(json!({}));
        map.entry("profile_by_bot").or_insert(json!({}));
        map.insert(
            "allowlists".to_string(),
            with_workspace_allowlist(map.get("allowlists"), &canonical),
        );
    }
    write_atomic(&path, &(document.to_string() + "\n"))?;
    Ok(json!({
        "workspace": canonical.to_string_lossy(),
        "policy_path": path.to_string_lossy(),
        "auto_allow": false,
        "policy_version": POLICY_CONFIG_VERSION,
    }))
}

fn read_policy_document(path: &Path) -> Value {
    fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}))
}

fn with_workspace_allowlist(allowlists: Option<&Value>, workspace: &Path) -> Value {
    let mut allowlists = allowlists
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let mut paths = allowlists
        .get("paths")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    paths.retain(|entry| entry.get("id").and_then(Value::as_str) != Some("workspace"));
    paths.push(json!({
        "id": "workspace",
        "value": workspace.to_string_lossy(),
        "classes": ["read", "write"],
        "auto_allow": false,
    }));
    allowlists.insert("paths".to_string(), Value::Array(paths));
    Value::Object(allowlists)
}

pub fn write_atomic(path: &Path, text: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
    }
    let temp = path.with_extension(format!("tmp-{}", std::process::id()));
    fs::write(&temp, text).map_err(|error| format!("cannot write {}: {error}", temp.display()))?;
    if path.exists() {
        fs::remove_file(path)
            .map_err(|error| format!("cannot replace {}: {error}", path.display()))?;
    }
    fs::rename(&temp, path).map_err(|error| format!("cannot finish {}: {error}", path.display()))
}

pub fn read_json(path: &Path) -> Option<Value> {
    fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
}

pub fn selected_engine(app_data: &Path) -> Option<Value> {
    let router = read_json(&router_path(app_data))?;
    let choice = router
        .get("bots")
        .and_then(|bots| bots.get("default"))
        .cloned()
        .unwrap_or_else(|| json!({}));
    let mut provider = choice
        .get("provider")
        .and_then(Value::as_str)
        .map(str::to_string);
    let mut model = choice
        .get("model")
        .and_then(Value::as_str)
        .map(str::to_string);
    if provider.is_none() || model.is_none() {
        let rule = router
            .get("difficulty_rules")
            .and_then(Value::as_array)
            .and_then(|rules| {
                rules
                    .iter()
                    .find(|rule| rule.get("difficulty").and_then(Value::as_str) == Some("standard"))
            })
            .or_else(|| {
                router
                    .get("difficulty_rules")
                    .and_then(Value::as_array)?
                    .first()
            });
        provider = provider.or_else(|| {
            rule.and_then(|rule| rule.get("provider"))
                .and_then(Value::as_str)
                .map(str::to_string)
        });
        model = model.or_else(|| {
            rule.and_then(|rule| rule.get("model"))
                .and_then(Value::as_str)
                .map(str::to_string)
        });
    }
    let provider = provider?;
    let record = read_json(&providers_dir(app_data).join(format!("{provider}.json")))?;
    let kind = record
        .get("provider")
        .and_then(|provider| provider.get("kind"))
        .and_then(Value::as_str)
        .unwrap_or("other")
        .to_string();
    let model = model.or_else(|| {
        record
            .get("models")
            .and_then(Value::as_array)
            .and_then(|models| models.first())
            .and_then(|model| model.get("id"))
            .and_then(Value::as_str)
            .map(str::to_string)
    })?;
    Some(json!({ "provider": provider, "model": model, "kind": kind }))
}
