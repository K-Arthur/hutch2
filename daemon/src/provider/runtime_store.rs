//! Runtime preference storage and per-assistant selection.

use std::collections::BTreeMap;
use std::path::Path;

use crate::json::{self, Json};
use crate::supervisor::paths;
use crate::versions::RUNTIME_CONFIG_VERSION;

use super::runtime::{RuntimeId, find};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuntimePreferences {
    pub contract_version: String,
    pub default: RuntimeId,
    pub bots: BTreeMap<String, RuntimeId>,
}

impl Default for RuntimePreferences {
    fn default() -> Self {
        Self {
            contract_version: RUNTIME_CONFIG_VERSION.to_string(),
            default: RuntimeId::DirectApi,
            bots: BTreeMap::new(),
        }
    }
}

pub fn path(app_data: &Path) -> std::path::PathBuf {
    app_data.join("runtimes.json")
}

/// Load runtime preferences. A missing file means the direct router default;
/// a malformed or unknown file is an explicit error, never a silent fallback.
pub fn load(app_data: &Path) -> Result<RuntimePreferences, String> {
    let file = path(app_data);
    let text = match std::fs::read_to_string(&file) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(RuntimePreferences::default());
        }
        Err(error) => return Err(format!("cannot read {}: {error}", file.display())),
    };
    parse(
        &json::parse(&text)
            .map_err(|error| format!("invalid JSON in {}: {error}", file.display()))?,
    )
}

fn parse(value: &Json) -> Result<RuntimePreferences, String> {
    let entries = value
        .as_object()
        .ok_or_else(|| "runtimes config must be an object".to_string())?;
    for (key, _) in entries {
        if !matches!(key.as_str(), "contract_version" | "default" | "bots") {
            return Err(format!("runtimes config has unknown field {key}"));
        }
    }
    let version = value
        .get("contract_version")
        .and_then(Json::as_str)
        .ok_or_else(|| "runtimes config: contract_version must be a string".to_string())?;
    if version != RUNTIME_CONFIG_VERSION {
        return Err(format!(
            "runtimes config: contract_version {version} is not supported (expected {RUNTIME_CONFIG_VERSION})"
        ));
    }
    let default = runtime_field(value.get("default"), "default")?.unwrap_or(RuntimeId::DirectApi);
    let mut bots = BTreeMap::new();
    if let Some(value) = value.get("bots") {
        let entries = value
            .as_object()
            .ok_or_else(|| "runtimes config: bots must be an object".to_string())?;
        for (bot_id, item) in entries {
            if bot_id.is_empty() {
                return Err("runtimes config: bot id must not be empty".to_string());
            }
            let runtime = runtime_field(Some(item), &format!("bots.{bot_id}"))?
                .ok_or_else(|| format!("runtimes config: bots.{bot_id} must name a runtime"))?;
            bots.insert(bot_id.clone(), runtime);
        }
    }
    Ok(RuntimePreferences {
        contract_version: version.to_string(),
        default,
        bots,
    })
}

fn runtime_field(value: Option<&Json>, context: &str) -> Result<Option<RuntimeId>, String> {
    match value {
        None | Some(Json::Null) => Ok(None),
        Some(Json::String(text)) => RuntimeId::parse(text)
            .map(Some)
            .ok_or_else(|| format!("runtimes config: {context} has unknown runtime {text}")),
        Some(_) => Err(format!("runtimes config: {context} must be a string")),
    }
}

pub fn save(app_data: &Path, preferences: &RuntimePreferences) -> Result<(), String> {
    if preferences.contract_version != RUNTIME_CONFIG_VERSION {
        return Err(format!(
            "runtimes config: contract_version {} is not supported (expected {RUNTIME_CONFIG_VERSION})",
            preferences.contract_version
        ));
    }
    validate_available(preferences.default)?;
    for runtime in preferences.bots.values() {
        validate_available(*runtime)?;
    }
    let value = Json::object(vec![
        (
            "contract_version",
            Json::string(&preferences.contract_version),
        ),
        ("default", Json::string(preferences.default.as_str())),
        (
            "bots",
            Json::Object(
                preferences
                    .bots
                    .iter()
                    .map(|(bot_id, runtime)| (bot_id.clone(), Json::string(runtime.as_str())))
                    .collect(),
            ),
        ),
    ]);
    let file = path(app_data);
    paths::write_atomic(&file, &format!("{value}\n"))
        .map_err(|error| format!("cannot write {}: {error}", file.display()))
}

fn validate_available(runtime: RuntimeId) -> Result<(), String> {
    if find(runtime).available {
        Ok(())
    } else {
        Err(format!(
            "runtime {} is not available in this build; it is an architecture entry only",
            runtime.as_str()
        ))
    }
}

/// Effective runtime for a bot, independent of its provider/model/auth choice.
pub fn runtime_for_bot(app_data: &Path, bot_id: &str) -> Result<RuntimeId, String> {
    let preferences = load(app_data)?;
    let runtime = preferences
        .bots
        .get(bot_id)
        .copied()
        .unwrap_or(preferences.default);
    validate_available(runtime)?;
    Ok(runtime)
}

/// Select a runtime for the default or one assistant. Rejects unknown and
/// unavailable runtimes and preserves provider/model/auth configuration.
pub fn select(
    app_data: &Path,
    bot_id: Option<&str>,
    runtime: RuntimeId,
) -> Result<RuntimePreferences, String> {
    validate_available(runtime)?;
    let mut preferences = load(app_data)?;
    match bot_id.map(str::trim).filter(|value| !value.is_empty()) {
        Some(bot_id) => {
            if bot_id.len() > 128
                || bot_id
                    .chars()
                    .any(|ch| ch.is_control() || ch.is_whitespace())
            {
                return Err("runtime selection bot_id is malformed".to_string());
            }
            preferences.bots.insert(bot_id.to_string(), runtime);
        }
        None => preferences.default = runtime,
    }
    save(app_data, &preferences)?;
    Ok(preferences)
}

pub fn preferences_json(preferences: &RuntimePreferences) -> Json {
    Json::object(vec![
        (
            "contract_version",
            Json::string(&preferences.contract_version),
        ),
        ("default", Json::string(preferences.default.as_str())),
        (
            "bots",
            Json::Object(
                preferences
                    .bots
                    .iter()
                    .map(|(bot_id, runtime)| (bot_id.clone(), Json::string(runtime.as_str())))
                    .collect(),
            ),
        ),
    ])
}
