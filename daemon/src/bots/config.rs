use std::path::{Path, PathBuf};

use crate::json::{self, Json};
use crate::supervisor::paths;
use crate::versions::BOT_CONFIG_VERSION;

use super::domains::validate_allowed_domains;
pub use super::domains::{
    AllowedDomain, MAX_ALLOWED_DOMAINS, allowed_domains_json, normalize_domain,
    parse_allowed_domains,
};
use super::origin::Origin;
use super::triggers::{self, EventTrigger};

pub const MAIN_BOT_ID: &str = "default";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Schedule {
    Manual,
    Cron {
        expression: String,
        timezone: String,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MemoryConfig {
    pub shared_with: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BotConfig {
    pub id: String,
    pub name: String,
    pub face: String,
    pub job_description: String,
    pub persona: String,
    pub tools: Vec<String>,
    pub workspace: String,
    pub schedule: Schedule,
    pub triggers: Vec<EventTrigger>,
    pub memory: MemoryConfig,
    pub origin: Origin,
    /// Agents this one may hand a sub-task to (`bots::delegates`).
    pub delegates: Vec<String>,
    /// Sites this assistant's browser may reach, when also allowed by the
    /// global policy. Empty means its browser can open nothing.
    pub allowed_domains: Vec<AllowedDomain>,
}

#[derive(Clone, Debug)]
pub struct BotError {
    pub code: &'static str,
    pub message: String,
}

impl BotError {
    pub(crate) fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    pub(crate) fn invalid(message: impl Into<String>) -> Self {
        Self::new("invalid_bot", message)
    }
}

pub fn bots_dir(app_data: &Path) -> PathBuf {
    app_data.join("bots")
}

pub fn bot_path(app_data: &Path, bot_id: &str) -> PathBuf {
    bots_dir(app_data).join(format!("{bot_id}.json"))
}

/// The agent's workspace folder: relative paths resolve under app data. It
/// must already exist as a directory; Hutch never creates it silently, since
/// it becomes the agent's file and shell boundary.
pub fn workspace_dir(app_data: &Path, config: &BotConfig) -> Result<PathBuf, String> {
    let path = Path::new(&config.workspace);
    let joined = if path.is_absolute() {
        path.to_path_buf()
    } else {
        app_data.join(path)
    };
    let canonical = std::fs::canonicalize(&joined).map_err(|error| {
        format!(
            "workspace {} of agent {} is not accessible: {error}",
            joined.display(),
            config.id
        )
    })?;
    if !canonical.is_dir() {
        return Err(format!(
            "workspace {} of agent {} is not a directory",
            canonical.display(),
            config.id
        ));
    }
    Ok(canonical)
}

pub fn validate_bot_id(bot_id: &str) -> Result<(), String> {
    let mut chars = bot_id.chars();
    let Some(first) = chars.next() else {
        return Err("bot id must not be empty".to_string());
    };
    if !first.is_ascii_alphanumeric() {
        return Err(format!("bot id {bot_id} must start with a letter or digit"));
    }
    if !chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
        return Err(format!(
            "bot id {bot_id} may contain only letters, digits, '_' and '-'"
        ));
    }
    Ok(())
}

pub fn load_optional(app_data: &Path, bot_id: &str) -> Result<Option<BotConfig>, String> {
    if validate_bot_id(bot_id).is_err() {
        return Ok(None);
    }
    let path = bot_path(app_data, bot_id);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("cannot read {}: {error}", path.display())),
    };
    let value = json::parse(&text)
        .map_err(|error| format!("invalid JSON in {}: {error}", path.display()))?;
    let config = parse_config(&value)?;
    if config.id != bot_id {
        return Err(format!(
            "bot file {} must be named after bot id {}",
            path.display(),
            config.id
        ));
    }
    Ok(Some(config))
}

