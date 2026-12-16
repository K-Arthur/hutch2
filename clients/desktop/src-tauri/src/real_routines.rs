use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::channel::DaemonClient;
use crate::{real_bots, setup};

static ROUTINE_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalRoutine {
    pub id: String,
    pub name: String,
    pub assistant_id: String,
    pub schedule: String,
    pub cron: String,
    pub prompt: String,
    pub enabled: bool,
    #[serde(default)]
    pub trigger_kind: String,
}

pub fn routines_path(app_data: &Path) -> PathBuf {
    app_data.join("desktop").join("routines.json")
}

pub fn load_local_routines(app_data: &Path) -> Vec<LocalRoutine> {
    fs::read_to_string(routines_path(app_data))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

pub fn save_local_routines(app_data: &Path, routines: &[LocalRoutine]) -> Result<(), String> {
    let text = serde_json::to_string_pretty(routines)
        .map_err(|error| format!("cannot encode routines: {error}"))?;
    setup::write_atomic(&routines_path(app_data), &(text + "\n"))
}

pub fn list_routines(client: Option<&DaemonClient>, app_data: &Path) -> Value {
    let bots = real_bots::raw_bots(client, app_data);
    let mut rows = Vec::new();
    for bot in &bots {
        bot_routine_rows(bot, &mut rows);
    }
    for item in load_local_routines(app_data) {
        rows.push(local_routine_row(&item, &bots));
    }
    Value::Array(rows)
}

fn bot_routine_rows(bot: &Value, rows: &mut Vec<Value>) {
    let bot_id = bot.get("id").and_then(Value::as_str).unwrap_or("default");
    let bot_name = bot.get("name").and_then(Value::as_str).unwrap_or(bot_id);
    let resident =
        real_bots::resident_for_face(bot.get("face").and_then(Value::as_str).unwrap_or("capsule"));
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
            .unwrap_or("local");
        rows.push(json!({
            "id": format!("bot-cron-{bot_id}"),
            "source": "bot",
            "name": format!("{bot_name} schedule"),
            "assistant_id": bot_id,
            "assistant_name": bot_name,
            "resident": resident,
            "schedule": format!("{expr} ({tz})"),
            "status": "Active",
            "enabled": true,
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
            "id": format!("bot-trigger-{bot_id}-{idx}"),
            "source": "trigger",
            "name": format!("{bot_name} ({kind} trigger)"),
            "assistant_id": bot_id,
            "assistant_name": bot_name,
            "resident": resident,
            "schedule": format!("When {kind} fires"),
            "status": "Active",
            "enabled": true,
        }));
    }
}

fn local_routine_row(item: &LocalRoutine, bots: &[Value]) -> Value {
    let bot = bots
        .iter()
        .find(|b| b.get("id").and_then(Value::as_str) == Some(item.assistant_id.as_str()));
    let bot_name = bot
        .and_then(|b| b.get("name").and_then(Value::as_str))
        .unwrap_or(&item.assistant_id);
    let resident = bot
        .and_then(|b| b.get("face").and_then(Value::as_str))
        .map(real_bots::resident_for_face)
        .unwrap_or("capsule");
    json!({
        "id": item.id,
        "source": "local",
        "name": item.name,
        "assistant_id": item.assistant_id,
        "assistant_name": bot_name,
        "resident": resident,
        "schedule": item.schedule,
        "cron": item.cron,
        "prompt": item.prompt,
        "status": if item.enabled { "Active" } else { "Paused" },
        "enabled": item.enabled,
    })
}

pub fn create_routine(
    client: Option<&DaemonClient>,
    app_data: &Path,
    payload: &Value,
) -> Result<Value, String> {
    let name = payload
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "Routine name is required.".to_string())?
        .to_string();
    let assistant_id = payload
        .get("assistant_id")
        .and_then(Value::as_str)
        .unwrap_or("default")
        .to_string();
    let cron = payload
        .get("cron")
        .and_then(Value::as_str)
        .unwrap_or("0 9 * * 1-5")
        .trim()
        .to_string();
    if cron.split_whitespace().count() != 5 {
        return Err("Schedule must be a 5-field cron expression (e.g. 0 9 * * 1-5).".to_string());
    }
    let schedule = payload
        .get("schedule")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(&cron)
        .to_string();
    let prompt = payload
        .get("prompt")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let seq = ROUTINE_SEQ.fetch_add(1, Ordering::Relaxed);
    let mut list = load_local_routines(app_data);
    list.push(LocalRoutine {
        id: format!("routine-{ts}-{seq}"),
        name,
        assistant_id,
        schedule,
        cron,
        prompt,
        enabled: true,
        trigger_kind: "cron".to_string(),
    });
    save_local_routines(app_data, &list)?;
    Ok(list_routines(client, app_data))
}

pub fn toggle_routine(
    client: Option<&DaemonClient>,
    app_data: &Path,
    routine_id: &str,
    enabled: bool,
) -> Result<Value, String> {
    let mut list = load_local_routines(app_data);
    let Some(item) = list.iter_mut().find(|r| r.id == routine_id) else {
        return Err("Routine not found.".to_string());
    };
    item.enabled = enabled;
    save_local_routines(app_data, &list)?;
    Ok(list_routines(client, app_data))
}
