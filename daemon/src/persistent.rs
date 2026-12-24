use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;

use crate::json::Json;

pub const DEFAULT_MAX_STEPS: u32 = 6;
pub const MAX_MAX_STEPS: u32 = 20;
pub const MAX_CHECKS: usize = 16;
pub const DEFAULT_COMMAND_TIMEOUT_MS: u64 = 60_000;
pub const MAX_COMMAND_TIMEOUT_MS: u64 = 600_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CheckSpec {
    Command { argv: Vec<String>, timeout_ms: u64 },
    FileExists { path: String },
}

impl CheckSpec {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Command { .. } => "command",
            Self::FileExists { .. } => "file_exists",
        }
    }

    pub fn to_json(&self) -> Json {
        match self {
            Self::Command { argv, timeout_ms } => Json::object(vec![
                ("kind", Json::string("command")),
                ("argv", Json::Array(argv.iter().map(Json::string).collect())),
                ("timeout_ms", Json::from(*timeout_ms)),
            ]),
            Self::FileExists { path } => Json::object(vec![
                ("kind", Json::string("file_exists")),
                ("path", Json::string(path)),
            ]),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerificationPlan {
    pub checks: Vec<CheckSpec>,
    pub max_steps: u32,
}

impl Default for VerificationPlan {
    fn default() -> Self {
        Self {
            checks: Vec::new(),
            max_steps: DEFAULT_MAX_STEPS,
        }
    }
}

impl VerificationPlan {
    pub fn parse(value: &Json) -> Result<Self, String> {
        let entries = value
            .as_object()
            .ok_or_else(|| "verification must be an object".to_string())?;
        for (key, _) in entries {
            if !matches!(key.as_str(), "checks" | "max_steps") {
                return Err(format!("verification: unknown field {key}"));
            }
        }
        let checks = match value.get("checks") {
            None | Some(Json::Null) => Vec::new(),
            Some(Json::Array(items)) => {
                if items.len() > MAX_CHECKS {
                    return Err(format!(
                        "verification.checks allows at most {MAX_CHECKS} entries"
                    ));
                }
                items
                    .iter()
                    .map(parse_check)
                    .collect::<Result<Vec<_>, _>>()?
            }
            Some(_) => return Err("verification.checks must be an array".to_string()),
        };
        let max_steps = match value.get("max_steps") {
            None | Some(Json::Null) => DEFAULT_MAX_STEPS,
            Some(value) => value
                .as_u64()
                .and_then(|number| u32::try_from(number).ok())
                .filter(|number| (1..=MAX_MAX_STEPS).contains(number))
                .ok_or_else(|| {
                    format!("verification.max_steps must be an integer from 1 to {MAX_MAX_STEPS}")
                })?,
        };
        Ok(Self { checks, max_steps })
    }

    pub fn to_json(&self) -> Json {
        Json::object(vec![
            (
                "checks",
                Json::Array(self.checks.iter().map(CheckSpec::to_json).collect()),
            ),
            ("max_steps", Json::from(self.max_steps)),
        ])
    }
}

fn parse_check(value: &Json) -> Result<CheckSpec, String> {
    let entries = value
        .as_object()
        .ok_or_else(|| "verification check must be an object".to_string())?;
    let kind = value
        .get("kind")
        .and_then(Json::as_str)
        .ok_or_else(|| "verification check needs a kind".to_string())?;
    match kind {
        "command" => parse_command(entries, value),
        "file_exists" => parse_file_exists(entries, value),
        other => Err(format!("verification check has unknown kind {other}")),
    }
}

fn parse_command(entries: &[(String, Json)], value: &Json) -> Result<CheckSpec, String> {
    for (key, _) in entries {
        if !matches!(key.as_str(), "kind" | "argv" | "timeout_ms") {
            return Err(format!("verification command has unknown field {key}"));
        }
    }
    let items = value
        .get("argv")
        .and_then(Json::as_array)
        .ok_or_else(|| "verification command needs an argv array".to_string())?;
    if items.is_empty() || items.len() > 64 {
        return Err("verification command argv needs 1 to 64 strings".to_string());
    }
    let mut argv = Vec::with_capacity(items.len());
    for item in items {
        let text = item
            .as_str()
            .ok_or_else(|| "verification command argv items must be strings".to_string())?;
        if text.is_empty() || text.len() > 4096 {
            return Err("verification command argv strings must be 1 to 4096 bytes".to_string());
        }
        argv.push(text.to_string());
    }
    let timeout_ms = match value.get("timeout_ms") {
        None | Some(Json::Null) => DEFAULT_COMMAND_TIMEOUT_MS,
        Some(value) => value
            .as_u64()
            .filter(|ms| (1..=MAX_COMMAND_TIMEOUT_MS).contains(ms))
            .ok_or_else(|| {
                format!("verification command timeout_ms must be 1 to {MAX_COMMAND_TIMEOUT_MS}")
            })?,
    };
    Ok(CheckSpec::Command { argv, timeout_ms })
}

fn parse_file_exists(entries: &[(String, Json)], value: &Json) -> Result<CheckSpec, String> {
    for (key, _) in entries {
        if !matches!(key.as_str(), "kind" | "path") {
            return Err(format!("verification file_exists has unknown field {key}"));
        }
    }
    let path = value
        .get("path")
        .and_then(Json::as_str)
        .ok_or_else(|| "verification file_exists needs a path".to_string())?;
    if path.is_empty() || path.len() > 1024 || path.contains('\0') {
        return Err("verification file_exists path is invalid".to_string());
    }
    if !workspace_relative(path) {
        return Err(format!(
            "verification file_exists path {path} must stay inside the workspace"
        ));
    }
    Ok(CheckSpec::FileExists {
        path: path.to_string(),
    })
}

fn workspace_relative(path: &str) -> bool {
    if path.starts_with('/') || path.starts_with('\\') || path.contains(':') {
        return false;
    }
    Path::new(path)
        .components()
        .all(|component| matches!(component, std::path::Component::Normal(_)))
}

struct RegistryEntry {
    plan: Option<PersistentRun>,
    cancelled: bool,
}

#[derive(Default)]
pub struct PersistentRegistry {
    runs: Mutex<HashMap<String, RegistryEntry>>,
}

impl PersistentRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&self, run_id: &str, plan: Option<PersistentRun>) {
        lock(&self.runs).insert(
            run_id.to_string(),
            RegistryEntry {
                plan,
                cancelled: false,
            },
        );
    }

    pub fn is_persistent(&self, run_id: &str) -> bool {
        lock(&self.runs).contains_key(run_id)
    }

    pub fn plan(&self, run_id: &str) -> Option<PersistentRun> {
        lock(&self.runs)
            .get(run_id)
            .and_then(|entry| entry.plan.clone())
    }

    pub fn cancel(&self, run_id: &str) {
        if let Some(entry) = lock(&self.runs).get_mut(run_id) {
            entry.cancelled = true;
        }
    }

    pub fn is_cancelled(&self, run_id: &str) -> bool {
        lock(&self.runs)
            .get(run_id)
            .is_some_and(|entry| entry.cancelled)
    }

    /// Drop a finished run's plan and cancellation flag so long-lived
    /// daemons do not accumulate one entry per Persistent run.
    pub fn finish(&self, run_id: &str) {
        lock(&self.runs).remove(run_id);
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersistentRun {
    pub verification: VerificationPlan,
    pub state_chaining: String,
    pub store: bool,
}

impl PersistentRun {
    pub fn start_json(&self) -> Json {
        Json::object(vec![
            ("chain", Json::Null),
            ("state_chaining", Json::string(&self.state_chaining)),
            ("store", Json::from(self.store)),
            (
                "verification_plan",
                Json::object(vec![
                    (
                        "checks",
                        Json::Array(
                            self.verification
                                .checks
                                .iter()
                                .map(CheckSpec::to_json)
                                .collect(),
                        ),
                    ),
                    ("max_steps", Json::from(self.verification.max_steps)),
                ]),
            ),
        ])
    }
}

#[cfg(test)]
#[path = "persistent_tests.rs"]
mod tests;
