use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::setup;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct GeneralPrefs {
    pub open_at_login: bool,
    pub keep_running_on_close: bool,
    pub auto_updates: bool,
    pub last_update_check: Option<String>,
}

impl Default for GeneralPrefs {
    fn default() -> Self {
        Self {
            open_at_login: false,
            keep_running_on_close: true,
            auto_updates: true,
            last_update_check: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct AppearancePrefs {
    pub theme: String,
    pub contrast: String,
    pub text_size: String,
    pub density: String,
    pub motion: String,
    pub screen_reader: String,
}

impl Default for AppearancePrefs {
    fn default() -> Self {
        Self {
            theme: "system".to_string(),
            contrast: "system".to_string(),
            text_size: "default".to_string(),
            density: "comfortable".to_string(),
            motion: "system".to_string(),
            screen_reader: "auto".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct ModelPrefs {
    pub run_mode: String,
    pub default_model: Option<String>,
    pub fallback_model: Option<String>,
}

impl Default for ModelPrefs {
    fn default() -> Self {
        Self {
            run_mode: "hybrid".to_string(),
            default_model: None,
            fallback_model: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct BriefPrefs {
    pub weekday_time: String,
    pub weekend_time: String,
    pub show_finished_work: bool,
    pub show_watcher_changes: bool,
    pub show_spend_limits: bool,
    pub show_housekeeping: bool,
    pub activity_last_viewed_at: Option<String>,
    pub chat_retention: String,
    pub private_chats_enabled: bool,
}

impl Default for BriefPrefs {
    fn default() -> Self {
        Self {
            weekday_time: "07:30".to_string(),
            weekend_time: "09:00".to_string(),
            show_finished_work: true,
            show_watcher_changes: true,
            show_spend_limits: true,
            show_housekeeping: false,
            activity_last_viewed_at: None,
            chat_retention: "always".to_string(),
            private_chats_enabled: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct VoicePrefs {
    pub provider: String,
    pub session_mode: String,
    pub barge_in: bool,
    pub voice: Option<String>,
    pub asr_model: Option<String>,
    pub tts_model: Option<String>,
}

impl Default for VoicePrefs {
    fn default() -> Self {
        Self {
            provider: "local".to_string(),
            session_mode: "hands_free".to_string(),
            barge_in: true,
            voice: None,
            asr_model: None,
            tts_model: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct CreatorPrefs {
    pub require_approval: bool,
    pub missed_schedule: String,
    pub hw_encoding: String,
    /// Render a 480p draft before any final render (Settings > Video editor).
    pub draft_first: bool,
    /// How many Studio renders may run at once, 1 to 4.
    pub max_parallel_renders: u8,
}

impl Default for CreatorPrefs {
    fn default() -> Self {
        Self {
            require_approval: true,
            missed_schedule: "prompt".to_string(),
            hw_encoding: "auto".to_string(),
            draft_first: true,
            max_parallel_renders: 2,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Preferences {
    pub general: GeneralPrefs,
    pub appearance: AppearancePrefs,
    pub models: ModelPrefs,
    pub brief: BriefPrefs,
    pub voice: VoicePrefs,
    pub creator: CreatorPrefs,
}

pub fn preferences_path(app_data: &Path) -> PathBuf {
    app_data.join("desktop").join("preferences.json")
}

pub fn shortcuts_path(app_data: &Path) -> PathBuf {
    app_data.join("desktop").join("shortcuts.json")
}

pub fn load_preferences(app_data: &Path) -> Result<Preferences, String> {
    let path = preferences_path(app_data);
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(Preferences::default());
        }
        Err(error) => return Err(format!("cannot read {}: {error}", path.display())),
    };
    serde_json::from_str(&text)
        .map_err(|error| format!("invalid JSON in {}: {error}", path.display()))
}

pub fn save_preferences(app_data: &Path, prefs: &Preferences) -> Result<Preferences, String> {
    validate_preferences(prefs)?;
    let encoded = serde_json::to_string_pretty(prefs)
        .map_err(|error| format!("cannot encode preferences: {error}"))?;
    setup::write_atomic(&preferences_path(app_data), &(encoded + "\n"))?;
    Ok(prefs.clone())
}

pub fn patch_preferences(app_data: &Path, patch: &Value) -> Result<Preferences, String> {
    let mut current = serde_json::to_value(load_preferences(app_data)?)
        .map_err(|error| format!("cannot serialize preferences: {error}"))?;
    merge_json(&mut current, patch);
    let updated: Preferences = serde_json::from_value(current)
        .map_err(|error| format!("invalid preference update: {error}"))?;
    save_preferences(app_data, &updated)
}

fn merge_json(target: &mut Value, patch: &Value) {
    if let (Some(target_map), Some(patch_map)) = (target.as_object_mut(), patch.as_object()) {
        for (key, value) in patch_map {
            match target_map.get_mut(key) {
                Some(existing) if existing.is_object() && value.is_object() => {
                    merge_json(existing, value);
                }
                _ => {
                    target_map.insert(key.clone(), value.clone());
                }
            }
        }
    }
}

fn validate_appearance(appearance: &AppearancePrefs) -> Result<(), String> {
    if !matches!(appearance.theme.as_str(), "system" | "light" | "dark") {
        return Err(format!("invalid theme {}", appearance.theme));
    }
    if !matches!(appearance.contrast.as_str(), "system" | "standard" | "more") {
        return Err(format!("invalid contrast {}", appearance.contrast));
    }
    if !matches!(appearance.text_size.as_str(), "small" | "default" | "large") {
        return Err(format!("invalid text_size {}", appearance.text_size));
    }
    if !matches!(appearance.density.as_str(), "comfortable" | "compact") {
        return Err(format!("invalid density {}", appearance.density));
    }
    if !matches!(appearance.motion.as_str(), "system" | "reduced" | "full") {
        return Err(format!("invalid motion {}", appearance.motion));
    }
    if !matches!(appearance.screen_reader.as_str(), "auto" | "on" | "off") {
        return Err(format!(
            "invalid screen_reader {}",
            appearance.screen_reader
        ));
    }
    Ok(())
}

fn validate_preferences(prefs: &Preferences) -> Result<(), String> {
    validate_appearance(&prefs.appearance)?;
    if !matches!(
        prefs.models.run_mode.as_str(),
        "hybrid" | "local_only" | "strict_offline"
    ) {
        return Err(format!("invalid run_mode {}", prefs.models.run_mode));
    }
    if !matches!(
        prefs.brief.chat_retention.as_str(),
        "always" | "1y" | "90d" | "30d"
    ) {
        return Err(format!(
            "invalid chat_retention {}",
            prefs.brief.chat_retention
        ));
    }
    if !matches!(prefs.voice.provider.as_str(), "local" | "cloud") {
        return Err(format!("invalid voice provider {}", prefs.voice.provider));
    }
    if !matches!(
        prefs.voice.session_mode.as_str(),
        "hands_free" | "push_to_talk"
    ) {
        return Err(format!(
            "invalid voice session_mode {}",
            prefs.voice.session_mode
        ));
    }
    if !matches!(
        prefs.creator.missed_schedule.as_str(),
        "prompt" | "grace_window" | "skip"
    ) {
        return Err(format!(
            "invalid missed_schedule {}",
            prefs.creator.missed_schedule
        ));
    }
    if !matches!(
        prefs.creator.hw_encoding.as_str(),
        "auto" | "cpu" | "nvenc" | "vaapi" | "qsv" | "videotoolbox"
    ) {
        return Err(format!("invalid hw_encoding {}", prefs.creator.hw_encoding));
    }
    if !(1..=4).contains(&prefs.creator.max_parallel_renders) {
        return Err(format!(
            "invalid max_parallel_renders {}",
            prefs.creator.max_parallel_renders
        ));
    }
    Ok(())
}

pub fn load_shortcuts(app_data: &Path) -> Result<BTreeMap<String, Option<String>>, String> {
    let path = shortcuts_path(app_data);
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
        Err(error) => return Err(format!("cannot read {}: {error}", path.display())),
    };
    let value: Value = serde_json::from_str(&text)
        .map_err(|error| format!("invalid JSON in {}: {error}", path.display()))?;
    let object = value
        .as_object()
        .ok_or_else(|| "shortcuts.json must be an object".to_string())?;
    let mut map = BTreeMap::new();
    for (key, val) in object {
        match val {
            Value::Null => {
                map.insert(key.clone(), None);
            }
            Value::String(combo) => {
                map.insert(key.clone(), Some(combo.clone()));
            }
            _ => return Err(format!("shortcut {key} must be a string or null")),
        }
    }
    Ok(map)
}

pub fn save_shortcuts(
    app_data: &Path,
    bindings: &BTreeMap<String, Option<String>>,
) -> Result<BTreeMap<String, Option<String>>, String> {
    let encoded = serde_json::to_string_pretty(bindings)
        .map_err(|error| format!("cannot encode shortcuts: {error}"))?;
    setup::write_atomic(&shortcuts_path(app_data), &(encoded + "\n"))?;
    Ok(bindings.clone())
}

pub fn reset_shortcuts(app_data: &Path) -> Result<Value, String> {
    let path = shortcuts_path(app_data);
    if path.exists() {
        fs::remove_file(&path)
            .map_err(|error| format!("cannot remove {}: {error}", path.display()))?;
    }
    Ok(json!({ "reset": true, "bindings": {} }))
}

#[cfg(test)]
#[path = "preferences_tests.rs"]
mod tests;
