//! The desktop routine editor's daemon side (Figma AI03): read one routine
//! file, preview its next times, and save it. New routines get an id made
//! from their name and are saved off unless the person turns them on.
//! An edit starts from the file's own fields, so settings the editor does
//! not show (retries, overlap, missed runs, created time) stay as they are.

use std::time::Duration;

use serde_json::{Map, Value, json};

use crate::channel::DaemonClient;

const TIMEOUT: Duration = Duration::from_secs(10);
/// Keys a routine file may carry (daemon `routines/model.rs`); the list's
/// derived fields (`source`, `next_fire_at` …) are never sent back.
const FILE_KEYS: [&str; 16] = [
    "schema_version",
    "id",
    "name",
    "agent",
    "enabled",
    "schedule",
    "triggers",
    "stagger_seconds",
    "steps",
    "delivery",
    "failure_alert",
    "retry",
    "overlap",
    "missed",
    "created_at",
    "updated_at",
];
const EDITABLE_KEYS: [&str; 6] = [
    "triggers",
    "delivery",
    "failure_alert",
    "retry",
    "overlap",
    "missed",
];
const MAX_ID: usize = 60;
const ID_TRIES: u32 = 9;

fn plain_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-' || ch == '_')
}

fn checked(id: &str) -> Result<&str, String> {
    if plain_id(id) {
        Ok(id)
    } else {
        Err(format!("{id:?} is not a routine id this app will send."))
    }
}

/// A routine id from its name: lower-case letters and digits, words joined
/// by `-`.
pub fn id_from_name(name: &str) -> String {
    let mut id = String::new();
    for ch in name.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            id.push(ch.to_ascii_lowercase());
        } else if !id.is_empty() && !id.ends_with('-') {
            id.push('-');
        }
    }
    let mut id: String = id.trim_end_matches('-').chars().take(MAX_ID).collect();
    id = id.trim_end_matches('-').to_string();
    if id.is_empty() {
        "routine".to_string()
    } else {
        id
    }
}

pub fn get(client: &DaemonClient, id: &str) -> Result<Value, String> {
    client.get(&format!("/v1/routines/{}", checked(id)?), TIMEOUT)
}

fn text(form: &Value, key: &str) -> String {
    form.get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string()
}

/// The fields the editor shows, over `base` (the saved file, or nothing).
fn body(form: &Value, base: Option<&Value>, id: &str) -> Value {
    let mut object = Map::new();
    if let Some(base) = base {
        for key in FILE_KEYS {
            if let Some(value) = base.get(key) {
                object.insert(key.to_string(), value.clone());
            }
        }
    }
    object.insert("id".into(), json!(id));
    object.insert("name".into(), json!(text(form, "name")));
    object.insert("agent".into(), json!(text(form, "agent")));
    object.insert("schedule".into(), schedule(form, base));
    object.insert(
        "stagger_seconds".into(),
        json!(
            form.get("stagger_seconds")
                .and_then(Value::as_u64)
                .unwrap_or(0)
        ),
    );
    object.insert("steps".into(), form_steps(form, base));
    for key in EDITABLE_KEYS {
        if let Some(value) = form.get(key) {
            object.insert(key.to_string(), value.clone());
        }
    }
    let turn_on = form.get("turn_on").and_then(Value::as_bool) == Some(true);
    let was_on = base.and_then(|b| b.get("enabled")).and_then(Value::as_bool) == Some(true);
    object.insert("enabled".into(), json!(turn_on || was_on));
    Value::Object(object)
}

/// The editor's steps: a full step list when the form carries one, else the
/// legacy single `instruction`, else the saved file's steps.
fn form_steps(form: &Value, base: Option<&Value>) -> Value {
    if let Some(steps) = form.get("steps").and_then(Value::as_array) {
        return Value::Array(steps.clone());
    }
    if form.get("instruction").is_some() {
        return json!([{"kind": "agent_turn", "instruction": text(form, "instruction")}]);
    }
    base.and_then(|base| base.get("steps"))
        .cloned()
        .unwrap_or_else(|| json!([]))
}

/// The form's schedule. An `every` schedule keeps the saved one's start, so
/// an edit does not move when it fires unless the interval changes.
fn schedule(form: &Value, base: Option<&Value>) -> Value {
    let mut schedule = form
        .get("schedule")
        .cloned()
        .unwrap_or(json!({"kind": "manual"}));
    let saved = base.and_then(|b| b.get("schedule"));
    let same_every = schedule.get("kind") == Some(&json!("every"))
        && saved.and_then(|s| s.get("kind")) == Some(&json!("every"))
        && saved.and_then(|s| s.get("seconds")) == schedule.get("seconds");
    if same_every
        && schedule.get("starts_at").is_none()
        && let Some(start) = saved.and_then(|s| s.get("starts_at"))
    {
        schedule["starts_at"] = start.clone();
    }
    schedule
}

fn existing_id(form: &Value) -> Result<Option<String>, String> {
    match form.get("routine_id").and_then(Value::as_str) {
        Some(id) if !id.is_empty() => Ok(Some(checked(id)?.to_string())),
        _ => Ok(None),
    }
}

/// The next times the form's schedule would fire, from the daemon.
pub fn preview(client: &DaemonClient, form: &Value) -> Result<Value, String> {
    let id = existing_id(form)?.unwrap_or_else(|| id_from_name(&text(form, "name")));
    client.post(
        "/v1/routines/preview",
        Some(&body(form, None, &id)),
        TIMEOUT,
    )
}

/// Saves the form: `PUT` over the saved file for an edit, `POST` for a new
/// routine (its id taken from the name, with a number when taken).
pub fn save(client: &DaemonClient, form: &Value) -> Result<Value, String> {
    if let Some(id) = existing_id(form)? {
        let saved = get(client, &id)?;
        let path = format!("/v1/routines/{id}");
        return client.request("PUT", &path, Some(&body(form, Some(&saved), &id)), TIMEOUT);
    }
    let stem = id_from_name(&text(form, "name"));
    for attempt in 1..=ID_TRIES {
        let id = if attempt == 1 {
            stem.clone()
        } else {
            format!("{stem}-{attempt}")
        };
        match client.request_problem(
            "POST",
            "/v1/routines",
            Some(&body(form, None, &id)),
            TIMEOUT,
        ) {
            Ok(saved) => return Ok(saved),
            Err(problem) if problem.code == "routine_exists" => continue,
            Err(problem) => return Err(problem.text()),
        }
    }
    Err(format!(
        "Routines named like {stem:?} already exist; choose another name."
    ))
}

#[cfg(test)]
#[path = "real_routine_edit_tests.rs"]
mod tests;
