use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::channel::DaemonClient;
use crate::setup;

const TIMEOUT: Duration = Duration::from_secs(3);

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct BotMeta {
    pub paused: bool,
    pub daily_cap_usd: Option<f64>,
    pub per_run_cap_usd: Option<f64>,
}

pub fn resident_for_face(face: &str) -> &'static str {
    match face.trim().to_lowercase().as_str() {
        "hutch" | "capsule" => "capsule",
        "mail" | "bean" => "bean",
        "research" | "drop" => "drop",
        "code" | "hex" => "hex",
        "money" | "shield" => "shield",
        "orb" => "orb",
        "pebble" => "pebble",
        "triangle" => "triangle",
        _ => "capsule",
    }
}

pub fn bot_meta_path(app_data: &Path) -> PathBuf {
    app_data.join("desktop").join("bot-meta.json")
}

pub fn load_all_meta(app_data: &Path) -> BTreeMap<String, BotMeta> {
    let path = bot_meta_path(app_data);
    fs::read_to_string(&path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

pub fn save_bot_meta(app_data: &Path, bot_id: &str, meta: BotMeta) -> Result<(), String> {
    let mut all = load_all_meta(app_data);
    all.insert(bot_id.to_string(), meta);
    let text = serde_json::to_string_pretty(&all)
        .map_err(|error| format!("cannot serialize bot metadata: {error}"))?;
    setup::write_atomic(&bot_meta_path(app_data), &(text + "\n"))
}

pub fn raw_bots(client: Option<&DaemonClient>, app_data: &Path) -> Vec<Value> {
    if let Some(client) = client
        && let Ok(Value::Array(items)) = client.get("/v1/bots", TIMEOUT)
        && !items.is_empty()
    {
        return sort_bots(items);
    }
    disk_bots(app_data)
}

fn disk_bots(app_data: &Path) -> Vec<Value> {
    let mut items = Vec::new();
    let dir = app_data.join("bots");
    if let Ok(entries) = fs::read_dir(&dir) {
        let mut paths: Vec<PathBuf> = entries
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.extension().and_then(|ext| ext.to_str()) == Some("json"))
            .collect();
        paths.sort();
        for path in paths {
            if let Ok(text) = fs::read_to_string(&path)
                && let Ok(mut value) = serde_json::from_str::<Value>(&text)
            {
                if let Some(map) = value.as_object_mut() {
                    map.insert("configured".to_string(), json!(true));
                }
                items.push(value);
            }
        }
    }
    if !items
        .iter()
        .any(|bot| bot.get("id").and_then(Value::as_str) == Some("default"))
    {
        items.push(implicit_main(app_data));
    }
    sort_bots(items)
}

fn implicit_main(app_data: &Path) -> Value {
    let model = setup::selected_engine(app_data).unwrap_or(Value::Null);
    json!({
        "id": "default",
        "configured": false,
        "name": "Hutch",
        "face": "capsule",
        "job_description": "Talks with you, answers quick things itself and opens a chat with the right assistant for bigger jobs.",
        "persona": Value::Null,
        "tools": [],
        "workspace": setup::read_workspace(app_data),
        "schedule": { "kind": "manual" },
        "triggers": [],
        "memory": { "shared_with": [] },
        "model": model,
    })
}

fn sort_bots(mut items: Vec<Value>) -> Vec<Value> {
    items.sort_by(|left, right| {
        let l_id = left.get("id").and_then(Value::as_str).unwrap_or("");
        let r_id = right.get("id").and_then(Value::as_str).unwrap_or("");
        let l_rank = if l_id == "default" { 0 } else { 1 };
        let r_rank = if r_id == "default" { 0 } else { 1 };
        l_rank.cmp(&r_rank).then_with(|| l_id.cmp(r_id))
    });
    items
}

pub fn bot_model_label(bot: &Value, app_data: &Path) -> String {
    let model = bot.get("model");
    let model_id = model
        .and_then(|value| value.get("model"))
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty());
    let provider = model
        .and_then(|value| value.get("provider"))
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty());
    if let Some(m) = model_id {
        return match provider {
            Some(p) => format!("{m} · {p}"),
            None => m.to_string(),
        };
    }
    if let Some(engine) = setup::selected_engine(app_data) {
        let em = engine.get("model").and_then(Value::as_str).unwrap_or("");
        let ep = engine.get("provider").and_then(Value::as_str).unwrap_or("");
        if !em.is_empty() {
            return if ep.is_empty() {
                em.to_string()
            } else {
                format!("{em} · {ep}")
            };
        }
    }
    "Default routing".to_string()
}

