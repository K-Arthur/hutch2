//! Adding, replacing and removing a server config. Adding needs the consent
//! digest of the preview the user reviewed: any change between review and
//! install (a different program on PATH, other arguments, another address)
//! changes the digest and the install is refused with the fresh preview.
//! Writes are atomic, and a new server starts `configured`, never `ready`.

use std::path::Path;

use crate::json::Json;

use super::config::{McpServerConfig, load_server, server_path};
use super::config_parse::parse_server;
use super::inspect::{Preview, inspect};
use super::lifecycle::{self, Record};

/// Removes one credential reference from the store; `Ok(true)` if it was there.
pub type Forget<'a> = &'a dyn Fn(&str) -> Result<bool, String>;

#[derive(Debug)]
pub struct Refused {
    pub status: u16,
    pub code: &'static str,
    pub message: String,
    pub preview: Option<Json>,
}

impl Refused {
    fn new(status: u16, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            status,
            code,
            message: message.into(),
            preview: None,
        }
    }

    fn with(mut self, preview: &Preview) -> Self {
        self.preview = Some(preview.json.clone());
        self
    }
}

/// Parse a submitted config. Validation errors fail closed.
pub fn parse_config(value: &Json) -> Result<McpServerConfig, Refused> {
    parse_server(value).map_err(|error| Refused::new(400, "invalid_config", error))
}

pub fn preview(app_data: &Path, value: &Json) -> Result<Json, Refused> {
    let config = parse_config(value)?;
    Ok(inspect(app_data, &config).json)
}

/// The preview of a saved server, for the review of an imported one.
pub fn preview_saved(app_data: &Path, name: &str) -> Result<Json, Refused> {
    let config = load_server(app_data, name)
        .map_err(|error| Refused::new(400, "invalid_config", error))?
        .ok_or_else(|| Refused::new(404, "unknown_mcp_server", format!("unknown {name}")))?;
    Ok(inspect(app_data, &config).json)
}

/// Write `config` after checking it against the digest the user consented to.
pub fn add(
    app_data: &Path,
    value: &Json,
    consent_digest: Option<&str>,
    replace: bool,
) -> Result<McpServerConfig, Refused> {
    let config = parse_config(value)?;
    let preview = inspect(app_data, &config);
    if !preview.refusals.is_empty() {
        let list = preview.refusals.join(", ");
        return Err(Refused::new(422, "refused", format!("refused: {list}")).with(&preview));
    }
    if consent_digest != Some(preview.digest.as_str()) {
        let message = "the config differs from the one reviewed; review it again";
        return Err(Refused::new(409, "consent_mismatch", message).with(&preview));
    }
    let path = server_path(app_data, &config.name);
    if path.exists() && !replace {
        let message = format!("MCP server {} already exists", config.name);
        return Err(Refused::new(409, "mcp_server_exists", message).with(&preview));
    }
    crate::supervisor::paths::write_atomic(&path, &value.to_string())
        .map_err(|e| Refused::new(500, "write_failed", format!("cannot save config: {e}")))?;
    // A replacement keeps the reviewed tool digests, so a tool the new
    // config changes is parked at the next check instead of trusted.
    let previous = lifecycle::load(app_data, &config.name).unwrap_or_default();
    let record = Record {
        consent_digest: Some(preview.digest),
        tools: previous.tools,
        parked: previous.parked,
        tools_off: previous.tools_off,
        ..Record::default()
    };
    lifecycle::save(app_data, &config.name, &record)
        .map_err(|error| Refused::new(500, "write_failed", error))?;
    Ok(config)
}

