use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::channel::DaemonClient;
use crate::{real_bots, real_chats, setup};

const TIMEOUT: Duration = Duration::from_secs(3);

#[path = "real_feed_instructions.rs"]
mod instructions;
pub use instructions::{get_instructions, restore_version, save_instructions};

#[cfg(test)]
use crate::daemon_mock as mock;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct FeedState {
    pub muted_sources: Vec<String>,
    pub dismissed_ids: Vec<String>,
}

pub fn state_path(app_data: &Path) -> PathBuf {
    app_data.join("desktop").join("feed-state.json")
}

pub fn load_state(app_data: &Path) -> FeedState {
    fs::read_to_string(state_path(app_data))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

pub fn save_state(app_data: &Path, state: &FeedState) -> Result<(), String> {
    let text = serde_json::to_string_pretty(state)
        .map_err(|error| format!("cannot encode feed state: {error}"))?;
    setup::write_atomic(&state_path(app_data), &(text + "\n"))
}

pub fn feed_view(client: Option<&DaemonClient>, app_data: &Path) -> Value {
    let doc = get_instructions(client, app_data);
    let (first_run, instructions_raw, versions, instructions_error, import_error) = match &doc {
        Ok(doc) => (
            doc["exists"] != json!(true) && doc["import_error"].is_null(),
            doc["content"].as_str().unwrap_or("").to_string(),
            doc["versions"].clone(),
            Value::Null,
            doc["import_error"].clone(),
        ),
        Err(message) => (false, String::new(), json!([]), json!(message), Value::Null),
    };
    let state = load_state(app_data);
    let bots = real_bots::raw_bots(client, app_data);
    let mut cards = Vec::new();
    collect_brief_cards(client, &state, &mut cards);
    let (runs, runs_error) = match real_chats::try_fetch_runs(client) {
        Ok(runs) => (runs, Value::Null),
        Err(error) => (Vec::new(), json!(error)),
    };
    collect_run_cards(&runs, &bots, &state, &mut cards);
    collect_routine_cards(client, &state, &mut cards);
    let interests = extract_interests(&instructions_raw);
    let summary_line = interests
        .first()
        .cloned()
        .unwrap_or_else(|| "Tell Hutch what to watch for and summarise".to_string());
    let prefs = crate::preferences::load_preferences(app_data).unwrap_or_default();
    json!({
        "first_run": first_run,
        "instructions": summary_line,
        "instructions_markdown": instructions_raw,
        "interests": interests,
        "looked_at": last_look_label(client),
        "next_look": prefs.brief.weekday_time,
        "cost_today": today_cost_label(client),
        "cards": cards,
        "muted_sources": state.muted_sources,
        "versions": versions,
        "instructions_error": instructions_error,
        "instructions_import_error": import_error,
        "runs_error": runs_error,
    })
}

fn collect_brief_cards(client: Option<&DaemonClient>, state: &FeedState, cards: &mut Vec<Value>) {
    let Some(client) = client else {
        return;
    };
    let Ok(brief) = client.get_cached("/v1/brief", TIMEOUT) else {
        return;
    };
    for section in ["priorities", "overnight_changes"] {
        for line in brief
            .get(section)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let id = line
                .get("line_id")
                .and_then(Value::as_str)
                .unwrap_or("item");
            if state.dismissed_ids.iter().any(|d| d == id) {
                continue;
            }
            let text = line.get("text").and_then(Value::as_str).unwrap_or("");
            let source_label = line
                .pointer("/source/path")
                .or_else(|| line.pointer("/source/kind"))
                .and_then(Value::as_str)
                .unwrap_or("Brief");
            if state.muted_sources.iter().any(|m| m == source_label) {
                continue;
            }
            cards.push(json!({
                "id": format!("brief-{id}"),
                "type": "facts",
                "kind": if section == "priorities" { "PRIORITY" } else { "FOUND FOR YOU" },
                "title": text,
                "body": format!("From the morning brief ({})", section.replace('_', " ")),
                "source": source_label,
                "why": format!("Included in the morning brief under {}.", section.replace('_', " ")),
                "plan_steps": [
                    format!("Review source {source_label}"),
                    "Open a job chat to investigate or act",
                ],
                "estimate": "Typical short run ($0.01 – $0.05)",
                "actions": [
                    { "label": "Discuss", "action": "discuss", "prompt": text },
                    { "label": "Let's do it", "action": "start", "prompt": text },
                ],
            }));
        }
    }
}

fn collect_run_cards(runs: &[Value], bots: &[Value], state: &FeedState, cards: &mut Vec<Value>) {
    for run in runs.iter().take(12) {
        if real_chats::is_private_run(run) {
            continue;
        }
        let run_state = run.get("state").and_then(Value::as_str).unwrap_or("");
        if !matches!(run_state, "running" | "starting" | "waiting_approval") {
            continue;
        }
        let id = run.get("id").and_then(Value::as_str).unwrap_or("");
        if state.dismissed_ids.iter().any(|d| d == id) {
            continue;
        }
        let bot_id = run
            .get("bot_id")
            .and_then(Value::as_str)
            .unwrap_or("default");
        let bot_name = bots
            .iter()
            .find(|b| b.get("id").and_then(Value::as_str) == Some(bot_id))
            .and_then(|b| b.get("name").and_then(Value::as_str))
            .unwrap_or(bot_id);
        let prompt = run
            .get("prompt")
            .and_then(Value::as_str)
            .unwrap_or("Active run");
        cards.push(json!({
            "id": format!("run-{id}"),
            "type": if run_state == "waiting_approval" { "waiting" } else { "working" },
            "kind": if run_state == "waiting_approval" { format!("NEEDS YOU · {bot_name}") } else { format!("WORKING · {bot_name}") },
            "title": real_chats::truncate(prompt, 72),
            "body": format!("{bot_name} is {}.", run_state.replace('_', " ")),
            "source": format!("Run {id}"),
            "why": "Active work in your workspace.",
            "actions": [
                { "label": "Open chat", "href": format!("#/chat/{id}") },
            ],
        }));
    }
}

