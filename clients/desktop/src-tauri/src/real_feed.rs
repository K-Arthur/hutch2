use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::channel::DaemonClient;
use crate::{real_bots, real_chats, setup};

const TIMEOUT: Duration = Duration::from_secs(3);

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct FeedState {
    pub muted_sources: Vec<String>,
    pub dismissed_ids: Vec<String>,
}

pub fn instructions_path(app_data: &Path) -> PathBuf {
    app_data.join("desktop").join("feed-instructions.md")
}

pub fn versions_dir(app_data: &Path) -> PathBuf {
    app_data.join("desktop").join("feed-versions")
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
    let inst_path = instructions_path(app_data);
    let instructions_text = fs::read_to_string(&inst_path).ok();
    let first_run = instructions_text.is_none();
    let instructions_raw = instructions_text.unwrap_or_default();
    let state = load_state(app_data);
    let bots = real_bots::raw_bots(client, app_data);
    let mut cards = Vec::new();
    collect_brief_cards(client, &state, &mut cards);
    collect_run_cards(client, &bots, &state, &mut cards);
    let interests = extract_bullets(&instructions_raw);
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
        "versions": list_versions(app_data),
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

fn collect_run_cards(
    client: Option<&DaemonClient>,
    bots: &[Value],
    state: &FeedState,
    cards: &mut Vec<Value>,
) {
    for run in real_chats::fetch_runs(client).into_iter().take(12) {
        if real_chats::is_private_run(&run) {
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

pub fn get_instructions(app_data: &Path) -> Value {
    let content = fs::read_to_string(instructions_path(app_data)).unwrap_or_default();
    json!({
        "content": content,
        "exists": instructions_path(app_data).exists(),
        "versions": list_versions(app_data),
    })
}

pub fn save_instructions(app_data: &Path, content: &str, note: &str) -> Result<Value, String> {
    let normalized = if content.ends_with('\n') || content.is_empty() {
        content.to_string()
    } else {
        format!("{content}\n")
    };
    if let Ok(prev) = fs::read_to_string(instructions_path(app_data))
        && prev != normalized
    {
        write_version_snapshot(app_data, &prev, note)?;
    } else if !instructions_path(app_data).exists() && !normalized.is_empty() {
        write_version_snapshot(app_data, &normalized, "Initial instructions")?;
    }
    setup::write_atomic(&instructions_path(app_data), &normalized)?;
    Ok(get_instructions(app_data))
}

pub fn restore_version(app_data: &Path, version_id: &str) -> Result<Value, String> {
    if !version_id
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err("invalid version id".to_string());
    }
    let path = versions_dir(app_data).join(format!("{version_id}.json"));
    let text = fs::read_to_string(&path)
        .map_err(|error| format!("version {version_id} not found: {error}"))?;
    let val: Value =
        serde_json::from_str(&text).map_err(|error| format!("invalid version record: {error}"))?;
    let content = val
        .get("content")
        .and_then(Value::as_str)
        .ok_or_else(|| "version has no content".to_string())?;
    save_instructions(app_data, content, &format!("Restored {version_id}"))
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

fn write_version_snapshot(app_data: &Path, content: &str, note: &str) -> Result<(), String> {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let id = format!("v-{ts}");
    let label = if note.trim().is_empty() {
        "Saved edit"
    } else {
        note.trim()
    };
    let doc = json!({
        "id": id,
        "label": label,
        "saved_at": ts,
        "content": content,
    });
    let encoded = serde_json::to_string_pretty(&doc)
        .map_err(|error| format!("cannot encode version: {error}"))?;
    setup::write_atomic(
        &versions_dir(app_data).join(format!("{id}.json")),
        &(encoded + "\n"),
    )
}

fn list_versions(app_data: &Path) -> Vec<Value> {
    let Ok(entries) = fs::read_dir(versions_dir(app_data)) else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("json"))
        .collect();
    paths.sort();
    paths.reverse();
    paths
        .into_iter()
        .take(10)
        .filter_map(|p| {
            let text = fs::read_to_string(&p).ok()?;
            let val: Value = serde_json::from_str(&text).ok()?;
            Some(json!({
                "id": val.get("id").cloned().unwrap_or(Value::Null),
                "label": val.get("label").cloned().unwrap_or(Value::Null),
                "saved_at": val.get("saved_at").cloned().unwrap_or(Value::Null),
            }))
        })
        .collect()
}

fn extract_bullets(markdown: &str) -> Vec<String> {
    markdown
        .lines()
        .map(str::trim)
        .filter_map(|line| {
            line.strip_prefix("- ")
                .or_else(|| line.strip_prefix("* "))
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        })
        .collect()
}

fn last_look_label(client: Option<&DaemonClient>) -> String {
    let Some(client) = client else {
        return "Not run yet".to_string();
    };
    client
        .get_cached("/v1/brief", TIMEOUT)
        .ok()
        .and_then(|b| {
            b.get("prepared_at")
                .and_then(Value::as_str)
                .map(real_chats::short_time)
        })
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Ready".to_string())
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
mod tests {
    use super::*;

    #[test]
    fn instructions_save_versions_and_restore() {
        let dir = std::env::temp_dir().join(format!("hutch-feed-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        assert_eq!(feed_view(None, &dir)["first_run"], true);
        save_instructions(&dir, "## What to find\n- Rust jobs\n", "First").expect("save 1");
        std::thread::sleep(Duration::from_millis(20));
        let second = save_instructions(&dir, "## What to find\n- Local-first jobs\n", "Second")
            .expect("save 2");
        assert!(!second["versions"].as_array().unwrap().is_empty());
        assert_eq!(feed_view(None, &dir)["first_run"], false);
        let _ = fs::remove_dir_all(&dir);
    }
}
