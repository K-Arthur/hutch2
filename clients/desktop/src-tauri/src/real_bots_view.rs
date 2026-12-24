use std::path::Path;
use std::time::Duration;

use serde_json::{Value, json};

use crate::channel::DaemonClient;
use crate::real_bots::{bot_model_label, summary_json, try_raw_bots};
use crate::real_rules;

const TIMEOUT: Duration = Duration::from_secs(3);

pub fn get_assistant_view(
    client: Option<&DaemonClient>,
    app_data: &Path,
    bot_id: &str,
    chats: Vec<Value>,
) -> Result<Value, String> {
    let bots = try_raw_bots(client, app_data)?;
    let bot = bots
        .iter()
        .find(|item| item.get("id").and_then(Value::as_str) == Some(bot_id))
        .cloned()
        .ok_or_else(|| format!("Assistant {bot_id} was not found."))?;
    let prefs = crate::preferences::load_preferences(app_data).unwrap_or_default();
    let summary = summary_json(&bot);
    let rules = standing_rules(client);
    let memory = memory_summary(crate::real_memory::bot_memory_preview(app_data, &bot));
    let fallback = prefs
        .models
        .fallback_model
        .unwrap_or_else(|| "None configured".to_string());
    let caps = global_caps(client);
    let assistant = assistant_json(
        &bot, bot_id, &summary, caps, &fallback, app_data, &memory, rules,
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
        "memory": assistant["memory"],
        "standing_rules": assistant["standing_rules"],
        "standing_rules_error": assistant["standing_rules_error"],
        "chats": chats,
        "recent_chats": recent_chats,
    }))
}

#[allow(clippy::too_many_arguments)]
fn assistant_json(
    bot: &Value,
    bot_id: &str,
    summary: &Value,
    caps: Value,
    fallback: &str,
    app_data: &Path,
    memory: &Value,
    rules: Result<Vec<Value>, String>,
) -> Value {
    let tools = bot.get("tools").cloned().unwrap_or_else(|| json!([]));
    let description = bot
        .get("job_description")
        .and_then(Value::as_str)
        .unwrap_or("");
    let (rules, rules_error) = match rules {
        Ok(rules) => (rules, Value::Null),
        Err(error) => (Vec::new(), json!(error)),
    };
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
        "caps": caps,
        "memory": memory,
        "standing_rules": rules,
        "standing_rules_error": rules_error,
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
        "line_count": count,
        "error": memory.get("error").cloned().unwrap_or(Value::Null),
        "exists": memory.get("exists").cloned().unwrap_or(json!(false)),
        "edited": memory.get("edited").cloned().unwrap_or(Value::Null),
        "shared_with": memory.get("shared_with").cloned().unwrap_or_else(|| json!([])),
        "relative": memory.get("relative").cloned().unwrap_or(Value::Null),
        "full_path": memory.get("full_path").cloned().unwrap_or(Value::Null),
    })
}

/// The spending caps the daemon enforces. They belong to the whole workspace,
/// not to one assistant, so the page says so; if they cannot be read the page
/// says that instead of showing a made-up default.
const UNKNOWN_SHAPE: &str = "The spending caps came back in a shape this app does not understand.";

fn global_caps(client: Option<&DaemonClient>) -> Value {
    let unavailable = |reason: String| {
        json!({
            "scope": "all_assistants",
            "available": false,
            "unavailable_reason": reason,
            "per_run_usd": Value::Null,
            "per_day_usd": Value::Null,
        })
    };
    let Some(client) = client else {
        return unavailable(
            "The Hutch engine is stopped, so the spending caps cannot be read.".to_string(),
        );
    };
    let reply = match client.get_cached("/v1/policy/caps", TIMEOUT) {
        Ok(reply) => reply,
        Err(error) => return unavailable(format!("The spending caps could not be read: {error}")),
    };
    if reply.get("available").and_then(Value::as_bool) == Some(false) {
        let reason = reply
            .get("unavailable_reason")
            .and_then(Value::as_str)
            .unwrap_or("The daemon did not say why.");
        return unavailable(reason.to_string());
    }
    // A cap is a number, or null for "no cap". A missing key means the reply is
    // not the shape this app reads, which must not be shown as "no cap set".
    let Some(caps) = reply.get("caps").and_then(Value::as_object) else {
        return unavailable(UNKNOWN_SHAPE.to_string());
    };
    let cap = |name: &str| {
        caps.get(name)
            .filter(|value| value.is_null() || value.is_number())
    };
    let (Some(per_run), Some(per_day)) = (cap("per_run_usd"), cap("per_day_usd")) else {
        return unavailable(UNKNOWN_SHAPE.to_string());
    };
    json!({
        "scope": "all_assistants",
        "available": true,
        "unavailable_reason": Value::Null,
        "per_run_usd": per_run,
        "per_day_usd": per_day,
    })
}

/// Standing rules are not tied to one assistant (a rule is scoped by app, path,
/// domain, sender or action class), so every assistant page lists the same
/// workspace rules. If they cannot be read the page is told why rather than
/// being shown an empty list that would read as "no rules".
fn standing_rules(client: Option<&DaemonClient>) -> Result<Vec<Value>, String> {
    let client = client.ok_or_else(|| {
        "The Hutch engine is stopped, so standing rules cannot be read.".to_string()
    })?;
    match client.get_cached("/v1/standing-rules", TIMEOUT) {
        Ok(Value::Array(rules)) => Ok(rules.into_iter().map(real_rules::enrich_rule).collect()),
        Ok(_) => Err(
            "The daemon sent standing rules in a shape this app does not understand.".to_string(),
        ),
        Err(error) => Err(format!("Standing rules could not be read: {error}")),
    }
}

#[cfg(test)]
#[path = "real_bots_view_tests.rs"]
mod tests;
