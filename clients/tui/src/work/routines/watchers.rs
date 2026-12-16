use std::fs;
use std::path::Path;

use serde_json::Value;

use crate::work::routines::store::str_at;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WatchSourceView {
    pub id: String,
    pub kind: String,
    pub path: String,
    pub bot_id: String,
    pub poll_seconds: u64,
    pub wake_bar: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WatchersView {
    pub present: bool,
    pub poll_seconds: u64,
    pub wake_bar: u64,
    pub sources: Vec<WatchSourceView>,
    pub error: Option<String>,
}

impl Default for WatchersView {
    fn default() -> Self {
        Self {
            present: false,
            poll_seconds: 60,
            wake_bar: 1,
            sources: Vec::new(),
            error: None,
        }
    }
}

pub fn load_watchers(app_data: &Path) -> WatchersView {
    if app_data.as_os_str().is_empty() {
        return WatchersView::default();
    }
    let path = app_data.join("watchers").join("config.json");
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return WatchersView::default();
        }
        Err(error) => {
            return WatchersView {
                error: Some(format!("cannot read {}: {error}", path.display())),
                ..WatchersView::default()
            };
        }
    };
    match parse_watchers(&text) {
        Ok(mut view) => {
            view.present = true;
            view
        }
        Err(error) => WatchersView {
            present: true,
            error: Some(format!("invalid {}: {error}", path.display())),
            ..WatchersView::default()
        },
    }
}

pub fn parse_watchers(text: &str) -> Result<WatchersView, String> {
    let value: Value =
        serde_json::from_str(text).map_err(|error| format!("JSON error: {error}"))?;
    let object = value
        .as_object()
        .ok_or_else(|| "watchers config must be an object".to_string())?;
    for (key, _) in object {
        if !matches!(
            key.as_str(),
            "schema_version" | "poll_seconds" | "wake_bar" | "sources"
        ) {
            return Err(format!("unknown field {key}"));
        }
    }
    let poll_seconds = optional_positive(value.get("poll_seconds"), 60, "poll_seconds")?;
    let wake_bar = parse_wake_bar(value.get("wake_bar"), 1)?;
    let items = value
        .get("sources")
        .and_then(Value::as_array)
        .ok_or_else(|| "sources must be an array".to_string())?;
    let mut sources = Vec::new();
    for item in items {
        sources.push(parse_source(item, poll_seconds, wake_bar)?);
    }
    Ok(WatchersView {
        present: true,
        poll_seconds,
        wake_bar,
        sources,
        error: None,
    })
}

fn parse_wake_bar(value: Option<&Value>, default: u64) -> Result<u64, String> {
    let Some(value) = value else {
        return Ok(default);
    };
    if value.is_null() {
        return Ok(default);
    }
    let object = value
        .as_object()
        .ok_or_else(|| "wake_bar must be an object".to_string())?;
    for (key, _) in object {
        if key != "min_changed_items" {
            return Err(format!("wake_bar: unknown field {key}"));
        }
    }
    match value.get("min_changed_items") {
        None | Some(Value::Null) => Ok(default),
        Some(item) => item
            .as_u64()
            .filter(|number| *number >= 1)
            .ok_or_else(|| "wake_bar.min_changed_items must be a positive integer".to_string()),
    }
}

fn parse_source(
    item: &Value,
    default_poll: u64,
    default_bar: u64,
) -> Result<WatchSourceView, String> {
    let object = item
        .as_object()
        .ok_or_else(|| "watcher source must be an object".to_string())?;
    for (key, _) in object {
        if !matches!(
            key.as_str(),
            "id" | "kind" | "path" | "bot_id" | "poll_seconds" | "wake_bar"
        ) {
            return Err(format!("watcher source: unknown field {key}"));
        }
    }
    let id = required_text(item, "id")?;
    let kind = required_text(item, "kind")?;
    if !matches!(kind.as_str(), "mail" | "calendar" | "folder") {
        return Err(format!("unknown watcher kind {kind}"));
    }
    Ok(WatchSourceView {
        id,
        kind,
        path: required_text(item, "path")?,
        bot_id: required_text(item, "bot_id")?,
        poll_seconds: optional_positive(item.get("poll_seconds"), default_poll, "poll_seconds")?,
        wake_bar: parse_wake_bar(item.get("wake_bar"), default_bar)?,
    })
}

fn optional_positive(value: Option<&Value>, default: u64, name: &str) -> Result<u64, String> {
    match value {
        None | Some(Value::Null) => Ok(default),
        Some(item) => item
            .as_u64()
            .filter(|number| *number >= 1)
            .ok_or_else(|| format!("{name} must be a positive integer")),
    }
}

fn required_text(value: &Value, key: &str) -> Result<String, String> {
    str_at(value, key)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
        .ok_or_else(|| format!("watcher source: {key} must be a non-empty string"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_watchers_config_and_keeps_invalid_state_honest() {
        let base = std::env::temp_dir().join(format!("hutch-tui-watch-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        assert!(!load_watchers(&base).present);
        let dir = base.join("watchers");
        fs::create_dir_all(&dir).expect("dir");
        fs::write(
            dir.join("config.json"),
            r#"{"schema_version":"1.0.0","poll_seconds":30,"wake_bar":{"min_changed_items":2},"sources":[{"id":"docs","kind":"folder","path":"watched","bot_id":"research"}]}"#,
        )
        .expect("write");
        let view = load_watchers(&base);
        assert!(view.present);
        assert_eq!(view.poll_seconds, 30);
        assert_eq!(view.wake_bar, 2);
        assert_eq!(view.sources.len(), 1);
        assert_eq!(view.sources[0].bot_id, "research");
        fs::write(dir.join("config.json"), "not json").expect("write");
        assert!(load_watchers(&base).error.is_some());
        let _ = fs::remove_dir_all(&base);
    }
}
