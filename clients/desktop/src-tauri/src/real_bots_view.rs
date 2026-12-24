use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

use serde_json::{Value, json};

use crate::channel::DaemonClient;
use crate::real_bots::{BotMeta, bot_model_label, load_all_meta, raw_bots, summary_json};
use crate::real_rules;

const TIMEOUT: Duration = Duration::from_secs(3);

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
    let meta_map: BTreeMap<String, BotMeta> = load_all_meta(app_data);
    let meta = meta_map.get(bot_id).cloned().unwrap_or_default();
    let prefs = crate::preferences::load_preferences(app_data).unwrap_or_default();
    let summary = summary_json(&bot);
    let rules = standing_rules_for(client, bot_id);
    let memory = memory_summary(crate::real_memory::bot_memory_preview(app_data, &bot));
    let fallback = prefs
        .models
        .fallback_model
        .unwrap_or_else(|| "None configured".to_string());
    let assistant = assistant_json(
        &bot, bot_id, &summary, &meta, &fallback, app_data, &memory, rules,
    );
    let recent_chats = recent_chats_json(&chats);
    Ok(json!({
        "id": bot_id,
        "name": summary.get("name").cloned().unwrap_or_else(|| json!(bot_id)),
        "assistant": assistant,
        "summary": summary,
        "configured": assistant["configured"],
        "description": assistant["description"],
        "persona": assistant["persona"],
        "model": assistant["model"],
        "model_config": assistant["model_config"],
        "fallback": assistant["fallback"],
        "tools": assistant["tools"],
        "workspace": assistant["workspace"],
        "schedule": assistant["schedule"],
        "paused": assistant["paused"],
        "paused_since": assistant["paused_since"],
        "daily_cap_usd": meta.daily_cap_usd,
        "per_run_cap_usd": meta.per_run_cap_usd,
        "memory": assistant["memory"],
        "standing_rules": assistant["standing_rules"],
        "chats": chats,
        "recent_chats": recent_chats,
    }))
}

#[allow(clippy::too_many_arguments)]
fn assistant_json(
    bot: &Value,
    bot_id: &str,
    summary: &Value,
    meta: &BotMeta,
    fallback: &str,
    app_data: &Path,
    memory: &Value,
    rules: Vec<Value>,
) -> Value {
    let tools = bot.get("tools").cloned().unwrap_or_else(|| json!([]));
    let description = bot
        .get("job_description")
        .and_then(Value::as_str)
        .unwrap_or("");
    let provider = bot
        .pointer("/model/provider")
        .and_then(Value::as_str)
        .unwrap_or("Auto-routed");
    json!({
        "id": bot_id,
        "default": bot_id == "default",
        "configured": bot.get("configured").and_then(Value::as_bool).unwrap_or(false),
        "name": summary.get("name").cloned().unwrap_or_else(|| json!(bot_id)),
        "face": summary.get("face").cloned().unwrap_or_else(|| json!("capsule")),
        "resident": summary.get("resident").cloned().unwrap_or_else(|| json!("capsule")),
        "state": summary.get("state").cloned().unwrap_or_else(|| json!("idle")),
        "status": summary.get("status").cloned().unwrap_or_else(|| json!("Ready")),
        "role": description,
        "description": description,
        "persona": bot.get("persona").and_then(Value::as_str).unwrap_or(""),
        "model": bot_model_label(bot, app_data),
        "model_config": bot.get("model").cloned().unwrap_or(Value::Null),
        "provider": provider,
        "fallback": fallback,
        "tools": tools,
        "capabilities": tools,
        "workspace": bot.get("workspace").cloned().unwrap_or(Value::Null),
        "schedule": bot.get("schedule").cloned().unwrap_or_else(|| json!({ "kind": "manual" })),
        "paused": summary.get("paused").cloned().unwrap_or(json!(false)),
        "paused_since": bot.get("paused_since").cloned().unwrap_or(Value::Null),
        "daily_cap_usd": meta.daily_cap_usd,
        "per_run_cap_usd": meta.per_run_cap_usd,
        "memory": memory,
        "standing_rules": rules,
    })
}

fn recent_chats_json(chats: &[Value]) -> Vec<Value> {
    chats
        .iter()
        .map(|chat| {
            json!({
                "id": chat.get("id").cloned().unwrap_or(Value::Null),
                "title": chat.get("title").cloned().unwrap_or(Value::Null),
                "preview": chat.get("detail").or_else(|| chat.get("summary")).cloned().unwrap_or(Value::Null),
                "updated_label": chat.get("updated").cloned().unwrap_or(Value::Null),
            })
        })
        .collect()
}

fn memory_summary(memory: Value) -> Value {
    let preview = memory
        .get("preview_lines")
        .and_then(Value::as_array)
        .map(|lines| {
            lines
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default();
    let count = memory
        .get("line_count")
        .cloned()
        .unwrap_or_else(|| json!(0));
    json!({
        "preview": preview,
        "entry_count": count,
        "exists": memory.get("exists").cloned().unwrap_or(json!(false)),
        "edited": memory.get("edited").cloned().unwrap_or(Value::Null),
        "shared_with": memory.get("shared_with").cloned().unwrap_or_else(|| json!([])),
        "relative": memory.get("relative").cloned().unwrap_or(Value::Null),
        "full_path": memory.get("full_path").cloned().unwrap_or(Value::Null),
    })
}

fn standing_rules_for(client: Option<&DaemonClient>, bot_id: &str) -> Vec<Value> {
    let Some(client) = client else {
        return Vec::new();
    };
    let Ok(Value::Array(rules)) = client.get_cached("/v1/standing-rules", TIMEOUT) else {
        return Vec::new();
    };
    let _ = bot_id;
    rules.into_iter().map(real_rules::enrich_rule).collect()
}
