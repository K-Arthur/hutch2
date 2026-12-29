//! Routine files: one JSON file per routine under `<app-data>/routines/`,
//! written atomically, read and validated the same way on every load.

use std::path::{Path, PathBuf};

use crate::json::{self, Json};
use crate::supervisor::paths;
use crate::versions::ROUTINE_CONFIG_VERSION;

use super::model::{self, Overlap, Routine};
use super::schedule_parse;

pub fn routines_dir(app_data: &Path) -> PathBuf {
    app_data.join("routines")
}

fn routine_path(app_data: &Path, id: &str) -> PathBuf {
    routines_dir(app_data).join(format!("{id}.json"))
}

pub fn load(app_data: &Path, id: &str) -> Result<Option<Routine>, String> {
    if crate::bots::config::validate_bot_id(id).is_err() {
        return Ok(None);
    }
    let path = routine_path(app_data, id);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("cannot read {}: {error}", path.display())),
    };
    let value = json::parse(&text)
        .map_err(|error| format!("invalid JSON in {}: {error}", path.display()))?;
    let now = crate::time::now_rfc3339();
    let routine = model::parse(&value, &now)
        .map_err(|error| format!("{}: {} ({})", path.display(), error.message, error.field))?;
    if routine.id != id {
        return Err(format!(
            "routine file {} must be named after routine id {}",
            path.display(),
            routine.id
        ));
    }
    Ok(Some(routine))
}

pub fn list(app_data: &Path) -> Result<Vec<Routine>, String> {
    let directory = routines_dir(app_data);
    let entries = match std::fs::read_dir(&directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("cannot read {}: {error}", directory.display())),
    };
    let mut stems: Vec<String> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().and_then(|value| value.to_str()) == Some("json"))
        .filter_map(|path| {
            path.file_stem()
                .and_then(|stem| stem.to_str())
                .map(str::to_string)
        })
        .collect();
    stems.sort();
    let mut routines = Vec::new();
    for stem in stems {
        if let Some(routine) = load(app_data, &stem)? {
            routines.push(routine);
        }
    }
    Ok(routines)
}

pub fn save(app_data: &Path, routine: &Routine) -> Result<(), String> {
    let directory = routines_dir(app_data);
    std::fs::create_dir_all(&directory)
        .map_err(|error| format!("cannot create {}: {error}", directory.display()))?;
    let path = routine_path(app_data, &routine.id);
    paths::write_atomic(&path, &format!("{}\n", to_json(routine)))
        .map_err(|error| format!("cannot write {}: {error}", path.display()))
}

/// Removes the file; `false` when there was none.
pub fn delete(app_data: &Path, id: &str) -> Result<bool, String> {
    if crate::bots::config::validate_bot_id(id).is_err() {
        return Ok(false);
    }
    let path = routine_path(app_data, id);
    match std::fs::remove_file(&path) {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(format!("cannot remove {}: {error}", path.display())),
    }
}

pub fn to_json(routine: &Routine) -> Json {
    Json::object(vec![
        ("schema_version", Json::string(ROUTINE_CONFIG_VERSION)),
        ("id", Json::string(&routine.id)),
        ("name", Json::string(&routine.name)),
        ("agent", Json::string(&routine.agent)),
        ("enabled", Json::from(routine.enabled)),
        ("schedule", schedule_parse::to_json(&routine.schedule)),
        (
            "triggers",
            super::extras_parse::triggers_to_json(&routine.triggers),
        ),
        ("stagger_seconds", Json::from(routine.stagger_seconds)),
        ("steps", super::steps_parse::steps_to_json(&routine.steps)),
        (
            "delivery",
            super::extras_parse::delivery_to_json(&routine.delivery),
        ),
        (
            "failure_alert",
            super::extras_parse::failure_alert_to_json(&routine.failure_alert),
        ),
        ("retry", retry_json(routine)),
        (
            "overlap",
            Json::string(match routine.overlap {
                Overlap::Skip => "skip",
                Overlap::QueueOne => "queue_one",
            }),
        ),
        ("missed", missed_json(routine)),
        ("created_at", Json::string(&routine.created_at)),
        ("updated_at", Json::string(&routine.updated_at)),
    ])
}

fn retry_json(routine: &Routine) -> Json {
    let backoff = routine
        .retry
        .backoff_seconds
        .iter()
        .map(|seconds| Json::from(*seconds))
        .collect();
    Json::object(vec![
        ("max_attempts", Json::from(routine.retry.max_attempts)),
        ("backoff_seconds", Json::Array(backoff)),
    ])
}

fn missed_json(routine: &Routine) -> Json {
    let policy = match routine.missed.policy {
        model::MissedPolicy::RunLatest => "run_latest",
        model::MissedPolicy::Skip => "skip",
    };
    Json::object(vec![
        ("policy", Json::string(policy)),
        (
            "late_limit_seconds",
            Json::from(routine.missed.late_limit_seconds),
        ),
    ])
}
