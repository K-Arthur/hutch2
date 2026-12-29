//! Installed packages: one small file per package under
//! `<app-data>/bot-packages/`, plus the offered next version while it waits
//! for the person to accept it. The transcript keeps the history
//! (`bot.installed`, `bot.updated`, `bot.removed`); these files only say what
//! is installed now.

use std::path::{Path, PathBuf};

use crate::json::{self, Json};
use crate::supervisor::paths;

use super::PackageError;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installed {
    pub package_id: String,
    pub name: String,
    pub version: String,
    pub publisher_key: String,
    pub digest: String,
    pub agent_ids: Vec<String>,
    pub conversation_id: Option<String>,
    pub installed_at: String,
    pub updated_at: String,
}

fn dir(app_data: &Path) -> PathBuf {
    app_data.join("bot-packages")
}

fn path(app_data: &Path, id: &str) -> PathBuf {
    dir(app_data).join(format!("{id}.json"))
}

fn pending_path(app_data: &Path, id: &str) -> PathBuf {
    dir(app_data).join(format!("{id}.pending.json"))
}

pub fn read(app_data: &Path, id: &str) -> Result<Option<Installed>, PackageError> {
    if crate::bots::config::validate_bot_id(id).is_err() {
        return Ok(None);
    }
    let Some(value) = read_json(&path(app_data, id))? else {
        return Ok(None);
    };
    parse(&value).map(Some).map_err(PackageError::internal)
}

/// Every installed package, by id.
pub fn list(app_data: &Path) -> Result<Vec<Installed>, PackageError> {
    let entries = match std::fs::read_dir(dir(app_data)) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(PackageError::internal(error.to_string())),
    };
    let mut ids: Vec<String> = entries
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter_map(|name| name.strip_suffix(".json").map(str::to_string))
        .filter(|stem| !stem.ends_with(".pending"))
        .collect();
    ids.sort();
    let mut installed = Vec::new();
    for id in ids {
        if let Some(item) = read(app_data, &id)? {
            installed.push(item);
        }
    }
    Ok(installed)
}

pub fn write(app_data: &Path, installed: &Installed) -> Result<(), PackageError> {
    write_json(&path(app_data, &installed.package_id), &to_json(installed))
}

pub fn delete(app_data: &Path, id: &str) -> Result<(), PackageError> {
    for target in [path(app_data, id), pending_path(app_data, id)] {
        match std::fs::remove_file(&target) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(PackageError::internal(error.to_string())),
        }
    }
    Ok(())
}

/// The offered next version, as the signed file it arrived in.
pub fn pending(app_data: &Path, id: &str) -> Result<Option<Json>, PackageError> {
    read_json(&pending_path(app_data, id))
}

pub fn set_pending(app_data: &Path, id: &str, package: &Json) -> Result<(), PackageError> {
    write_json(&pending_path(app_data, id), package)
}

pub fn clear_pending(app_data: &Path, id: &str) -> Result<(), PackageError> {
    match std::fs::remove_file(pending_path(app_data, id)) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(PackageError::internal(error.to_string())),
    }
}

pub fn to_json(installed: &Installed) -> Json {
    Json::object(vec![
        ("package_id", Json::string(&installed.package_id)),
        ("name", Json::string(&installed.name)),
        ("version", Json::string(&installed.version)),
        ("publisher_key", Json::string(&installed.publisher_key)),
        ("digest", Json::string(&installed.digest)),
        (
            "agent_ids",
            Json::Array(installed.agent_ids.iter().map(Json::string).collect()),
        ),
        (
            "conversation_id",
            Json::from(installed.conversation_id.clone()),
        ),
        ("installed_at", Json::string(&installed.installed_at)),
        ("updated_at", Json::string(&installed.updated_at)),
    ])
}

fn parse(value: &Json) -> Result<Installed, String> {
    let text = |key: &str| {
        value
            .get(key)
            .and_then(Json::as_str)
            .map(str::to_string)
            .ok_or_else(|| format!("installed package record has no {key}"))
    };
    let agent_ids = value
        .get("agent_ids")
        .and_then(Json::as_array)
        .ok_or("installed package record has no agent_ids")?
        .iter()
        .map(|item| {
            item.as_str()
                .map(str::to_string)
                .ok_or("agent_ids must be text")
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Installed {
        package_id: text("package_id")?,
        name: text("name")?,
        version: text("version")?,
        publisher_key: text("publisher_key")?,
        digest: text("digest")?,
        agent_ids,
        conversation_id: value
            .get("conversation_id")
            .and_then(Json::as_str)
            .map(str::to_string),
        installed_at: text("installed_at")?,
        updated_at: text("updated_at")?,
    })
}

fn read_json(target: &Path) -> Result<Option<Json>, PackageError> {
    let text = match std::fs::read_to_string(target) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(PackageError::internal(error.to_string())),
    };
    json::parse(&text)
        .map(Some)
        .map_err(|error| PackageError::internal(format!("{}: {error}", target.display())))
}

fn write_json(target: &Path, value: &Json) -> Result<(), PackageError> {
    paths::write_atomic(target, &format!("{value}\n"))
        .map_err(|error| PackageError::internal(format!("{}: {error}", target.display())))
}
