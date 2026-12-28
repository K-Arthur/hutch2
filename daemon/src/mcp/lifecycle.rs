//! What Hutch knows about each server beyond its config: whether the user
//! consented to it, whether it is switched off, the last real check (an
//! `initialize` plus `tools/list`) and a digest of every tool's schema. A
//! server is `ready` only after a check passed; saving a config never makes it
//! so. A tool whose schema changed since the user last saw it is parked: it is
//! not offered and cannot be called until the user reviews it.
//!
//! The record lives at `<app-data>/mcp/state/<name>.json`, beside the config
//! the user owns, and holds no credentials.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::json::{self, Json};
use crate::sha256::sha256_hex;

use super::config::McpServerConfig;
use super::protocol::McpTool;

static VERIFYING: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Configured,
    NeedsConsent,
    NeedsSignIn,
    Verifying,
    Ready,
    Degraded,
    Failed,
    Disabled,
}

impl State {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Configured => "configured",
            Self::NeedsConsent => "needs_consent",
            Self::NeedsSignIn => "needs_sign_in",
            Self::Verifying => "verifying",
            Self::Ready => "ready",
            Self::Degraded => "degraded",
            Self::Failed => "failed",
            Self::Disabled => "disabled",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Record {
    /// `Some("")` marks a server written without consent (an import) that
    /// must be reviewed before it may start.
    pub consent_digest: Option<String>,
    pub disabled: bool,
    pub checked_at: Option<String>,
    pub check_passed: Option<bool>,
    pub check_error: Option<String>,
    pub tools: BTreeMap<String, String>,
    pub parked: BTreeSet<String>,
    pub tools_off: BTreeSet<String>,
}

pub fn state_dir(app_data: &Path) -> PathBuf {
    app_data.join("mcp").join("state")
}

fn record_path(app_data: &Path, name: &str) -> PathBuf {
    state_dir(app_data).join(format!("{name}.json"))
}

pub fn load(app_data: &Path, name: &str) -> Result<Record, String> {
    let path = record_path(app_data, name);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(Record::default());
        }
        Err(error) => return Err(format!("cannot read MCP state for {name}: {error}")),
    };
    let value = json::parse(&text).map_err(|e| format!("MCP state for {name} is corrupt: {e}"))?;
    Ok(from_json(&value))
}

pub fn save(app_data: &Path, name: &str, record: &Record) -> Result<(), String> {
    let path = record_path(app_data, name);
    crate::supervisor::paths::write_atomic(&path, &to_json(record).to_string())
        .map_err(|error| format!("cannot write MCP state for {name}: {error}"))
}

pub fn remove(app_data: &Path, name: &str) -> Result<(), String> {
    match std::fs::remove_file(record_path(app_data, name)) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("cannot remove MCP state for {name}: {error}")),
    }
}

fn set(items: &BTreeSet<String>) -> Json {
    Json::Array(items.iter().map(Json::string).collect())
}

fn to_json(record: &Record) -> Json {
    let tools = record
        .tools
        .iter()
        .map(|(name, digest)| (name.clone(), Json::string(digest)))
        .collect();
    Json::object(vec![
        ("consent_digest", Json::from(record.consent_digest.clone())),
        ("disabled", Json::from(record.disabled)),
        ("checked_at", Json::from(record.checked_at.clone())),
        (
            "check_passed",
            record.check_passed.map(Json::from).unwrap_or(Json::Null),
        ),
        ("check_error", Json::from(record.check_error.clone())),
        ("tools", Json::Object(tools)),
        ("parked", set(&record.parked)),
        ("tools_off", set(&record.tools_off)),
    ])
}

