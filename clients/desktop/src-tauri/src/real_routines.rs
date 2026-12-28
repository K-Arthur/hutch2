use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use crate::channel::DaemonClient;
use crate::real_bots::{resident_for_face, try_raw_bots};
use crate::setup;

static ROUTINE_SEQ: AtomicU64 = AtomicU64::new(1);

fn meta_path(app_data: &Path) -> PathBuf {
    app_data.join("desktop").join("routine-meta.json")
}

fn load_meta(app_data: &Path) -> BTreeMap<String, Value> {
    fs::read_to_string(meta_path(app_data))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn save_meta(app_data: &Path, meta: &BTreeMap<String, Value>) -> Result<(), String> {
    let text = serde_json::to_string_pretty(meta)
        .map_err(|error| format!("cannot encode routine metadata: {error}"))?;
    setup::write_atomic(&meta_path(app_data), &(text + "\n"))
}

fn is_routine_bot(bot: &Value) -> bool {
    bot.get("id")
        .and_then(Value::as_str)
        .is_some_and(|id| id.starts_with("routine-"))
}

fn is_paused(bot: &Value) -> bool {
    bot.get("paused").and_then(Value::as_bool).unwrap_or(false)
}

fn bot_name<'a>(bot: &'a Value, fallback: &'a str) -> &'a str {
    bot.get("name").and_then(Value::as_str).unwrap_or(fallback)
}

fn bot_id<'a>(bot: &'a Value, fallback: &'a str) -> &'a str {
    bot.get("id").and_then(Value::as_str).unwrap_or(fallback)
}

pub fn list_routines(client: Option<&DaemonClient>, app_data: &Path) -> Result<Value, String> {
    let bots = try_raw_bots(client, app_data)?;
    let meta = load_meta(app_data);
    let mut rows = Vec::new();
    for bot in &bots {
        if is_routine_bot(bot) {
            routine_row(bot, &meta, &bots, &mut rows);
        } else {
            bot_routine_rows(bot, &mut rows);
        }
    }
    crate::real_routine_files::add_rows(&mut rows, client, app_data, &bots)?;
    Ok(Value::Array(rows))
}

fn routine_row(bot: &Value, meta: &BTreeMap<String, Value>, bots: &[Value], rows: &mut Vec<Value>) {
    let id = bot_id(bot, "routine");
    let entry = meta.get(id).cloned().unwrap_or_else(|| json!({}));
    let assistant_id = entry
        .get("assistant_id")
        .and_then(Value::as_str)
        .unwrap_or("default");
    let assistant = bots.iter().find(|b| bot_id(b, "") == assistant_id);
    let assistant_name = assistant
        .map(|b| bot_name(b, assistant_id))
        .unwrap_or("Hutch");
    let resident = assistant
        .and_then(|b| b.get("face").and_then(Value::as_str))
        .map(resident_for_face)
        .unwrap_or("capsule");
    let schedule = bot.get("schedule").cloned().unwrap_or_else(|| json!({}));
    let enabled = schedule.get("kind").and_then(Value::as_str) == Some("cron") && !is_paused(bot);
    let expression = schedule
        .get("expression")
        .and_then(Value::as_str)
        .unwrap_or("");
    let timezone = schedule
        .get("timezone")
        .and_then(Value::as_str)
        .or_else(|| entry.get("timezone").and_then(Value::as_str))
        .unwrap_or("UTC");
    let label = entry
        .get("schedule")
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| format!("{expression} ({timezone})"));
    rows.push(json!({
        "id": id,
        "source": "routine",
        "name": bot_name(bot, "Routine"),
        "assistant_id": assistant_id,
        "assistant_name": assistant_name,
        "resident": resident,
        "schedule": label,
        "cron": expression,
        "timezone": timezone,
        "prompt": bot.get("job_description").and_then(Value::as_str).unwrap_or(""),
        "status": if enabled { "Active" } else { "Paused" },
        "enabled": enabled,
        "toggle_scope": "routine",
    }));
}

