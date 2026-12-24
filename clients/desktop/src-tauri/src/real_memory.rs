use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use crate::platform;
use crate::setup;

pub fn memory_path_for(
    app_data: &Path,
    memory_id: &str,
) -> Result<(PathBuf, String, String), String> {
    if memory_id == "about-you" {
        return Ok((
            app_data.join("memory").join("about-you.md"),
            "About You".to_string(),
            "Shared with every assistant on this computer".to_string(),
        ));
    }
    let bot_id = memory_id.strip_prefix("bot-").unwrap_or(memory_id);
    if !is_valid_id(bot_id) {
        return Err(format!("invalid memory id {memory_id}"));
    }
    Ok((
        app_data
            .join("memory")
            .join("bots")
            .join(format!("{bot_id}.md")),
        format!("{bot_id} memory"),
        format!("Per-assistant memory for {bot_id}"),
    ))
}

fn is_valid_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
}

pub fn get_memory(app_data: &Path, memory_id: &str) -> Result<Value, String> {
    let (path, title, subtitle) = memory_path_for(app_data, memory_id)?;
    let relative = path
        .strip_prefix(app_data)
        .unwrap_or(&path)
        .to_string_lossy()
        .to_string();
    let (exists, content, edited) = read_file_meta(&path)?;
    let lines: Vec<String> = if content.is_empty() {
        Vec::new()
    } else {
        content.lines().map(str::to_string).collect()
    };
    Ok(json!({
        "id": memory_id,
        "title": title,
        "subtitle": subtitle,
        "path": relative,
        "full_path": path.to_string_lossy(),
        "exists": exists,
        "edited": edited,
        "line_count": lines.len(),
        "lines": lines,
        "content": content,
    }))
}

pub fn save_memory(app_data: &Path, memory_id: &str, content: &str) -> Result<Value, String> {
    let (path, _, _) = memory_path_for(app_data, memory_id)?;
    let normalized = if content.ends_with('\n') || content.is_empty() {
        content.to_string()
    } else {
        format!("{content}\n")
    };
    setup::write_atomic(&path, &normalized)?;
    get_memory(app_data, memory_id)
}

pub fn open_memory(app_data: &Path, memory_id: &str) -> Result<Value, String> {
    let (path, _, _) = memory_path_for(app_data, memory_id)?;
    if !path.exists() {
        setup::write_atomic(&path, "")?;
    }
    platform::open_path(&path)?;
    Ok(json!({ "opened": path.to_string_lossy() }))
}

pub fn bot_memory_preview(app_data: &Path, bot: &Value) -> Value {
    let bot_id = bot.get("id").and_then(Value::as_str).unwrap_or("default");
    let path = app_data
        .join("memory")
        .join("bots")
        .join(format!("{bot_id}.md"));
    let (exists, content, edited, error) = match read_file_meta(&path) {
        Ok((exists, content, edited)) => (exists, content, json!(edited), Value::Null),
        Err(error) => (path.exists(), String::new(), Value::Null, json!(error)),
    };
    let lines: Vec<String> = content.lines().take(6).map(str::to_string).collect();
    let total_lines = content.lines().count();
    let shared_with = bot
        .pointer("/memory/shared_with")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    json!({
        "id": format!("bot-{bot_id}"),
        "relative": format!("memory/bots/{bot_id}.md"),
        "full_path": path.to_string_lossy(),
        "exists": exists,
        "edited": edited,
        "line_count": total_lines,
        "preview_lines": lines,
        "shared_with": shared_with,
        "error": error,
    })
}

pub fn list_memory_items(app_data: &Path, bot_ids: &[String]) -> Vec<Value> {
    let mut items = Vec::new();
    if let Ok(about) = get_memory(app_data, "about-you") {
        items.push(about);
    }
    for bot_id in bot_ids {
        if let Ok(item) = get_memory(app_data, &format!("bot-{bot_id}")) {
            items.push(item);
        }
    }
    items
}

fn read_file_meta(path: &Path) -> Result<(bool, String, String), String> {
    let content = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok((false, String::new(), "Not written yet".to_string()));
        }
        Err(error) => return Err(format!("cannot read {}: {error}", path.display())),
    };
    let edited = fs::metadata(path)
        .and_then(|meta| meta.modified())
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|dur| format_age(dur.as_secs()))
        .unwrap_or_else(|| "recently".to_string());
    Ok((true, content, edited))
}

fn format_age(modified_secs: u64) -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|dur| dur.as_secs())
        .unwrap_or(0);
    let diff = now.saturating_sub(modified_secs);
    if diff < 60 {
        "just now".to_string()
    } else if diff < 3600 {
        format!("{} min ago", diff / 60)
    } else if diff < 86400 {
        format!("{} h ago", diff / 3600)
    } else {
        format!("{} d ago", diff / 86400)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_save_and_read_round_trip() {
        let dir = std::env::temp_dir().join(format!("hutch-mem-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let initial = get_memory(&dir, "about-you").expect("empty");
        assert_eq!(initial["exists"], false);
        let saved = save_memory(&dir, "about-you", "# About You\nName: Alice\n").expect("save");
        assert_eq!(saved["exists"], true);
        assert_eq!(saved["line_count"], 2);
        let bot_mem = save_memory(&dir, "bot-default", "- Prefer concise answers").expect("bot");
        assert_eq!(bot_mem["path"], "memory/bots/default.md");
        let _ = fs::remove_dir_all(&dir);
    }
}