/// Routine notifications and failure alerts delivered to the Feed. The text
/// is scrubbed by the daemon before it is recorded.
fn collect_routine_cards(client: Option<&DaemonClient>, state: &FeedState, cards: &mut Vec<Value>) {
    let Some(client) = client else {
        return;
    };
    let Ok(items) = client.get_cached("/v1/routines/deliveries?target=feed&limit=12", TIMEOUT)
    else {
        return;
    };
    let Some(items) = items.as_array() else {
        return;
    };
    for item in items {
        if let Some(card) = routine_card(item, state) {
            cards.push(card);
        }
    }
}

fn routine_card(item: &Value, state: &FeedState) -> Option<Value> {
    if item.get("status").and_then(Value::as_str) != Some("delivered") {
        return None;
    }
    let text = item
        .get("text")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if text.is_empty() {
        return None;
    }
    let routine_id = item
        .get("routine_id")
        .and_then(Value::as_str)
        .unwrap_or("routine");
    let firing = item.get("firing").and_then(Value::as_str).unwrap_or("");
    let kind = item.get("kind").and_then(Value::as_str).unwrap_or("notify");
    let routine_name = item
        .get("title")
        .and_then(Value::as_str)
        .filter(|name| !name.trim().is_empty())
        .unwrap_or(routine_id);
    let id = format!("routine-{routine_id}-{firing}-{kind}");
    if state.dismissed_ids.iter().any(|dismissed| dismissed == &id) {
        return None;
    }
    let source = format!("Routine {routine_id}");
    if state.muted_sources.iter().any(|muted| muted == &source) {
        return None;
    }
    let href = if firing.is_empty() {
        "#/routines".to_string()
    } else {
        format!("#/routines?run={routine_id}&firing={firing}")
    };
    Some(json!({
        "id": id,
        "type": if kind == "alert" { "waiting" } else { "facts" },
        "kind": if kind == "alert" { format!("NEEDS YOU · {routine_name}") } else { format!("ROUTINE · {routine_name}") },
        "title": real_chats::truncate(text, 72),
        "body": text,
        "source": source,
        "why": format!("Delivered by routine {routine_name}."),
        "actions": [
            { "label": "Open run", "href": href },
        ],
    }))
}

pub fn mute_source(app_data: &Path, source: &str, muted: bool) -> Result<FeedState, String> {
    let mut state = load_state(app_data);
    state.muted_sources.retain(|s| s != source);
    if muted && !source.trim().is_empty() {
        state.muted_sources.push(source.trim().to_string());
    }
    save_state(app_data, &state)?;
    Ok(state)
}

pub fn dismiss_card(app_data: &Path, card_id: &str) -> Result<FeedState, String> {
    let mut state = load_state(app_data);
    if !state.dismissed_ids.iter().any(|id| id == card_id) {
        state.dismissed_ids.push(card_id.to_string());
    }
    save_state(app_data, &state)?;
    Ok(state)
}

/// One interest per instruction line: bullets lose their marker, plain lines
/// count as written, blank lines and `#` headings are structure, not interests.
fn extract_interests(markdown: &str) -> Vec<String> {
    markdown
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| {
            line.strip_prefix("- ")
                .or_else(|| line.strip_prefix("* "))
                .unwrap_or(line)
                .trim()
        })
        .filter(|line| line.chars().any(char::is_alphanumeric))
        .map(str::to_string)
        .collect()
}

/// A look time, or `Not run yet` when no brief was ever prepared. Never a
/// status word: "Looked at Ready" is not a time.
fn look_label(prepared_at: Option<&str>) -> String {
    prepared_at
        .map(real_chats::short_time)
        .filter(|label| !label.is_empty())
        .unwrap_or_else(|| "Not run yet".to_string())
}

fn last_look_label(client: Option<&DaemonClient>) -> String {
    let prepared = client
        .and_then(|client| client.get_cached("/v1/brief", TIMEOUT).ok())
        .and_then(|brief| {
            brief
                .get("prepared_at")
                .and_then(Value::as_str)
                .map(str::to_string)
        });
    look_label(prepared.as_deref())
}

fn today_cost_label(client: Option<&DaemonClient>) -> String {
    let Some(client) = client else {
        return "Engine stopped".to_string();
    };
    let Ok(view) = client.get_cached("/v1/spend", TIMEOUT) else {
        return "Unknown".to_string();
    };
    let today = real_chats::format_utc_date(real_chats::now_secs() / 86_400);
    let Some(day) = view.get("days").and_then(Value::as_array).and_then(|days| {
        days.iter()
            .find(|group| group.get("scope_id").and_then(Value::as_str) == Some(today.as_str()))
    }) else {
        return "$0.00".to_string();
    };
    let known = day.get("pricing_available").and_then(Value::as_bool) == Some(true);
    let amount = day.get("spent_usd").and_then(Value::as_f64);
    if known && let Some(amount) = amount {
        return if amount >= 0.01 {
            format!("${amount:.2}")
        } else {
            format!("${amount:.4}")
        };
    }
    format!(
        "Unknown ({} unpriced)",
        day.get("unpriced_records")
            .and_then(Value::as_u64)
            .unwrap_or(0)
    )
}

#[cfg(test)]
#[path = "real_feed_tests.rs"]
mod tests;
