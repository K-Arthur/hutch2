//! Routine files (`<app-data>/routines/*.json`, M1) on the Routines screen,
//! beside the assistants' own schedules. Rows come from `GET /v1/routines`;
//! with Hutch stopped they are read from disk and cannot be changed.
//! An id that is not a plain routine id never reaches a URL.

use std::path::Path;
use std::time::Duration;

use serde_json::{Value, json};

use crate::channel::DaemonClient;
use crate::real_bots::resident_for_face;

pub const ROW_PREFIX: &str = "file:";
const TIMEOUT: Duration = Duration::from_secs(5);
const WEEKDAYS: [&str; 7] = [
    "Sundays",
    "Mondays",
    "Tuesdays",
    "Wednesdays",
    "Thursdays",
    "Fridays",
    "Saturdays",
];

fn text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

fn plain_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-' || ch == '_')
}

/// The routine id behind a row id, when it is one this app will send.
pub(crate) fn routine_id(row_id: &str) -> Result<&str, String> {
    row_id
        .strip_prefix(ROW_PREFIX)
        .filter(|id| plain_id(id))
        .ok_or_else(|| format!("{row_id} is not a routine file this app will change."))
}

/// Adds the routine-file rows and marks whether any row can change: none
/// can while Hutch is stopped.
pub fn add_rows(
    rows: &mut Vec<Value>,
    client: Option<&DaemonClient>,
    app_data: &Path,
    bots: &[Value],
) -> Result<(), String> {
    rows.extend(file_rows(client, app_data, bots)?);
    for row in rows.iter_mut() {
        row["can_change"] = json!(client.is_some());
    }
    Ok(())
}

pub fn file_rows(
    client: Option<&DaemonClient>,
    app_data: &Path,
    bots: &[Value],
) -> Result<Vec<Value>, String> {
    let (files, live) = match client {
        Some(client) => match client.get("/v1/routines", TIMEOUT) {
            Ok(Value::Array(items)) => (items, true),
            Ok(_) => {
                return Err(
                    "The daemon sent the routine list in a shape this app does not understand."
                        .to_string(),
                );
            }
            Err(error) => return Err(format!("The routine list could not be read: {error}")),
        },
        None => (disk_files(app_data), false),
    };
    Ok(files
        .iter()
        .filter(|file| {
            !live
                || (text(file, "source") == Some("routine")
                    && file.get("editable") == Some(&json!(true)))
        })
        .filter(|file| text(file, "id").is_some_and(plain_id))
        .map(|file| row(file, bots, live))
        .collect())
}

/// Routine files as saved, for when Hutch is not running (Figma AJ01).
fn disk_files(app_data: &Path) -> Vec<Value> {
    let Ok(entries) = std::fs::read_dir(app_data.join("routines")) else {
        return Vec::new();
    };
    let mut files: Vec<Value> = entries
        .flatten()
        .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "json"))
        .filter_map(|entry| std::fs::read_to_string(entry.path()).ok())
        .filter_map(|text| serde_json::from_str::<Value>(&text).ok())
        .collect();
    files.sort_by(|a, b| text(a, "id").cmp(&text(b, "id")));
    files
}

fn row(file: &Value, bots: &[Value], live: bool) -> Value {
    let id = text(file, "id").unwrap_or_default();
    let agent = text(file, "agent").unwrap_or_default();
    let bot = bots.iter().find(|bot| text(bot, "id") == Some(agent));
    let assistant_name = bot.and_then(|bot| text(bot, "name")).unwrap_or(agent);
    let resident = resident_for_face(bot.and_then(|bot| text(bot, "face")).unwrap_or("capsule"));
    let enabled = file
        .get("enabled")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let name = text(file, "name")
        .filter(|name| !name.trim().is_empty())
        .unwrap_or(id);
    let schedule = file.get("schedule").cloned().unwrap_or(Value::Null);
    let triggers = file.get("triggers").cloned().unwrap_or(json!([]));
    let steps_count = file
        .get("steps")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    json!({
        "id": format!("{ROW_PREFIX}{id}"),
        "routine_id": id,
        "source": "routine_file",
        "name": name,
        "assistant_id": agent,
        "assistant_name": assistant_name,
        "resident": resident,
        "schedule": schedule_words(&schedule),
        "when": when_words(&schedule, &triggers),
        "timezone": text(&schedule, "timezone"),
        "steps_count": steps_count,
        "next_fire_at": if live && enabled { file.get("next_fire_at").cloned().unwrap_or(Value::Null) } else { Value::Null },
        "last_result": file.get("last_firing").and_then(last_result),
        "last_firing_id": file.pointer("/last_firing/firing").cloned().unwrap_or(Value::Null),
        "waiting_for_you": file.pointer("/last_firing/waiting_for_you").and_then(Value::as_bool) == Some(true),
        "status": if enabled { "Active" } else { "Paused" },
        "enabled": enabled,
        "toggle_scope": "routine",
        "can_change": live,
    })
}

