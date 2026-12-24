use std::path::{Path, PathBuf};

use crate::json::{self, Json};
use crate::versions::WATCHER_CONFIG_VERSION;

pub const DEFAULT_POLL_SECONDS: u64 = 60;
pub const DEFAULT_MIN_CHANGED: u64 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceKind {
    Mail,
    Calendar,
    Folder,
}

impl SourceKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Mail => "mail",
            Self::Calendar => "calendar",
            Self::Folder => "folder",
        }
    }

    pub fn parse(value: &str) -> Result<Self, String> {
        match value {
            "mail" => Ok(Self::Mail),
            "calendar" => Ok(Self::Calendar),
            "folder" => Ok(Self::Folder),
            other => Err(format!("unknown watcher kind {other}")),
        }
    }
}

#[derive(Clone, Debug)]
pub struct WatchSource {
    pub id: String,
    pub kind: SourceKind,
    pub path: PathBuf,
    pub bot_id: String,
    pub poll_seconds: u64,
    pub wake_bar: u64,
}

impl WatchSource {
    pub fn config_fingerprint(&self) -> String {
        format!("{}|{}", self.kind.as_str(), self.path.display())
    }
}

#[derive(Clone, Debug)]
pub struct WatcherConfig {
    pub poll_seconds: u64,
    pub wake_bar: u64,
    pub sources: Vec<WatchSource>,
}

pub fn config_path(app_data: &Path) -> PathBuf {
    app_data.join("watchers").join("config.json")
}

pub fn load(app_data: &Path) -> Result<WatcherConfig, String> {
    let path = config_path(app_data);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(WatcherConfig {
                poll_seconds: DEFAULT_POLL_SECONDS,
                wake_bar: DEFAULT_MIN_CHANGED,
                sources: Vec::new(),
            });
        }
        Err(error) => return Err(format!("cannot read {}: {error}", path.display())),
    };
    let value =
        json::parse(&text).map_err(|error| format!("invalid {}: {error}", path.display()))?;
    parse_config(&value, app_data)
}

pub fn parse_config(value: &Json, app_data: &Path) -> Result<WatcherConfig, String> {
    let object = value
        .as_object()
        .ok_or_else(|| "watchers config must be an object".to_string())?;
    reject_unknown(
        object,
        &["schema_version", "poll_seconds", "wake_bar", "sources"],
        "watchers config",
    )?;
    match value.get("schema_version").and_then(Json::as_str) {
        Some(WATCHER_CONFIG_VERSION) => {}
        Some(other) => {
            return Err(format!(
                "watchers config schema_version must be {WATCHER_CONFIG_VERSION}, got {other}"
            ));
        }
        None => return Err("watchers config is missing schema_version".to_string()),
    }
    let poll_seconds = parse_seconds(value.get("poll_seconds"), DEFAULT_POLL_SECONDS)?;
    let wake_bar = parse_bar(value.get("wake_bar"), DEFAULT_MIN_CHANGED)?;
    let items = value
        .get("sources")
        .and_then(Json::as_array)
        .ok_or_else(|| "watchers config: sources must be an array".to_string())?;
    let mut sources = Vec::new();
    for item in items {
        sources.push(parse_source(item, app_data, poll_seconds, wake_bar)?);
    }
    validate_unique_ids(&sources)?;
    Ok(WatcherConfig {
        poll_seconds,
        wake_bar,
        sources,
    })
}

fn parse_source(
    value: &Json,
    app_data: &Path,
    default_poll: u64,
    default_bar: u64,
) -> Result<WatchSource, String> {
    let object = value
        .as_object()
        .ok_or_else(|| "watcher source must be an object".to_string())?;
    reject_unknown(
        object,
        &["id", "kind", "path", "bot_id", "poll_seconds", "wake_bar"],
        "watcher source",
    )?;
    let id = required_text(value, "id", "watcher source")?;
    let kind = SourceKind::parse(&required_text(value, "kind", "watcher source")?)?;
    let raw_path = required_text(value, "path", "watcher source")?;
    let path = PathBuf::from(&raw_path);
    let path = if path.is_absolute() {
        path
    } else {
        app_data.join(path)
    };
    let bot_id = required_text(value, "bot_id", "watcher source")?;
    let poll_seconds = parse_seconds(value.get("poll_seconds"), default_poll)?;
    let wake_bar = parse_bar(value.get("wake_bar"), default_bar)?;
    Ok(WatchSource {
        id,
        kind,
        path,
        bot_id,
        poll_seconds,
        wake_bar,
    })
}

fn parse_seconds(value: Option<&Json>, default: u64) -> Result<u64, String> {
    match value {
        None | Some(Json::Null) => Ok(default),
        Some(Json::Int(number)) if *number >= 1 => Ok(*number as u64),
        Some(_) => Err("poll_seconds must be a positive integer".to_string()),
    }
}

fn parse_bar(value: Option<&Json>, default: u64) -> Result<u64, String> {
    let Some(value) = value else {
        return Ok(default);
    };
    if matches!(value, Json::Null) {
        return Ok(default);
    }
    let object = value
        .as_object()
        .ok_or_else(|| "wake_bar must be an object".to_string())?;
    reject_unknown(object, &["min_changed_items"], "wake_bar")?;
    match value.get("min_changed_items") {
        None | Some(Json::Null) => Ok(default),
        Some(Json::Int(number)) if *number >= 1 => Ok(*number as u64),
        Some(_) => Err("wake_bar.min_changed_items must be a positive integer".to_string()),
    }
}

fn required_text(value: &Json, key: &str, context: &str) -> Result<String, String> {
    value
        .get(key)
        .and_then(Json::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
        .ok_or_else(|| format!("{context}: {key} must be a non-empty string"))
}

fn validate_unique_ids(sources: &[WatchSource]) -> Result<(), String> {
    let mut seen = std::collections::BTreeSet::new();
    for source in sources {
        if !seen.insert(source.id.clone()) {
            return Err(format!("watcher source id {} is listed twice", source.id));
        }
    }
    Ok(())
}

fn reject_unknown(
    object: &[(String, Json)],
    allowed: &[&str],
    context: &str,
) -> Result<(), String> {
    for (key, _) in object {
        if !allowed.contains(&key.as_str()) {
            return Err(format!("{context}: unknown field {key}"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_private_key_is_refused_not_ignored() {
        let value =
            json::parse(r#"{"schema_version":"1.0.0","private":true,"sources":[]}"#).expect("json");
        let error =
            parse_config(&value, Path::new("/tmp")).expect_err("a private key in watcher config");
        assert!(error.contains("unknown field private"), "{error}");
    }
}