/// Record consent for a server written without it (an import), after the user
/// reviewed its current preview.
pub fn consent(app_data: &Path, name: &str, digest: &str) -> Result<Json, Refused> {
    let config = load_server(app_data, name)
        .map_err(|error| Refused::new(400, "invalid_config", error))?
        .ok_or_else(|| Refused::new(404, "unknown_mcp_server", format!("unknown {name}")))?;
    let preview = inspect(app_data, &config);
    if !preview.refusals.is_empty() {
        let list = preview.refusals.join(", ");
        return Err(Refused::new(422, "refused", format!("refused: {list}")).with(&preview));
    }
    if digest != preview.digest {
        let message = "the config differs from the one reviewed; review it again";
        return Err(Refused::new(409, "consent_mismatch", message).with(&preview));
    }
    let mut record =
        lifecycle::load(app_data, name).map_err(|e| Refused::new(500, "state_failed", e))?;
    record.consent_digest = Some(preview.digest);
    lifecycle::save(app_data, name, &record)
        .map_err(|error| Refused::new(500, "write_failed", error))?;
    Ok(Json::object(vec![
        ("name", Json::string(name)),
        ("state", Json::string("configured")),
    ]))
}

/// Replace which tools a server may offer (`allowlist`) and how each is
/// classed for policy (`tool_classes`). The user's change is their consent to
/// it, so a consented server's digest follows the new config; an imported
/// server still needs its review.
pub fn set_grants(app_data: &Path, name: &str, grants: &Json) -> Result<Json, Refused> {
    let path = server_path(app_data, name);
    let text = std::fs::read_to_string(&path)
        .map_err(|_| Refused::new(404, "unknown_mcp_server", format!("unknown {name}")))?;
    let mut value = crate::json::parse(&text)
        .map_err(|e| Refused::new(400, "invalid_config", e.to_string()))?;
    let Json::Object(entries) = &mut value else {
        return Err(Refused::new(
            400,
            "invalid_config",
            "config is not an object",
        ));
    };
    for key in ["allowlist", "tool_classes"] {
        let replacement = grants
            .get(key)
            .cloned()
            .ok_or_else(|| Refused::new(400, "bad_request", format!("{key} is required")))?;
        entries.retain(|(existing, _)| existing != key);
        entries.push((key.to_string(), replacement));
    }
    let config = parse_config(&value)?;
    crate::supervisor::paths::write_atomic(&path, &value.to_string())
        .map_err(|e| Refused::new(500, "write_failed", format!("cannot save config: {e}")))?;
    let mut record =
        lifecycle::load(app_data, name).map_err(|e| Refused::new(500, "state_failed", e))?;
    if record
        .consent_digest
        .as_deref()
        .is_some_and(|d| !d.is_empty())
    {
        record.consent_digest = Some(inspect(app_data, &config).digest);
        lifecycle::save(app_data, name, &record)
            .map_err(|error| Refused::new(500, "write_failed", error))?;
    }
    Ok(Json::object(vec![
        ("name", Json::string(name)),
        (
            "allowlist",
            grants.get("allowlist").cloned().unwrap_or(Json::Null),
        ),
    ]))
}

/// Remove a server's config and state. Credentials are removed only when
/// asked, and only the references this config names.
pub fn remove(app_data: &Path, name: &str, forget: Option<Forget<'_>>) -> Result<Json, Refused> {
    let config = load_server(app_data, name)
        .map_err(|error| Refused::new(400, "invalid_config", error))?
        .ok_or_else(|| Refused::new(404, "unknown_mcp_server", format!("unknown {name}")))?;
    let mut forgotten = Vec::new();
    if let Some(forget) = forget {
        for reference in config.credential_refs() {
            if forget(&reference).map_err(|e| Refused::new(502, "credential_store_failed", e))? {
                forgotten.push(Json::string(&reference));
            }
        }
    }
    std::fs::remove_file(server_path(app_data, name))
        .map_err(|e| Refused::new(500, "remove_failed", format!("cannot remove config: {e}")))?;
    lifecycle::remove(app_data, name).map_err(|e| Refused::new(500, "remove_failed", e))?;
    Ok(Json::object(vec![
        ("name", Json::string(name)),
        ("removed", Json::from(true)),
        ("credentials_removed", Json::Array(forgotten)),
    ]))
}

#[cfg(test)]
#[path = "install_tests.rs"]
mod tests;