/// The schedule together with its webhook and watcher triggers, in words for
/// the Routines table's When column.
pub fn when_words(schedule: &Value, triggers: &Value) -> String {
    let items: Vec<String> = triggers
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|trigger| match text(trigger, "kind") {
            Some("webhook") => {
                let path = text(trigger, "path").unwrap_or("");
                let path = if path.starts_with('/') {
                    path.to_string()
                } else {
                    format!("/{path}")
                };
                Some(format!("When a webhook calls /hooks{path}"))
            }
            Some("watcher") => Some(format!(
                "When watcher {} sees a change",
                text(trigger, "source_id").unwrap_or("?")
            )),
            _ => None,
        })
        .collect();
    let manual = text(schedule, "kind") == Some("manual");
    let schedule = schedule_words(schedule);
    if items.is_empty() {
        return schedule;
    }
    if manual {
        return items.join(" · ");
    }
    format!("{schedule} · {}", items.join(" · "))
}

/// The schedule in words. Cron forms that are not a daily, weekday or
/// weekly time stay as the expression.
pub fn schedule_words(schedule: &Value) -> String {
    match text(schedule, "kind") {
        Some("cron") => cron_words(text(schedule, "expression").unwrap_or("")),
        Some("every") => every_words(schedule.get("seconds").and_then(Value::as_u64).unwrap_or(0)),
        Some("at") => format!("Once, at {}", text(schedule, "at").unwrap_or("?")),
        Some("manual") => "Only when you run it".to_string(),
        _ => "Unknown schedule".to_string(),
    }
}

fn cron_words(expression: &str) -> String {
    let fields: Vec<&str> = expression.split_whitespace().collect();
    let fallback = format!("Cron {expression}");
    let [minute, hour, "*", "*", weekday] = fields.as_slice() else {
        return fallback;
    };
    let Ok(minute) = minute.parse::<u8>() else {
        return fallback;
    };
    if *hour == "*" {
        return if minute == 0 && *weekday == "*" {
            "Every hour".to_string()
        } else {
            fallback
        };
    }
    let Ok(hour) = hour.parse::<u8>() else {
        return fallback;
    };
    if minute > 59 || hour > 23 {
        return fallback;
    }
    let time = format!("{hour:02}:{minute:02}");
    match *weekday {
        "*" => format!("Every day at {time}"),
        "1-5" => format!("Weekdays at {time}"),
        day => match day.parse::<usize>() {
            Ok(day) if day <= 7 => format!("{} at {time}", WEEKDAYS[day % 7]),
            _ => fallback,
        },
    }
}

fn every_words(seconds: u64) -> String {
    let plural = |count: u64, unit: &str| {
        if count == 1 {
            format!("Every {unit}")
        } else {
            format!("Every {count} {unit}s")
        }
    };
    match seconds {
        0 => "Unknown schedule".to_string(),
        s if s % 86_400 == 0 => plural(s / 86_400, "day"),
        s if s % 3_600 == 0 => plural(s / 3_600, "hour"),
        s if s % 60 == 0 => plural(s / 60, "minute"),
        s => plural(s, "second"),
    }
}