pub fn list(app_data: &Path) -> Result<Vec<BotConfig>, String> {
    let directory = bots_dir(app_data);
    let entries = match std::fs::read_dir(&directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("cannot read {}: {error}", directory.display())),
    };
    let mut paths: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().and_then(|value| value.to_str()) == Some("json"))
        .collect();
    paths.sort();
    let mut bots = Vec::new();
    for path in paths {
        let stem = path
            .file_stem()
            .and_then(|value| value.to_str())
            .unwrap_or("")
            .to_string();
        let config = load_optional(app_data, &stem)?
            .ok_or_else(|| format!("bot file {} disappeared", path.display()))?;
        bots.push(config);
    }
    Ok(bots)
}

pub fn save(app_data: &Path, config: &BotConfig) -> Result<(), String> {
    validate_config(config)?;
    let path = bot_path(app_data, &config.id);
    let text = format!("{}\n", config_to_json(config));
    paths::write_atomic(&path, &text)
        .map_err(|error| format!("cannot write {}: {error}", path.display()))
}

pub fn parse_config(value: &Json) -> Result<BotConfig, String> {
    let object = value
        .as_object()
        .ok_or_else(|| "bot config must be an object".to_string())?;
    reject_unknown(
        object,
        &[
            "schema_version",
            "id",
            "name",
            "face",
            "job_description",
            "persona",
            "tools",
            "workspace",
            "schedule",
            "triggers",
            "memory",
            "origin",
            "delegates",
            "allowed_domains",
        ],
    )?;
    super::config_version::check(value)?;
    let config = BotConfig {
        id: required_string(value, "id")?,
        name: required_string(value, "name")?,
        face: required_string(value, "face")?,
        job_description: required_string(value, "job_description")?,
        persona: required_string(value, "persona")?,
        tools: parse_tools(value.get("tools"))?,
        workspace: required_string(value, "workspace")?,
        schedule: parse_schedule(value.get("schedule"))?,
        triggers: triggers::parse_list(value.get("triggers"))?,
        memory: parse_memory(value.get("memory"))?,
        origin: Origin::parse(value.get("origin"))?,
        delegates: super::delegates::parse_list(value.get("delegates"))?,
        allowed_domains: parse_allowed_domains(value.get("allowed_domains"))?,
    };
    validate_config(&config)?;
    Ok(config)
}

pub fn config_to_json(config: &BotConfig) -> Json {
    Json::object(vec![
        ("schema_version", Json::string(BOT_CONFIG_VERSION)),
        ("id", Json::string(&config.id)),
        ("name", Json::string(&config.name)),
        ("face", Json::string(&config.face)),
        ("job_description", Json::string(&config.job_description)),
        ("persona", Json::string(&config.persona)),
        (
            "tools",
            Json::Array(config.tools.iter().map(Json::string).collect()),
        ),
        ("workspace", Json::string(&config.workspace)),
        ("schedule", schedule_json(&config.schedule)),
        ("triggers", triggers::list_json(&config.triggers)),
        (
            "memory",
            Json::object(vec![(
                "shared_with",
                Json::Array(config.memory.shared_with.iter().map(Json::string).collect()),
            )]),
        ),
        ("origin", config.origin.to_json()),
        (
            "delegates",
            Json::Array(config.delegates.iter().map(Json::string).collect()),
        ),
        (
            "allowed_domains",
            allowed_domains_json(&config.allowed_domains),
        ),
    ])
}

