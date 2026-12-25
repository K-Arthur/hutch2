//! Curated GitHub MCP presets from `AUTONOMOUS_CREATOR_ADR.md` section 4.
//!
//! Presets are metadata templates only: installing writes a config file and
//! never spawns a process or runs a package manager. Every publish tool is
//! tiered `require_approval_external_publish`; credentials are referenced by
//! keychain/env refs, never stored in config. The built-in `local-dry-run`
//! preset uses Hutch's own zero-auth stdio server (`hutch-daemon mcp-local`).

use std::path::Path;

use crate::json::Json;

use super::config::{load_server, server_path, validate_server_name};

mod generative;
mod media;
mod publish;

pub struct McpPreset {
    pub id: &'static str,
    pub aliases: &'static [&'static str],
    pub name: &'static str,
    pub category: &'static str,
    pub description: &'static str,
    pub source: &'static str,
    pub version: &'static str,
    pub license: &'static str,
    pub transport: &'static str,
    pub command: &'static str,
    pub args: &'static [&'static str],
    pub url: Option<&'static str>,
    pub env_refs: &'static [(&'static str, &'static str)],
    pub header_refs: &'static [(&'static str, &'static str)],
    pub oauth_ref: Option<&'static str>,
    pub allowlist: &'static [(&'static str, &'static str)],
    pub tool_tiers: &'static [(&'static str, &'static str)],
    pub prices: &'static [(&'static str, f64)],
    pub idle_timeout_s: f64,
    pub tool_timeout_s: f64,
    pub content_audio: bool,
    pub requires_auth: bool,
    pub notes: &'static str,
    pub default_server: &'static str,
}

pub fn presets() -> Vec<&'static McpPreset> {
    media::PRESETS
        .iter()
        .chain(publish::PRESETS.iter())
        .chain(generative::PRESETS.iter())
        .collect()
}

pub fn find(id: &str) -> Option<&'static McpPreset> {
    presets()
        .into_iter()
        .find(|preset| preset.id == id || preset.aliases.contains(&id))
}

pub fn preset_json(preset: &McpPreset) -> Json {
    Json::object(vec![
        ("id", Json::string(preset.id)),
        (
            "aliases",
            Json::Array(
                preset
                    .aliases
                    .iter()
                    .map(|value| Json::string(*value))
                    .collect(),
            ),
        ),
        ("name", Json::string(preset.name)),
        ("category", Json::string(preset.category)),
        ("description", Json::string(preset.description)),
        ("source", Json::string(preset.source)),
        ("version", Json::string(preset.version)),
        ("license", Json::string(preset.license)),
        ("transport", Json::string(preset.transport)),
        ("command", Json::string(preset.command)),
        (
            "args",
            Json::Array(
                preset
                    .args
                    .iter()
                    .map(|value| Json::string(*value))
                    .collect(),
            ),
        ),
        ("requires_auth", Json::from(preset.requires_auth)),
        ("notes", Json::string(preset.notes)),
        ("default_server", Json::string(preset.default_server)),
        ("content_audio", Json::from(preset.content_audio)),
        (
            "allowlist",
            Json::Array(
                preset
                    .allowlist
                    .iter()
                    .map(|(tool, _)| Json::string(*tool))
                    .collect(),
            ),
        ),
        (
            "tool_tiers",
            Json::Object(
                preset
                    .tool_tiers
                    .iter()
                    .map(|(tool, tier)| ((*tool).to_string(), Json::string(*tier)))
                    .collect(),
            ),
        ),
    ])
}

pub fn list_json() -> Json {
    Json::Array(presets().into_iter().map(preset_json).collect())
}

#[derive(Default)]
pub struct InstallOptions {
    pub server_name: Option<String>,
    pub force: bool,
    pub command_override: Option<String>,
}