fn from_json(value: &Json) -> Record {
    let text = |key: &str| value.get(key).and_then(Json::as_str).map(str::to_string);
    let names = |key: &str| -> BTreeSet<String> {
        match value.get(key) {
            Some(Json::Array(items)) => items
                .iter()
                .filter_map(Json::as_str)
                .map(str::to_string)
                .collect(),
            _ => BTreeSet::new(),
        }
    };
    let tools = match value.get("tools") {
        Some(Json::Object(entries)) => entries
            .iter()
            .filter_map(|(k, v)| v.as_str().map(|d| (k.clone(), d.to_string())))
            .collect(),
        _ => BTreeMap::new(),
    };
    Record {
        consent_digest: text("consent_digest"),
        disabled: value
            .get("disabled")
            .and_then(Json::as_bool)
            .unwrap_or(false),
        checked_at: text("checked_at"),
        check_passed: value.get("check_passed").and_then(Json::as_bool),
        check_error: text("check_error"),
        tools,
        parked: names("parked"),
        tools_off: names("tools_off"),
    }
}

/// Digest of what a model is told about a tool: its name, description and
/// input schema. A server that silently changes any of them gets parked.
pub fn tool_digest(tool: &McpTool) -> String {
    let body = Json::object(vec![
        ("name", Json::string(&tool.name)),
        ("description", Json::from(tool.description.clone())),
        (
            "input_schema",
            tool.input_schema.clone().unwrap_or(Json::Null),
        ),
    ]);
    sha256_hex(body.to_string().as_bytes())
}

/// Fold a fresh listing into the record. The first listing is what the user
/// consented to; after that a tool whose digest moved is parked (keeping the
/// digest the user last accepted). Returns the tools parked by this listing.
pub fn apply_listing(record: &mut Record, tools: &[McpTool]) -> Vec<String> {
    let first = record.tools.is_empty() && record.check_passed != Some(true);
    let mut newly_parked = Vec::new();
    for tool in tools {
        let digest = tool_digest(tool);
        match record.tools.get(&tool.name) {
            None if first => {
                record.tools.insert(tool.name.clone(), digest);
            }
            Some(known) if *known == digest => {}
            _ => {
                if record.parked.insert(tool.name.clone()) {
                    newly_parked.push(tool.name.clone());
                }
            }
        }
    }
    newly_parked
}

/// Accept a parked tool's current schema.
pub fn accept_tool(record: &mut Record, tool: &McpTool) {
    record.parked.remove(&tool.name);
    record.tools_off.remove(&tool.name);
    record.tools.insert(tool.name.clone(), tool_digest(tool));
}

/// Why a tool may not be offered or called, if it may not.
pub fn tool_blocked(record: &Record, tool: &str) -> Option<&'static str> {
    if record.tools_off.contains(tool) {
        Some("switched off")
    } else if record.parked.contains(tool)
        || (!record.tools.is_empty() && !record.tools.contains_key(tool))
    {
        Some("changed or new since it was reviewed")
    } else {
        None
    }
}

pub fn state(config: &McpServerConfig, record: &Record, signed_in: bool) -> State {
    let verifying = VERIFYING
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .contains(&config.name);
    if record.disabled {
        State::Disabled
    } else if record.consent_digest.as_deref() == Some("") {
        State::NeedsConsent
    } else if !signed_in {
        State::NeedsSignIn
    } else if verifying {
        State::Verifying
    } else {
        match record.check_passed {
            None => State::Configured,
            Some(false) => State::Failed,
            Some(true) if record.parked.is_empty() => State::Ready,
            Some(true) => State::Degraded,
        }
    }
}

/// Refuse to start a server the user switched off or has not reviewed.
pub fn start_allowed(app_data: &Path, name: &str) -> Result<(), String> {
    let record = load(app_data, name)?;
    if record.disabled {
        return Err(format!("MCP server {name} is switched off"));
    }
    if record.consent_digest.as_deref() == Some("") {
        return Err(format!(
            "MCP server {name} needs review before it can start"
        ));
    }
    Ok(())
}

/// Single-flight guard for a check; dropping it ends the `verifying` state.
pub struct Verifying(String);

impl Verifying {
    pub fn begin(name: &str) -> Option<Self> {
        let mut set = VERIFYING.lock().unwrap_or_else(|p| p.into_inner());
        set.insert(name.to_string()).then(|| Self(name.to_string()))
    }
}

impl Drop for Verifying {
    fn drop(&mut self) {
        VERIFYING
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(&self.0);
    }
}

#[cfg(test)]
#[path = "lifecycle_tests.rs"]
mod tests;