pub fn validate_config(config: &BotConfig) -> Result<(), String> {
    validate_bot_id(&config.id)?;
    for (name, value) in [
        ("name", &config.name),
        ("face", &config.face),
        ("job_description", &config.job_description),
        ("workspace", &config.workspace),
    ] {
        if value.trim().is_empty() {
            return Err(format!("bot {} field {name} must not be empty", config.id));
        }
    }
    if config.tools.iter().any(|tool| tool.trim().is_empty()) {
        return Err(format!("bot {} has an empty tool name", config.id));
    }
    if config.tools.len() != distinct_count(&config.tools) {
        return Err(format!("bot {} lists a tool twice", config.id));
    }
    validate_allowed_domains(&config.id, &config.allowed_domains)?;
    if let Schedule::Cron {
        expression,
        timezone,
    } = &config.schedule
    {
        if expression.split_whitespace().count() != 5 {
            return Err(format!(
                "bot {} cron expression needs five fields",
                config.id
            ));
        }
        if timezone.trim().is_empty() {
            return Err(format!("bot {} cron timezone must not be empty", config.id));
        }
    }
    for trigger in &config.triggers {
        trigger.validate()?;
    }
    if config.memory.shared_with.len() != distinct_count(&config.memory.shared_with) {
        return Err(format!("bot {} repeats a memory grant", config.id));
    }
    for granted in &config.memory.shared_with {
        validate_bot_id(granted)?;
        if granted == &config.id {
            return Err(format!("bot {} cannot grant memory to itself", config.id));
        }
    }
    super::delegates::validate(config)
}

fn distinct_count(values: &[String]) -> usize {
    let mut seen = values.to_vec();
    seen.sort();
    seen.dedup();
    seen.len()
}

pub(super) fn required_string(value: &Json, key: &str) -> Result<String, String> {
    value
        .get(key)
        .and_then(Json::as_str)
        .map(str::to_string)
        .ok_or_else(|| format!("bot config: {key} must be a string"))
}

pub(crate) fn parse_tools(value: Option<&Json>) -> Result<Vec<String>, String> {
    let items = value
        .and_then(Json::as_array)
        .ok_or_else(|| "bot config: tools must be an array".to_string())?;
    items
        .iter()
        .map(|item| {
            item.as_str()
                .map(str::to_string)
                .ok_or_else(|| "bot config: tools items must be strings".to_string())
        })
        .collect()
}

pub(crate) fn parse_schedule(value: Option<&Json>) -> Result<Schedule, String> {
    let schedule = value.ok_or_else(|| "bot config: schedule is required".to_string())?;
    let object = schedule
        .as_object()
        .ok_or_else(|| "bot config: schedule must be an object".to_string())?;
    match schedule.get("kind").and_then(Json::as_str) {
        Some("manual") => {
            reject_unknown(object, &["kind"])?;
            Ok(Schedule::Manual)
        }
        Some("cron") => {
            reject_unknown(object, &["kind", "expression", "timezone"])?;
            Ok(Schedule::Cron {
                expression: required_string(schedule, "expression")?,
                timezone: required_string(schedule, "timezone")?,
            })
        }
        _ => Err("bot config: schedule.kind must be manual or cron".to_string()),
    }
}

pub(super) fn parse_memory(value: Option<&Json>) -> Result<MemoryConfig, String> {
    let Some(memory) = value else {
        return Ok(MemoryConfig::default());
    };
    let object = memory
        .as_object()
        .ok_or_else(|| "bot config: memory must be an object".to_string())?;
    reject_unknown(object, &["shared_with"])?;
    let items = memory
        .get("shared_with")
        .and_then(Json::as_array)
        .ok_or_else(|| "bot config: memory.shared_with must be an array".to_string())?;
    let shared_with = items
        .iter()
        .map(|item| {
            item.as_str()
                .map(str::to_string)
                .ok_or_else(|| "bot config: memory.shared_with items must be strings".to_string())
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(MemoryConfig { shared_with })
}

pub(crate) fn schedule_json(schedule: &Schedule) -> Json {
    match schedule {
        Schedule::Manual => Json::object(vec![("kind", Json::string("manual"))]),
        Schedule::Cron {
            expression,
            timezone,
        } => Json::object(vec![
            ("kind", Json::string("cron")),
            ("expression", Json::string(expression)),
            ("timezone", Json::string(timezone)),
        ]),
    }
}

pub(crate) fn reject_unknown(object: &[(String, Json)], allowed: &[&str]) -> Result<(), String> {
    for (key, _) in object {
        if !allowed.contains(&key.as_str()) {
            return Err(format!("unknown field {key}"));
        }
    }
    Ok(())
}
