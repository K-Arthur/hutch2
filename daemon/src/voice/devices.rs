//! Audio device enumeration/selection. Enumeration runs the host binary with
//! `--list-devices` on explicit user action; selection persists under
//! `<app-data>/voice/preferences.json`.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::json::{self, Json};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DeviceSelection {
    pub input: Option<String>,
    pub output: Option<String>,
}

impl DeviceSelection {
    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("input", optional(&self.input)),
            ("output", optional(&self.output)),
        ])
    }

    pub fn parse(value: &Json) -> Result<Self, String> {
        let input = optional_field(value, "input")?;
        let output = optional_field(value, "output")?;
        Ok(Self { input, output })
    }
}

pub fn preferences_path(app_data: &Path) -> PathBuf {
    app_data.join("voice").join("preferences.json")
}

pub fn load_selection(app_data: &Path) -> DeviceSelection {
    std::fs::read_to_string(preferences_path(app_data))
        .ok()
        .and_then(|text| json::parse(&text).ok())
        .and_then(|value| DeviceSelection::parse(&value).ok())
        .unwrap_or_default()
}

pub fn save_selection(app_data: &Path, selection: &DeviceSelection) -> Result<(), String> {
    let path = preferences_path(app_data);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let temporary = path.with_extension(format!("tmp-{}", std::process::id()));
    std::fs::write(&temporary, selection.to_json().to_string())
        .map_err(|error| error.to_string())?;
    std::fs::rename(&temporary, &path).map_err(|error| error.to_string())
}

pub fn list_devices(
    binary: &Path,
    app_data: &Path,
    synthetic: bool,
) -> Result<Json, (u16, String, String)> {
    let mut command = Command::new(binary);
    command
        .arg("--list-devices")
        .arg("--app-data")
        .arg(app_data)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if synthetic {
        command.arg("--synthetic");
    }
    let mut child = command
        .spawn()
        .map_err(|error| (503, "voice_engine_missing".to_string(), error.to_string()))?;
    wait_bounded(&mut child)?;
    let output = child.wait_with_output().map_err(|error| {
        (
            503,
            "voice_device_unavailable".to_string(),
            error.to_string(),
        )
    })?;
    parse_output(&output)
}

fn wait_bounded(child: &mut std::process::Child) -> Result<(), (u16, String, String)> {
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return Ok(()),
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(10));
            }
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err((
                    503,
                    "voice_device_unavailable".to_string(),
                    "device enumeration timed out".to_string(),
                ));
            }
            Err(error) => {
                return Err((
                    503,
                    "voice_device_unavailable".to_string(),
                    error.to_string(),
                ));
            }
        }
    }
}

fn parse_output(output: &std::process::Output) -> Result<Json, (u16, String, String)> {
    let stdout = String::from_utf8_lossy(&output.stdout);
    let parsed = json::parse(stdout.trim()).map_err(|error| {
        (
            503,
            "voice_device_unavailable".to_string(),
            format!("invalid device list: {}", error.message),
        )
    })?;
    if !output.status.success() {
        return Err(device_problem(&parsed));
    }
    Ok(normalize_devices(&parsed))
}

fn device_problem(parsed: &Json) -> (u16, String, String) {
    let code = parsed
        .get("error")
        .and_then(|error| error.get("code"))
        .and_then(Json::as_str)
        .unwrap_or("voice_device_unavailable");
    let message = parsed
        .get("error")
        .and_then(|error| error.get("message"))
        .and_then(Json::as_str)
        .unwrap_or("audio devices are unavailable");
    (503, code.to_string(), message.to_string())
}

fn normalize_devices(value: &Json) -> Json {
    let input = device_array(value, "input");
    let output = device_array(value, "output");
    Json::object(vec![
        ("input", Json::Array(input)),
        ("output", Json::Array(output)),
        (
            "default_input",
            value.get("default_input").cloned().unwrap_or(Json::Null),
        ),
        (
            "default_output",
            value.get("default_output").cloned().unwrap_or(Json::Null),
        ),
    ])
}

fn device_array(value: &Json, key: &str) -> Vec<Json> {
    value
        .get(key)
        .and_then(Json::as_array)
        .map(|items| {
            items
                .iter()
                .map(|item| {
                    Json::object(vec![
                        (
                            "id",
                            Json::string(item.get("id").and_then(Json::as_str).unwrap_or("")),
                        ),
                        (
                            "name",
                            Json::string(item.get("name").and_then(Json::as_str).unwrap_or("")),
                        ),
                        (
                            "is_default",
                            Json::from(
                                item.get("is_default")
                                    .and_then(Json::as_bool)
                                    .unwrap_or(false),
                            ),
                        ),
                    ])
                })
                .collect()
        })
        .unwrap_or_default()
}

fn optional(value: &Option<String>) -> Json {
    match value {
        Some(text) => Json::string(text),
        None => Json::Null,
    }
}

fn optional_field(value: &Json, key: &str) -> Result<Option<String>, String> {
    match value.get(key) {
        None | Some(Json::Null) => Ok(None),
        Some(Json::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(format!("{key} must be a string or null")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selection_round_trips_through_preferences_file() {
        let root = std::env::temp_dir().join(format!("hutch-voice-prefs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let selection = DeviceSelection {
            input: Some("mic-1".to_string()),
            output: None,
        };
        save_selection(&root, &selection).expect("save");
        assert_eq!(load_selection(&root), selection);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn selection_rejects_non_string_fields() {
        let value = json::parse(r#"{"input": 4}"#).expect("json");
        assert!(DeviceSelection::parse(&value).is_err());
    }
}