pub fn list_assistant_summaries(client: Option<&DaemonClient>, app_data: &Path) -> Vec<Value> {
    let meta = load_all_meta(app_data);
    raw_bots(client, app_data)
        .into_iter()
        .map(|bot| summary_json(&bot, &meta))
        .collect()
}

pub fn summary_json(bot: &Value, meta_map: &BTreeMap<String, BotMeta>) -> Value {
    let id = bot.get("id").and_then(Value::as_str).unwrap_or("default");
    let name = bot.get("name").and_then(Value::as_str).unwrap_or(id);
    let face = bot.get("face").and_then(Value::as_str).unwrap_or("capsule");
    let role = bot
        .get("job_description")
        .and_then(Value::as_str)
        .unwrap_or("");
    let paused = meta_map.get(id).is_some_and(|meta| meta.paused);
    let (state, status) = if paused {
        ("asleep", "Paused")
    } else {
        ("idle", "Ready")
    };
    json!({
        "id": id,
        "name": name,
        "resident": resident_for_face(face),
        "face": face,
        "state": state,
        "status": status,
        "paused": paused,
        "role": role,
        "href": format!("#/assistants/{id}"),
    })
}

pub fn get_assistant_view(
    client: Option<&DaemonClient>,
    app_data: &Path,
    bot_id: &str,
    chats: Vec<Value>,
) -> Result<Value, String> {
    let bots = raw_bots(client, app_data);
    let bot = bots
        .iter()
        .find(|item| item.get("id").and_then(Value::as_str) == Some(bot_id))
        .cloned()
        .ok_or_else(|| format!("Assistant {bot_id} was not found."))?;
    let meta_map = load_all_meta(app_data);
    let meta = meta_map.get(bot_id).cloned().unwrap_or_default();
    let prefs = crate::preferences::load_preferences(app_data).unwrap_or_default();
    let summary = summary_json(&bot, &meta_map);
    let rules = standing_rules_for(client, bot_id);
    let memory = crate::real_memory::bot_memory_preview(app_data, &bot);
    let fallback = prefs
        .models
        .fallback_model
        .unwrap_or_else(|| "None configured".to_string());
    Ok(json!({
        "summary": summary,
        "configured": bot.get("configured").and_then(Value::as_bool).unwrap_or(false),
        "description": bot.get("job_description").and_then(Value::as_str).unwrap_or(""),
        "persona": bot.get("persona").and_then(Value::as_str).unwrap_or(""),
        "model": bot_model_label(&bot, app_data),
        "model_config": bot.get("model").cloned().unwrap_or(Value::Null),
        "fallback": fallback,
        "tools": bot.get("tools").cloned().unwrap_or_else(|| json!([])),
        "workspace": bot.get("workspace").cloned().unwrap_or(Value::Null),
        "schedule": bot.get("schedule").cloned().unwrap_or_else(|| json!({ "kind": "manual" })),
        "paused": meta.paused,
        "daily_cap_usd": meta.daily_cap_usd,
        "per_run_cap_usd": meta.per_run_cap_usd,
        "memory": memory,
        "standing_rules": rules,
        "chats": chats,
    }))
}

fn standing_rules_for(client: Option<&DaemonClient>, bot_id: &str) -> Vec<Value> {
    let Some(client) = client else {
        return Vec::new();
    };
    let Ok(Value::Array(rules)) = client.get("/v1/standing-rules", TIMEOUT) else {
        return Vec::new();
    };
    rules
        .into_iter()
        .filter(|rule| {
            let scope = rule.get("bot_id").and_then(Value::as_str).unwrap_or("");
            scope.is_empty() || scope == "*" || scope == bot_id
        })
        .collect()
}

pub fn create_bot(
    client: Option<&DaemonClient>,
    app_data: &Path,
    payload: &Value,
) -> Result<Value, String> {
    let client = client.ok_or_else(|| {
        "The Hutch engine is stopped. Start the engine to create an assistant.".to_string()
    })?;
    let mut body = payload.clone();
    if let Some(map) = body.as_object_mut() {
        let workspace = setup::read_workspace(app_data)
            .unwrap_or_else(|| setup::default_workspace().to_string_lossy().to_string());
        map.entry("workspace").or_insert_with(|| json!(workspace));
        map.entry("tools").or_insert_with(|| json!([]));
        map.entry("schedule")
            .or_insert_with(|| json!({ "kind": "manual" }));
        let default_persona = map
            .get("job_description")
            .and_then(Value::as_str)
            .unwrap_or("Helpful assistant.")
            .to_string();
        map.entry("persona")
            .or_insert_with(|| json!(default_persona));
    }
    client.post("/v1/bots", Some(&body), Duration::from_secs(5))
}

