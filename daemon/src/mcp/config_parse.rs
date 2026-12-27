//! Strict JSON parsing for `mcp/servers/<name>.json`.

use crate::json::Json;

use super::config::{McpServerConfig, validate_server_name, version};
use super::config_fields::{
    check_remote, optional_bool, optional_string, parse_launch, parse_policy, parse_refs,
    parse_runtime, parse_transport, required_string, string_array,
};

const FIELDS: &[&str] = &[
    "schema_version",
    "name",
    "transport",
    "command",
    "args",
    "env",
    "cwd",
    "url",
    "source",
    "version",
    "sha256",
    "description",
    "license",
    "preset",
    "launch",
    "idle_timeout_s",
    "connect_timeout_s",
    "tool_timeout_s",
    "max_output_bytes",
    "content",
    "env_refs",
    "header_refs",
    "oauth_ref",
    "oauth_client_id",
    "permission_tier",
    "tool_tiers",
    "permission_tiers",
    "allow_remote",
    "allow_private_network",
    "allowlist",
    "tool_classes",
    "prices",
];

pub(super) fn parse_server(value: &Json) -> Result<McpServerConfig, String> {
    let object = value
        .as_object()
        .ok_or_else(|| "MCP server config must be an object".to_string())?;
    for (key, _) in object {
        if !FIELDS.contains(&key.as_str()) {
            return Err(format!("MCP server config: unknown field {key}"));
        }
    }
    check_schema(value)?;
    let name = required_string(value, "name")?;
    validate_server_name(&name)?;
    let transport = required_string(value, "transport")?;
    if !matches!(transport.as_str(), "stdio" | "streamable_http" | "sse") {
        return Err(format!(
            "MCP server {name}: transport must be stdio, streamable_http or sse"
        ));
    }
    let (command, url) = parse_transport(value, &name, &transport)?;
    let allow_remote = optional_bool(value, "allow_remote", false)?;
    check_remote(&name, &url, allow_remote)?;
    let allow_private_network = optional_bool(value, "allow_private_network", false)?;
    let launch = parse_launch(value, &name)?;
    let allowlist = string_array(value, "allowlist")?;
    let policy = parse_policy(value, &name, &allowlist)?;
    let refs = parse_refs(value)?;
    let runtime = parse_runtime(value)?;
    Ok(McpServerConfig {
        name,
        transport,
        command,
        args: string_array(value, "args")?,
        env: string_map_checked(value)?,
        cwd: optional_string(value, "cwd")?,
        url,
        source: runtime.source,
        version: runtime.version,
        sha256: runtime.sha256,
        description: runtime.description,
        license: runtime.license,
        preset: runtime.preset,
        launch,
        idle_timeout_s: runtime.idle_timeout_s,
        connect_timeout_s: runtime.connect_timeout_s,
        tool_timeout_s: runtime.tool_timeout_s,
        max_output_bytes: runtime.max_output_bytes,
        content: runtime.content,
        env_refs: refs.env_refs,
        header_refs: refs.header_refs,
        oauth_ref: refs.oauth_ref,
        oauth_client_id: optional_string(value, "oauth_client_id")?,
        permission_tier: policy.permission_tier,
        tool_tiers: policy.tool_tiers,
        allow_remote,
        allow_private_network,
        allowlist,
        tool_classes: policy.tool_classes,
        prices: policy.prices,
    })
}

fn check_schema(value: &Json) -> Result<(), String> {
    match value.get("schema_version").and_then(Json::as_str) {
        Some(schema) if schema == version() => Ok(()),
        Some(other) => Err(format!(
            "MCP server config schema_version must be {}, got {other}",
            version()
        )),
        None => Err("MCP server config is missing schema_version".to_string()),
    }
}

fn string_map_checked(value: &Json) -> Result<std::collections::BTreeMap<String, String>, String> {
    let Some(item) = value.get("env") else {
        return Ok(std::collections::BTreeMap::new());
    };
    let entries = item
        .as_object()
        .ok_or_else(|| "MCP server config: env must be an object".to_string())?;
    entries
        .iter()
        .map(|(name, entry)| {
            let text = entry
                .as_str()
                .ok_or_else(|| format!("MCP server config: env.{name} must be a string"))?;
            Ok((name.clone(), text.to_string()))
        })
        .collect()
}
