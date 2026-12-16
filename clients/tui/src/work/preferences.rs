use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

pub fn preferences_path(app_data: &Path) -> PathBuf {
    app_data.join("desktop").join("tui-preferences.json")
}

pub fn load_theme(app_data: &Path) -> Result<Option<String>, String> {
    if app_data.as_os_str().is_empty() {
        return Ok(None);
    }
    let path = preferences_path(app_data);
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("read {}: {error}", path.display())),
    };
    let value: Value =
        serde_json::from_str(&text).map_err(|error| format!("read {}: {error}", path.display()))?;
    let theme = value
        .get("theme")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_string);
    Ok(theme)
}

pub fn save_theme(app_data: &Path, name: &str) -> Result<(), String> {
    if app_data.as_os_str().is_empty() {
        return Ok(());
    }
    let path = preferences_path(app_data);
    let mut document = existing_document(&path)?;
    document.insert("theme".to_string(), Value::String(name.to_string()));
    let text = serde_json::to_string_pretty(&Value::Object(document))
        .map_err(|error| format!("encode TUI preferences: {error}"))?;
    let parent = path
        .parent()
        .ok_or_else(|| format!("{} has no parent directory", path.display()))?;
    fs::create_dir_all(parent).map_err(|error| format!("create {}: {error}", parent.display()))?;
    let temporary = path.with_extension(format!("tmp-{}", std::process::id()));
    fs::write(&temporary, format!("{text}\n"))
        .map_err(|error| format!("write {}: {error}", temporary.display()))?;
    fs::rename(&temporary, &path).map_err(|error| format!("replace {}: {error}", path.display()))
}

fn existing_document(path: &Path) -> Result<Map<String, Value>, String> {
    match fs::read_to_string(path) {
        Ok(text) => match serde_json::from_str::<Value>(&text) {
            Ok(Value::Object(map)) => Ok(map),
            Ok(_) => Err(format!(
                "read {}: preferences must be a JSON object",
                path.display()
            )),
            Err(error) => Err(format!("read {}: {error}", path.display())),
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Map::new()),
        Err(error) => Err(format!("read {}: {error}", path.display())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_choice_round_trips_in_the_tui_preferences_file() {
        let base = std::env::temp_dir().join(format!("hutch-tui-prefs-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        assert_eq!(load_theme(&base), Ok(None));
        save_theme(&base, "Dracula").expect("save");
        assert_eq!(load_theme(&base), Ok(Some("Dracula".to_string())));
        assert_eq!(
            preferences_path(&base),
            base.join("desktop").join("tui-preferences.json")
        );
        save_theme(&base, "Hutch Light").expect("save");
        assert_eq!(load_theme(&base), Ok(Some("Hutch Light".to_string())));
        fs::write(preferences_path(&base), "not json").expect("write");
        assert!(load_theme(&base).is_err());
        assert!(save_theme(&base, "Nord").is_err());
        let _ = fs::remove_dir_all(&base);
    }
}
