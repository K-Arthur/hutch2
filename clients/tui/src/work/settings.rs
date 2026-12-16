use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

pub fn batch_settings_path(app_data: &Path) -> PathBuf {
    app_data.join("desktop").join("approvals-settings.json")
}

pub fn load_batch_setting(app_data: &Path) -> Result<bool, String> {
    if app_data.as_os_str().is_empty() {
        return Ok(true);
    }
    let path = batch_settings_path(app_data);
    match fs::read_to_string(&path) {
        Ok(text) => {
            let value: Value = serde_json::from_str(&text)
                .map_err(|error| format!("read {}: {error}", path.display()))?;
            value
                .get("batch_low_risk")
                .and_then(Value::as_bool)
                .ok_or_else(|| format!("read {}: batch_low_risk must be a boolean", path.display()))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(true),
        Err(error) => Err(format!("read {}: {error}", path.display())),
    }
}

pub fn save_batch_setting(app_data: &Path, value: bool) -> Result<PathBuf, String> {
    if app_data.as_os_str().is_empty() {
        return Err("app-data folder is not set".to_string());
    }
    let path = batch_settings_path(app_data);
    let mut document = existing_document(&path)?;
    document.insert("batch_low_risk".to_string(), Value::Bool(value));
    let body = serde_json::to_string_pretty(&Value::Object(document))
        .map_err(|error| format!("encode approval settings: {error}"))?;
    write_atomic(&path, &(body + "\n"))?;
    Ok(path)
}

fn existing_document(path: &Path) -> Result<Map<String, Value>, String> {
    match fs::read_to_string(path) {
        Ok(text) => match serde_json::from_str::<Value>(&text) {
            Ok(Value::Object(map)) => Ok(map),
            Ok(_) => Err(format!(
                "read {}: settings must be a JSON object",
                path.display()
            )),
            Err(error) => Err(format!("read {}: {error}", path.display())),
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Map::new()),
        Err(error) => Err(format!("read {}: {error}", path.display())),
    }
}

fn write_atomic(path: &Path, body: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("create {}: {error}", parent.display()))?;
    }
    let temporary = path.with_extension(format!("tmp-{}", std::process::id()));
    fs::write(&temporary, body)
        .map_err(|error| format!("write {}: {error}", temporary.display()))?;
    fs::rename(&temporary, path).map_err(|error| format!("replace {}: {error}", path.display()))
}

pub fn caps_body(
    caps: Option<&crate::model::CapsView>,
    per_run: Option<f64>,
    per_day: Option<f64>,
) -> Value {
    let mut classes = serde_json::Map::new();
    if let Some(caps) = caps {
        for (class, amount) in &caps.caps.per_action_class_usd {
            classes.insert(class.clone(), json!(amount));
        }
    }
    json!({
        "per_run_usd": per_run,
        "per_day_usd": per_day,
        "per_action_class_usd": classes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batch_setting_reads_and_writes_the_desktop_store() {
        let base = std::env::temp_dir().join(format!("hutch-tui-settings-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        assert_eq!(load_batch_setting(&base), Ok(true));
        let path = save_batch_setting(&base, false).expect("save");
        assert_eq!(path, base.join("desktop").join("approvals-settings.json"));
        let raw = fs::read_to_string(&path).expect("read");
        assert!(raw.contains("\"batch_low_risk\": false"));
        assert_eq!(load_batch_setting(&base), Ok(false));
        fs::write(&path, "{\"batch_low_risk\":true,\"other\":1}\n").expect("write");
        save_batch_setting(&base, false).expect("save");
        let raw = fs::read_to_string(&path).expect("read");
        assert!(raw.contains("\"other\": 1"));
        fs::write(&path, "not json").expect("write");
        assert!(load_batch_setting(&base).is_err());
        assert!(save_batch_setting(&base, true).is_err());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn caps_body_preserves_action_class_caps() {
        let mut caps = crate::model::CapsView::default();
        caps.caps.per_action_class_usd.insert("read".into(), 0.2);
        let body = caps_body(Some(&caps), Some(0.5), None);
        assert_eq!(body.get("per_run_usd").and_then(Value::as_f64), Some(0.5));
        assert_eq!(
            body.pointer("/per_action_class_usd/read")
                .and_then(Value::as_f64),
            Some(0.2)
        );
    }
}