/// Install one preset as `<app-data>/mcp/servers/<name>.json`. No process is
/// spawned and no package manager runs; the written config is validated before
/// returning.
pub fn install(app_data: &Path, id: &str, options: &InstallOptions) -> Result<Json, String> {
    let preset = find(id).ok_or_else(|| format!("unknown MCP preset {id}"))?;
    let server_name = options
        .server_name
        .clone()
        .unwrap_or_else(|| preset.default_server.to_string());
    validate_server_name(&server_name)?;
    let path = server_path(app_data, &server_name);
    if path.exists() && !options.force {
        return Err(format!(
            "MCP server {server_name} already exists; pass --force to replace it"
        ));
    }
    let command = if preset.id == "local-dry-run" {
        local_command(options)
    } else {
        preset.command.to_string()
    };
    let body = install_body(preset, &server_name, &command);
    crate::supervisor::paths::write_atomic(&path, &body.to_string())
        .map_err(|error| format!("cannot write {}: {error}", path.display()))?;
    let loaded = match load_server(app_data, &server_name) {
        Ok(Some(config)) => config,
        Ok(None) => return Err(format!("written MCP preset {server_name} disappeared")),
        Err(error) => {
            let _ = std::fs::remove_file(&path);
            return Err(format!("written MCP preset failed validation: {error}"));
        }
    };
    Ok(Json::object(vec![
        ("preset", Json::string(preset.id)),
        ("server", Json::string(&server_name)),
        ("path", Json::string(path.to_string_lossy())),
        ("config", loaded.to_json()),
        (
            "next",
            Json::string("Review and allow its tools; the server starts lazily on first use."),
        ),
    ]))
}

fn local_command(options: &InstallOptions) -> String {
    if let Some(command) = &options.command_override
        && !command.trim().is_empty()
    {
        return command.clone();
    }
    if let Ok(command) = std::env::var("HUTCH_DAEMON_BIN")
        && !command.trim().is_empty()
    {
        return command;
    }
    match std::env::current_exe() {
        Ok(path)
            if path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("hutch-daemon")) =>
        {
            path.to_string_lossy().to_string()
        }
        _ => "hutch-daemon".to_string(),
    }
}

fn install_body(preset: &McpPreset, server_name: &str, command: &str) -> Json {
    let mut fields = base_install_fields(preset, server_name, command);
    fields.extend(preset_maps(preset));
    if let Some(url) = preset.url {
        fields.push(("url", Json::string(url)));
    }
    if let Some(reference) = preset.oauth_ref {
        fields.push(("oauth_ref", Json::string(reference)));
    }
    Json::object(fields)
}

fn base_install_fields(
    preset: &McpPreset,
    server_name: &str,
    command: &str,
) -> Vec<(&'static str, Json)> {
    vec![
        (
            "schema_version",
            Json::string(crate::versions::MCP_CONFIG_VERSION),
        ),
        ("name", Json::string(server_name)),
        ("transport", Json::string(preset.transport)),
        ("command", Json::string(command)),
        (
            "args",
            Json::Array(
                preset
                    .args
                    .iter()
                    .map(|value| Json::string(*value))
                    .collect(),
            ),
        ),
        ("source", Json::string(preset.source)),
        ("version", Json::string(preset.version)),
        ("license", Json::string(preset.license)),
        ("description", Json::string(preset.description)),
        ("preset", Json::string(preset.id)),
        ("launch", Json::string("on_demand")),
        ("idle_timeout_s", Json::from(preset.idle_timeout_s)),
        ("connect_timeout_s", Json::from(10.0)),
        ("tool_timeout_s", Json::from(preset.tool_timeout_s)),
        ("max_output_bytes", Json::from(1024 * 1024)),
        (
            "content",
            Json::object(vec![
                ("images", Json::from(true)),
                ("audio", Json::from(preset.content_audio)),
            ]),
        ),
    ]
}

fn preset_maps(preset: &McpPreset) -> Vec<(&'static str, Json)> {
    vec![
        ("env_refs", pairs_object(preset.env_refs)),
        ("header_refs", pairs_object(preset.header_refs)),
        (
            "allowlist",
            Json::Array(
                preset
                    .allowlist
                    .iter()
                    .map(|(tool, _)| Json::string(*tool))
                    .collect(),
            ),
        ),
        ("tool_classes", pairs_object(preset.allowlist)),
        ("tool_tiers", pairs_object(preset.tool_tiers)),
        ("prices", prices_object(preset.prices)),
        ("allow_remote", Json::from(false)),
    ]
}

fn pairs_object(pairs: &[(&str, &str)]) -> Json {
    Json::Object(
        pairs
            .iter()
            .map(|(key, value)| ((*key).to_string(), Json::string(*value)))
            .collect(),
    )
}

fn prices_object(pairs: &[(&str, f64)]) -> Json {
    Json::Object(
        pairs
            .iter()
            .map(|(key, price)| ((*key).to_string(), Json::from(*price)))
            .collect(),
    )
}
