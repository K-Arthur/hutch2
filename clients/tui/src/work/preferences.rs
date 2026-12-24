use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

pub fn preferences_path(app_data: &Path) -> PathBuf {
    app_data.join("desktop").join("tui-preferences.json")
}

pub fn load_theme(app_data: &Path) -> Result<Option<String>, String> {
    let value = read_document(app_data)?;
    let theme = value
        .get("theme")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_string);
    Ok(theme)
}

pub fn save_theme(app_data: &Path, name: &str) -> Result<(), String> {
    write_field(app_data, "theme", Value::String(name.to_string()))
}

/// Resolve the shared Desktop `appearance.screen_reader` choice for the TUI.
/// Explicit On/Off always wins; Auto follows HUTCH_SCREEN_READER=1|0 and
/// otherwise falls back to Off without spawning a platform probe.
pub fn resolve_screen_reader_mode(choice: &str, env_value: Option<&str>) -> bool {
    match choice.trim().to_ascii_lowercase().as_str() {
        "on" => true,
        "off" => false,
        _ => env_value
            .and_then(crate::work::motion::parse_bool_signal)
            .unwrap_or(false),
    }
}

pub fn load_screen_reader_mode(app_data: &Path) -> Result<bool, String> {
    let path = app_data.join("desktop").join("preferences.json");
    let choice = match fs::read_to_string(&path) {
        Ok(text) => {
            let value: Value = serde_json::from_str(&text)
                .map_err(|error| format!("read {}: {error}", path.display()))?;
            value
                .get("appearance")
                .and_then(|appearance| appearance.get("screen_reader"))
                .and_then(Value::as_str)
                .unwrap_or("auto")
                .to_string()
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => "auto".to_string(),
        Err(error) => return Err(format!("read {}: {error}", path.display())),
    };
    let env = std::env::var("HUTCH_SCREEN_READER").ok();
    Ok(resolve_screen_reader_mode(&choice, env.as_deref()))
}

pub fn load_performance_mode(app_data: &Path) -> Result<Option<bool>, String> {
    let value = read_document(app_data)?;
    Ok(value.get("performance_mode").and_then(Value::as_bool))
}

pub fn save_performance_mode(app_data: &Path, on: bool) -> Result<(), String> {
    write_field(app_data, "performance_mode", Value::Bool(on))
}

pub fn load_open_tabs(app_data: &Path) -> Result<Vec<String>, String> {
    let value = read_document(app_data)?;
    let tabs = value
        .get("open_tabs")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|tab| !tab.is_empty() && !tab.starts_with("private:"))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    Ok(tabs)
}

pub fn save_open_tabs(app_data: &Path, tabs: &[String]) -> Result<(), String> {
    let items: Vec<Value> = tabs
        .iter()
        .filter(|tab| !tab.starts_with("private:"))
        .cloned()
        .map(Value::String)
        .collect();
    write_field(app_data, "open_tabs", Value::Array(items))
}

fn read_document(app_data: &Path) -> Result<Map<String, Value>, String> {
    if app_data.as_os_str().is_empty() {
        return Ok(Map::new());
    }
    existing_document(&preferences_path(app_data))
}

fn write_field(app_data: &Path, key: &str, value: Value) -> Result<(), String> {
    if app_data.as_os_str().is_empty() {
        return Ok(());
    }
    let path = preferences_path(app_data);
    let mut document = existing_document(&path)?;
    document.insert(key.to_string(), value);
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

    #[test]
    fn performance_mode_round_trips_without_losing_the_theme() {
        let base =
            std::env::temp_dir().join(format!("hutch-tui-prefs-perf-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        assert_eq!(load_performance_mode(&base), Ok(None));
        save_theme(&base, "Nord").expect("theme");
        save_performance_mode(&base, true).expect("save");
        assert_eq!(load_performance_mode(&base), Ok(Some(true)));
        assert_eq!(load_theme(&base), Ok(Some("Nord".to_string())));
        save_performance_mode(&base, false).expect("save");
        assert_eq!(load_performance_mode(&base), Ok(Some(false)));
        assert_eq!(load_theme(&base), Ok(Some("Nord".to_string())));
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn screen_reader_mode_reads_desktop_preferences_and_env_fallback() {
        let base = std::env::temp_dir().join(format!("hutch-tui-prefs-sr-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        assert!(resolve_screen_reader_mode("on", Some("0")));
        assert!(!resolve_screen_reader_mode("off", Some("1")));
        assert!(resolve_screen_reader_mode("auto", Some("1")));
        assert!(!resolve_screen_reader_mode("auto", Some("0")));
        assert!(!resolve_screen_reader_mode("auto", None));
        assert!(resolve_screen_reader_mode("bogus", Some("1")));
        let desktop = base.join("desktop");
        fs::create_dir_all(&desktop).expect("desktop dir");
        assert!(!load_screen_reader_mode(&base).expect("missing preferences default off"));
        fs::write(
            desktop.join("preferences.json"),
            r#"{"appearance":{"screen_reader":"on"}}"#,
        )
        .expect("write on");
        assert!(load_screen_reader_mode(&base).expect("on"));
        fs::write(
            desktop.join("preferences.json"),
            r#"{"appearance":{"screen_reader":"off"}}"#,
        )
        .expect("write off");
        assert!(!load_screen_reader_mode(&base).expect("off"));
        fs::write(desktop.join("preferences.json"), "not json").expect("bad json");
        assert!(load_screen_reader_mode(&base).is_err());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn open_tabs_round_trip_and_never_persist_private_tabs() {
        let base =
            std::env::temp_dir().join(format!("hutch-tui-prefs-tabs-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        assert_eq!(load_open_tabs(&base), Ok(Vec::new()));
        save_open_tabs(
            &base,
            &["main".into(), "private:secret".into(), "job-1".into()],
        )
        .expect("save");
        assert_eq!(
            load_open_tabs(&base),
            Ok(vec!["main".to_string(), "job-1".to_string()])
        );
        let _ = fs::remove_dir_all(&base);
    }
}