fn result_word(firing: &Value) -> (&'static str, Option<&'static str>, &'static str) {
    let run = text(firing, "run_status").unwrap_or("");
    let completion = text(firing, "completion_status").unwrap_or("");
    let waiting = firing.get("waiting_for_you").and_then(Value::as_bool) == Some(true);
    match (run, completion) {
        (_, "skipped") => ("Skipped", None, "none"),
        _ if waiting => ("Waiting for you", None, "warn"),
        (_, "failed") | ("failed", _) => ("Failed", None, "bad"),
        ("fired", "succeeded") => ("Ran", Some("Succeeded"), "ok"),
        ("fired", "pending") => ("Running", None, "warn"),
        ("fired", _) => ("Ran", Some("Result unknown"), "warn"),
        ("interrupted", _) => ("Interrupted", Some("Result unknown"), "warn"),
        ("skipped", _) => ("Skipped", None, "none"),
        ("retrying", _) => ("Retrying", None, "warn"),
        ("queued", _) => ("Queued", None, "none"),
        _ => ("Starting", None, "none"),
    }
}

fn current_step(firing: &Value) -> Option<String> {
    firing
        .get("steps")
        .and_then(Value::as_array)
        .and_then(|steps| {
            steps.iter().find(|step| {
                matches!(
                    text(step, "status"),
                    Some("running" | "waiting" | "waiting_for_you")
                )
            })
        })
        .and_then(|step| {
            text(step, "label")
                .map(str::to_string)
                .or_else(|| text(step, "kind").map(str::to_string))
        })
}

fn result_detail(firing: &Value, word: &str, attempt: Option<u64>) -> Option<String> {
    let step = current_step(firing);
    match word {
        "Waiting for you" => step.map(|label| format!("approval parked · {label}")),
        "Running" => step,
        "Skipped" => match text(firing, "skip_reason") {
            Some("condition_not_met") => Some("condition not met".to_string()),
            Some(reason) => Some(format!("skipped: {reason}")),
            None => None,
        },
        "Retrying" => Some(format!("attempt {}", attempt.unwrap_or(1))),
        _ if attempt.unwrap_or(1) > 1 => attempt.map(|number| format!("attempt {number}")),
        _ => None,
    }
}

/// What the last firing did and what came of it (Figma AI01, Last result).
pub fn last_result(firing: &Value) -> Option<Value> {
    if !firing.is_object() {
        return None;
    }
    let (word, result, tone) = result_word(firing);
    let attempt = firing
        .get("attempts")
        .and_then(Value::as_array)
        .and_then(|attempts| attempts.last())
        .and_then(|attempt| attempt.get("attempt"))
        .and_then(Value::as_u64);
    let detail = result_detail(firing, word, attempt);
    Some(json!({
        "run": word,
        "result": result,
        "tone": tone,
        "at": text(firing, "scheduled_for"),
        "manual": firing.get("manual").and_then(Value::as_bool).unwrap_or(false),
        "retry_at": text(firing, "retry_at").filter(|_| word == "Retrying"),
        "detail": detail,
    }))
}

/// Turns a routine file on or off. `None` when the row is not a routine
/// file, so the caller handles it as an assistant row.
pub fn toggle_file(
    client: &DaemonClient,
    row_id: &str,
    enabled: bool,
) -> Result<Option<Value>, String> {
    if !row_id.starts_with(ROW_PREFIX) {
        return Ok(None);
    }
    let id = routine_id(row_id)?;
    client
        .request(
            "PATCH",
            &format!("/v1/routines/{id}"),
            Some(&json!({ "enabled": enabled })),
            TIMEOUT,
        )
        .map(Some)
}

/// Starts one run of a routine file now (`POST /v1/routines/{id}/run`) and
/// answers with the list as it stands after.
pub fn run_routine(
    client: Option<&DaemonClient>,
    app_data: &Path,
    row_id: &str,
) -> Result<Value, String> {
    let client = client.ok_or_else(|| {
        "The Hutch engine is stopped. Start the engine to run a routine.".to_string()
    })?;
    run_file(client, row_id)?;
    crate::real_routines::refreshed(client, app_data, "The routine was started")
}

pub fn run_file(client: &DaemonClient, row_id: &str) -> Result<Value, String> {
    let id = routine_id(row_id)?;
    client.post(&format!("/v1/routines/{id}/run"), Some(&json!({})), TIMEOUT)
}

#[cfg(test)]
#[path = "real_routine_files_tests.rs"]
mod tests;