pub fn update_bot(
    client: Option<&DaemonClient>,
    app_data: &Path,
    bot_id: &str,
    payload: &Value,
) -> Result<Value, String> {
    apply_meta_patch(app_data, bot_id, payload)?;
    let daemon_patch = strip_meta_fields(payload);
    if daemon_patch.as_object().is_none_or(|map| map.is_empty()) {
        return get_assistant_view(client, app_data, bot_id, Vec::new());
    }
    let client = client.ok_or_else(|| {
        "The Hutch engine is stopped. Start the engine to update an assistant.".to_string()
    })?;
    let exists_on_disk = app_data
        .join("bots")
        .join(format!("{bot_id}.json"))
        .exists();
    if bot_id == "default" && !exists_on_disk {
        return create_default_from_patch(client, app_data, &daemon_patch);
    }
    client.request(
        "PATCH",
        &format!("/v1/bots/{bot_id}"),
        Some(&daemon_patch),
        Duration::from_secs(5),
    )
}

fn create_default_from_patch(
    client: &DaemonClient,
    app_data: &Path,
    daemon_patch: &Value,
) -> Result<Value, String> {
    let mut body = implicit_main(app_data);
    if let (Some(target), Some(source)) = (body.as_object_mut(), daemon_patch.as_object()) {
        target.remove("configured");
        target.remove("triggers");
        for (key, value) in source {
            target.insert(key.clone(), value.clone());
        }
        if target.get("persona").is_none_or(Value::is_null) {
            let job = target
                .get("job_description")
                .and_then(Value::as_str)
                .unwrap_or("Main assistant")
                .to_string();
            target.insert("persona".to_string(), json!(job));
        }
        if target.get("workspace").is_none_or(Value::is_null) {
            let ws = setup::read_workspace(app_data)
                .unwrap_or_else(|| setup::default_workspace().to_string_lossy().to_string());
            target.insert("workspace".to_string(), json!(ws));
        }
        if target.get("model") == Some(&Value::Null) {
            target.remove("model");
        }
    }
    client.post("/v1/bots", Some(&body), Duration::from_secs(5))
}

fn apply_meta_patch(app_data: &Path, bot_id: &str, payload: &Value) -> Result<(), String> {
    let mut meta = load_all_meta(app_data)
        .get(bot_id)
        .cloned()
        .unwrap_or_default();
    let mut changed = false;
    if let Some(paused) = payload.get("paused").and_then(Value::as_bool) {
        meta.paused = paused;
        changed = true;
    }
    if let Some(value) = payload.get("daily_cap_usd") {
        meta.daily_cap_usd = value.as_f64();
        changed = true;
    }
    if let Some(value) = payload.get("per_run_cap_usd") {
        meta.per_run_cap_usd = value.as_f64();
        changed = true;
    }
    if changed {
        save_bot_meta(app_data, bot_id, meta)?;
    }
    Ok(())
}

fn strip_meta_fields(payload: &Value) -> Value {
    let Some(map) = payload.as_object() else {
        return json!({});
    };
    let mut clean = serde_json::Map::new();
    for (key, value) in map {
        if !matches!(key.as_str(), "paused" | "daily_cap_usd" | "per_run_cap_usd") {
            clean.insert(key.clone(), value.clone());
        }
    }
    Value::Object(clean)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_faces_to_valid_colony_residents() {
        assert_eq!(resident_for_face("hutch"), "capsule");
        assert_eq!(resident_for_face("mail"), "bean");
        assert_eq!(resident_for_face("research"), "drop");
        assert_eq!(resident_for_face("code"), "hex");
        assert_eq!(resident_for_face("money"), "shield");
        assert_eq!(resident_for_face("orb"), "orb");
        assert_eq!(resident_for_face("unknown"), "capsule");
    }

    #[test]
    fn disk_bots_always_includes_default_main() {
        let dir = std::env::temp_dir().join(format!("hutch-bots-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let bots = list_assistant_summaries(None, &dir);
        assert_eq!(bots.len(), 1);
        assert_eq!(bots[0]["id"], "default");
        assert_eq!(bots[0]["name"], "Hutch");
        let _ = fs::remove_dir_all(&dir);
    }
}