fn bot_routine_rows(bot: &Value, rows: &mut Vec<Value>) {
    let id = bot_id(bot, "default");
    let name = bot_name(bot, id);
    let resident = resident_for_face(bot.get("face").and_then(Value::as_str).unwrap_or("capsule"));
    let paused = is_paused(bot);
    let (status, enabled) = if paused {
        ("Paused", false)
    } else {
        ("Active", true)
    };
    if let Some(schedule) = bot.get("schedule")
        && schedule.get("kind").and_then(Value::as_str) == Some("cron")
    {
        let expr = schedule
            .get("expression")
            .and_then(Value::as_str)
            .unwrap_or("");
        let tz = schedule
            .get("timezone")
            .and_then(Value::as_str)
            .unwrap_or("UTC");
        rows.push(json!({
            "id": format!("bot-cron-{id}"),
            "source": "bot",
            "name": format!("{name} schedule"),
            "assistant_id": id,
            "assistant_name": name,
            "resident": resident,
            "schedule": format!("{expr} ({tz})"),
            "status": status,
            "enabled": enabled,
            "toggle_scope": "assistant",
        }));
    }
    for (idx, trigger) in bot
        .get("triggers")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .enumerate()
    {
        let kind = trigger
            .get("kind")
            .and_then(Value::as_str)
            .unwrap_or("event");
        rows.push(json!({
            "id": format!("bot-trigger-{id}-{idx}"),
            "source": "trigger",
            "name": format!("{name} ({kind} trigger)"),
            "assistant_id": id,
            "assistant_name": name,
            "resident": resident,
            "schedule": format!("When {kind} fires"),
            "status": status,
            "enabled": enabled,
            "toggle_scope": "assistant",
        }));
    }
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

fn required_text(payload: &Value, key: &str) -> String {
    payload
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string()
}

fn assistant_defaults(bot: Option<&Value>, app_data: &Path) -> (String, Vec<Value>, String) {
    let face = bot
        .and_then(|b| b.get("face").and_then(Value::as_str))
        .unwrap_or("hutch")
        .to_string();
    let tools = bot
        .and_then(|b| b.get("tools").and_then(Value::as_array))
        .cloned()
        .unwrap_or_default();
    let workspace = bot
        .and_then(|b| b.get("workspace").and_then(Value::as_str))
        .map(str::to_string)
        .or_else(|| setup::read_workspace(app_data))
        .unwrap_or_else(|| setup::default_workspace().to_string_lossy().to_string());
    (face, tools, workspace)
}

fn routine_bot_body(
    id: &str,
    name: &str,
    prompt: &str,
    cron: &str,
    timezone: &str,
    defaults: &(String, Vec<Value>, String),
) -> Value {
    let (face, tools, workspace) = defaults;
    json!({
        "id": id,
        "name": name,
        "face": face,
        "job_description": prompt,
        "persona": if prompt.is_empty() { name } else { prompt },
        "tools": tools,
        "workspace": workspace,
        "schedule": { "kind": "cron", "expression": cron, "timezone": timezone },
        "triggers": [],
        "memory": { "shared_with": [] },
    })
}

struct RoutineFields {
    name: String,
    cron: String,
    timezone: String,
    assistant_id: String,
    prompt: String,
    label: String,
}

fn text_or(payload: &Value, key: &str, fallback: &str) -> String {
    let value = required_text(payload, key);
    if value.is_empty() {
        fallback.to_string()
    } else {
        value
    }
}

fn parse_routine_fields(payload: &Value) -> Result<RoutineFields, String> {
    let name = required_text(payload, "name");
    if name.is_empty() {
        return Err("Routine name is required.".to_string());
    }
    let cron = required_text(payload, "cron");
    if cron.split_whitespace().count() != 5 {
        return Err("Schedule must be a 5-field cron expression (e.g. 0 9 * * 1-5).".to_string());
    }
    let timezone = text_or(payload, "timezone", "UTC");
    let assistant_id = text_or(payload, "assistant_id", "default");
    let prompt = required_text(payload, "prompt");
    let default_label = format!("{cron} ({timezone})");
    let label = text_or(payload, "schedule", &default_label);
    Ok(RoutineFields {
        name,
        cron,
        timezone,
        assistant_id,
        prompt,
        label,
    })
}

pub fn create_routine(
    client: Option<&DaemonClient>,
    app_data: &Path,
    payload: &Value,
) -> Result<Value, String> {
    let client = client.ok_or_else(|| {
        "The Hutch engine is stopped. Start the engine to create a routine.".to_string()
    })?;
    let fields = parse_routine_fields(payload)?;
    let bots = try_raw_bots(Some(client), app_data)?;
    let assistant = bots
        .iter()
        .find(|bot| bot_id(bot, "") == fields.assistant_id);
    let defaults = assistant_defaults(assistant, app_data);
    let ts = now_secs();
    let seq = ROUTINE_SEQ.fetch_add(1, Ordering::Relaxed);
    let id = format!("routine-{ts}-{seq}");
    let body = routine_bot_body(
        &id,
        &fields.name,
        &fields.prompt,
        &fields.cron,
        &fields.timezone,
        &defaults,
    );
    client.post("/v1/bots", Some(&body), std::time::Duration::from_secs(5))?;
    let mut meta = load_meta(app_data);
    meta.insert(
        id.clone(),
        json!({
            "assistant_id": fields.assistant_id,
            "schedule": fields.label,
            "cron": fields.cron,
            "timezone": fields.timezone,
        }),
    );
    save_meta(app_data, &meta)?;
    refreshed(client, app_data, "The routine was created")
}

/// The assistant a routines row belongs to. A routine is its own assistant;
/// the schedule and trigger rows of an ordinary assistant belong to it, so
/// pausing any of them pauses that assistant's automatic work as a whole.
fn pause_target(row_id: &str) -> Option<&str> {
    if row_id.starts_with("routine-") {
        return Some(row_id);
    }
    if let Some(bot) = row_id.strip_prefix("bot-cron-") {
        return Some(bot).filter(|bot| !bot.is_empty());
    }
    let (bot, index) = row_id.strip_prefix("bot-trigger-")?.rsplit_once('-')?;
    let numbered = !index.is_empty() && index.chars().all(|ch| ch.is_ascii_digit());
    Some(bot).filter(|bot| numbered && !bot.is_empty())
}

/// Routines paused by an older build had their schedule replaced with `manual`
/// and the cron kept in `routine-meta.json`. Resuming one must put it back.
fn restored_schedule(
    client: &DaemonClient,
    app_data: &Path,
    routine_id: &str,
) -> Result<Option<Value>, String> {
    let bots = try_raw_bots(Some(client), app_data)?;
    let bot = bots
        .iter()
        .find(|item| bot_id(item, "") == routine_id)
        .ok_or_else(|| "Routine not found.".to_string())?;
    if bot.pointer("/schedule/kind").and_then(Value::as_str) == Some("cron") {
        return Ok(None);
    }
    let meta = load_meta(app_data);
    let entry = meta.get(routine_id).cloned().unwrap_or_else(|| json!({}));
    let cron = entry
        .get("cron")
        .and_then(Value::as_str)
        .ok_or_else(|| "Routine has no cron expression to resume.".to_string())?;
    let timezone = entry
        .get("timezone")
        .and_then(Value::as_str)
        .unwrap_or("UTC");
    Ok(Some(
        json!({ "kind": "cron", "expression": cron, "timezone": timezone }),
    ))
}

pub fn toggle_routine(
    client: Option<&DaemonClient>,
    app_data: &Path,
    routine_id: &str,
    enabled: bool,
) -> Result<Value, String> {
    let client = client.ok_or_else(|| {
        "The Hutch engine is stopped. Start the engine to change a routine.".to_string()
    })?;
    if crate::real_routine_files::toggle_file(client, routine_id, enabled)?.is_some() {
        return refreshed(client, app_data, "The routine was changed");
    }
    let target = pause_target(routine_id)
        .ok_or_else(|| format!("{routine_id} is not something that can be paused."))?;
    let mut body = json!({ "paused": !enabled });
    if enabled
        && routine_id.starts_with("routine-")
        && let Some(schedule) = restored_schedule(client, app_data, routine_id)?
    {
        body["schedule"] = schedule;
    }
    client.request(
        "PATCH",
        &format!("/v1/bots/{target}"),
        Some(&body),
        std::time::Duration::from_secs(5),
    )?;
    refreshed(client, app_data, "The routine was changed")
}

/// Re-reads the list after a change. The change already happened, so a failed
/// re-read must not be reported as a failed change.
pub(crate) fn refreshed(
    client: &DaemonClient,
    app_data: &Path,
    what: &str,
) -> Result<Value, String> {
    list_routines(Some(client), app_data)
        .map_err(|error| format!("{what}, but the list could not be refreshed: {error}"))
}

#[cfg(test)]
#[path = "real_routines_tests.rs"]
mod tests;
