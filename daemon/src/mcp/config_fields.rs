//! Field parsers and validators for MCP server configs.
use super::config::{ContentPolicy, PermissionTier};
use crate::json::Json;
use hutch_policy::ActionClass;
use std::collections::BTreeMap;
const DEFAULT_IDLE_TIMEOUT_S: f64 = 120.0;
const DEFAULT_CONNECT_TIMEOUT_S: f64 = 10.0;
const DEFAULT_TOOL_TIMEOUT_S: f64 = 30.0;
const DEFAULT_MAX_OUTPUT_BYTES: usize = 1024 * 1024;
pub(super) struct RuntimeFields {
    pub source: Option<String>,
    pub version: Option<String>,
    pub sha256: Option<String>,
    pub description: Option<String>,
    pub license: Option<String>,
    pub preset: Option<String>,
    pub idle_timeout_s: f64,
    pub connect_timeout_s: f64,
    pub tool_timeout_s: f64,
    pub max_output_bytes: usize,
    pub content: ContentPolicy,
}
pub(super) struct PolicyFields {
    pub tool_classes: BTreeMap<String, ActionClass>,
    pub prices: BTreeMap<String, f64>,
    pub tool_tiers: BTreeMap<String, PermissionTier>,
    pub permission_tier: Option<PermissionTier>,
}
pub(super) struct RefFields {
    pub env_refs: BTreeMap<String, String>,
    pub header_refs: BTreeMap<String, String>,
    pub oauth_ref: Option<String>,
}
pub(super) fn parse_transport(
    value: &Json,
    name: &str,
    transport: &str,
) -> Result<(String, Option<String>), String> {
    let url = optional_string(value, "url")?;
    if transport == "stdio" {
        let command = required_string(value, "command")?;
        if command.contains('\0') || command.trim().is_empty() {
            return Err(format!("MCP server {name}: command is malformed"));
        }
        return Ok((command, url));
    }
    let url = url
        .clone()
        .ok_or_else(|| format!("MCP server {name}: {transport} transport requires url"))?;
    validate_url(name, &url)?;
    Ok((
        optional_string(value, "command")?.unwrap_or_default(),
        Some(url),
    ))
}
pub(super) fn parse_launch(value: &Json, name: &str) -> Result<String, String> {
    let launch = optional_string(value, "launch")?.unwrap_or_else(|| "on_demand".to_string());
    if launch != "on_demand" {
        return Err(format!(
            "MCP server {name}: launch must be on_demand (no server starts at daemon boot)"
        ));
    }
    Ok(launch)
}
pub(super) fn parse_runtime(value: &Json) -> Result<RuntimeFields, String> {
    Ok(RuntimeFields {
        source: optional_string(value, "source")?,
        version: optional_string(value, "version")?,
        sha256: optional_string(value, "sha256")?,
        description: optional_string(value, "description")?,
        license: optional_string(value, "license")?,
        preset: optional_string(value, "preset")?,
        idle_timeout_s: optional_number(value, "idle_timeout_s", DEFAULT_IDLE_TIMEOUT_S)?,
        connect_timeout_s: optional_number(value, "connect_timeout_s", DEFAULT_CONNECT_TIMEOUT_S)?,
        tool_timeout_s: optional_number(value, "tool_timeout_s", DEFAULT_TOOL_TIMEOUT_S)?,
        max_output_bytes: optional_usize(value, "max_output_bytes", DEFAULT_MAX_OUTPUT_BYTES)?,
        content: content_policy(value)?,
    })
}
pub(super) fn parse_policy(
    value: &Json,
    name: &str,
    allowlist: &[String],
) -> Result<PolicyFields, String> {
    let tool_classes = class_map(value, allowlist)?;
    let prices = price_map(value, allowlist)?;
    let mut tool_tiers = tier_map(value, "tool_tiers", allowlist)?;
    for (tool, tier) in tier_map(value, "permission_tiers", allowlist)? {
        if tool_tiers.insert(tool.clone(), tier).is_some() {
            return Err(format!(
                "MCP server {name}: tool {tool} has two permission tier entries"
            ));
        }
    }
    let permission_tier = match optional_string(value, "permission_tier")? {
        Some(text) => Some(parse_tier(&text)?),
        None => None,
    };
    Ok(PolicyFields {
        tool_classes,
        prices,
        tool_tiers,
        permission_tier,
    })
}

pub(super) fn parse_refs(value: &Json) -> Result<RefFields, String> {
    let env_refs = ref_map(value, "env_refs", true)?;
    let header_refs = ref_map(value, "header_refs", false)?;
    let oauth_ref = optional_string(value, "oauth_ref")?;
    if let Some(reference) = &oauth_ref {
        validate_ref(reference)?;
    }
    Ok(RefFields {
        env_refs,
        header_refs,
        oauth_ref,
    })
}

pub(super) fn check_remote(
    name: &str,
    url: &Option<String>,
    allow_remote: bool,
) -> Result<(), String> {
    let Some(url) = url else {
        return Ok(());
    };
    if is_loopback_url(url) {
        return Ok(());
    }
    if !allow_remote {
        return Err(format!(
            "MCP server {name}: remote endpoint requires allow_remote=true"
        ));
    }
    if !url.starts_with("https://") {
        return Err(format!(
            "MCP server {name}: a remote endpoint must use https"
        ));
    }
    Ok(())
}

pub(super) fn validate_url(name: &str, url: &str) -> Result<(), String> {
    let rest = url
        .strip_prefix("http://")
        .or_else(|| url.strip_prefix("https://"))
        .ok_or_else(|| format!("MCP server {name}: url must be http:// or https://"))?;
    if rest.is_empty() || rest.contains('\0') || rest.contains(char::is_whitespace) {
        return Err(format!("MCP server {name}: url is malformed"));
    }
    Ok(())
}

fn is_loopback_url(url: &str) -> bool {
    let rest = url.split_once("://").map(|(_, rest)| rest).unwrap_or(url);
    let authority = rest.split('/').next().unwrap_or(rest);
    let host = match authority.rsplit_once(':') {
        Some((host, port)) if !port.is_empty() && port.chars().all(|c| c.is_ascii_digit()) => host,
        _ => authority,
    };
    matches!(host, "127.0.0.1" | "localhost" | "::1" | "[::1]")
}

pub(super) fn required_string(value: &Json, key: &str) -> Result<String, String> {
    match value.get(key).and_then(Json::as_str) {
        Some(text) if !text.trim().is_empty() => Ok(text.to_string()),
        _ => Err(format!(
            "MCP server config: {key} must be a non-empty string"
        )),
    }
}

pub(super) fn optional_string(value: &Json, key: &str) -> Result<Option<String>, String> {
    match value.get(key) {
        None | Some(Json::Null) => Ok(None),
        Some(Json::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(format!("MCP server config: {key} must be a string")),
    }
}

pub(super) fn optional_bool(value: &Json, key: &str, default: bool) -> Result<bool, String> {
    match value.get(key) {
        None | Some(Json::Null) => Ok(default),
        Some(item) => item
            .as_bool()
            .ok_or_else(|| format!("MCP server config: {key} must be a boolean")),
    }
}

fn optional_number(value: &Json, key: &str, default: f64) -> Result<f64, String> {
    let number = match value.get(key) {
        None | Some(Json::Null) => return Ok(default),
        Some(item) => item
            .as_f64()
            .ok_or_else(|| format!("MCP server config: {key} must be a number"))?,
    };
    if !number.is_finite() || number <= 0.0 {
        return Err(format!(
            "MCP server config: {key} must be a positive number"
        ));
    }
    Ok(number)
}

fn optional_usize(value: &Json, key: &str, default: usize) -> Result<usize, String> {
    let number = match value.get(key) {
        None | Some(Json::Null) => return Ok(default),
        Some(item) => item
            .as_u64()
            .ok_or_else(|| format!("MCP server config: {key} must be a positive integer"))?,
    };
    if number == 0 || number > (64 * 1024 * 1024) {
        return Err(format!(
            "MCP server config: {key} must be between 1 and 64 MiB"
        ));
    }
    Ok(number as usize)
}

fn content_policy(value: &Json) -> Result<ContentPolicy, String> {
    let Some(item) = value.get("content") else {
        return Ok(ContentPolicy::default());
    };
    let entries = item
        .as_object()
        .ok_or_else(|| "MCP server config: content must be an object".to_string())?;
    for (key, _) in entries {
        if !matches!(key.as_str(), "images" | "audio") {
            return Err(format!("MCP server config: unknown content field {key}"));
        }
    }
    Ok(ContentPolicy {
        images: optional_bool(item, "images", true)?,
        audio: optional_bool(item, "audio", true)?,
    })
}

pub(super) fn string_array(value: &Json, key: &str) -> Result<Vec<String>, String> {
    let Some(item) = value.get(key) else {
        return Ok(Vec::new());
    };
    let items = item
        .as_array()
        .ok_or_else(|| format!("MCP server config: {key} must be an array"))?;
    let values: Vec<String> = items
        .iter()
        .map(|entry| {
            entry
                .as_str()
                .map(str::to_string)
                .ok_or_else(|| format!("MCP server config: {key} items must be strings"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut seen = std::collections::BTreeSet::new();
    for value in &values {
        if !seen.insert(value.as_str()) {
            return Err(format!("MCP server config: {key} repeats {value}"));
        }
    }
    if values.iter().any(|entry| entry.trim().is_empty()) {
        return Err(format!("MCP server config: {key} has an empty item"));
    }
    Ok(values)
}

fn string_map(value: &Json, key: &str) -> Result<BTreeMap<String, String>, String> {
    let Some(item) = value.get(key) else {
        return Ok(BTreeMap::new());
    };
    let entries = item
        .as_object()
        .ok_or_else(|| format!("MCP server config: {key} must be an object"))?;
    entries
        .iter()
        .map(|(name, entry)| {
            let text = entry
                .as_str()
                .ok_or_else(|| format!("MCP server config: {key}.{name} must be a string"))?;
            Ok((name.clone(), text.to_string()))
        })
        .collect()
}

fn ref_map(value: &Json, key: &str, env_names: bool) -> Result<BTreeMap<String, String>, String> {
    let map = string_map(value, key)?;
    for (name, reference) in &map {
        if env_names && !valid_env_name(name) {
            return Err(format!(
                "MCP server config: {key}.{name} is not a valid environment name"
            ));
        }
        if !env_names && (name.is_empty() || name.contains(['\r', '\n', ':'])) {
            return Err(format!(
                "MCP server config: {key} has an invalid header name"
            ));
        }
        validate_ref(reference)?;
    }
    Ok(map)
}

fn validate_ref(reference: &str) -> Result<(), String> {
    crate::provider::credentials::SecretRequest::new("mcp_credential.resolve", reference, None)
        .map(|_| ())
        .map_err(|error| format!("MCP server config: {error}"))
}

fn valid_env_name(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_ascii_alphabetic() || first == '_')
        && chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
}

fn parse_tier(text: &str) -> Result<PermissionTier, String> {
    PermissionTier::parse(text)
        .ok_or_else(|| format!("MCP server config: unknown permission tier {text}"))
}

fn tier_map(
    value: &Json,
    key: &str,
    allowlist: &[String],
) -> Result<BTreeMap<String, PermissionTier>, String> {
    let Some(item) = value.get(key) else {
        return Ok(BTreeMap::new());
    };
    let entries = item
        .as_object()
        .ok_or_else(|| format!("MCP server config: {key} must be an object"))?;
    let mut map = BTreeMap::new();
    for (tool, tier) in entries {
        if !allowlist.iter().any(|allowed| allowed == tool) {
            return Err(format!(
                "MCP server config: {key} names {tool} outside the allowlist"
            ));
        }
        let text = tier
            .as_str()
            .ok_or_else(|| format!("MCP server config: {key}.{tool} must be a string"))?;
        map.insert(tool.clone(), parse_tier(text)?);
    }
    Ok(map)
}

fn class_map(value: &Json, allowlist: &[String]) -> Result<BTreeMap<String, ActionClass>, String> {
    let Some(item) = value.get("tool_classes") else {
        return Ok(BTreeMap::new());
    };
    let entries = item
        .as_object()
        .ok_or_else(|| "MCP server config: tool_classes must be an object".to_string())?;
    let mut map = BTreeMap::new();
    for (tool, class) in entries {
        if !allowlist.iter().any(|allowed| allowed == tool) {
            return Err(format!(
                "MCP server config: tool_classes names {tool} outside the allowlist"
            ));
        }
        let text = class
            .as_str()
            .ok_or_else(|| format!("MCP server config: tool_classes.{tool} must be a string"))?;
        let parsed = ActionClass::parse(text)
            .ok_or_else(|| format!("MCP server config: unknown class {text}"))?;
        map.insert(tool.clone(), parsed);
    }
    Ok(map)
}

fn price_map(value: &Json, allowlist: &[String]) -> Result<BTreeMap<String, f64>, String> {
    let Some(item) = value.get("prices") else {
        return Ok(BTreeMap::new());
    };
    let entries = item
        .as_object()
        .ok_or_else(|| "MCP server config: prices must be an object".to_string())?;
    let mut map = BTreeMap::new();
    for (tool, price) in entries {
        if !allowlist.iter().any(|allowed| allowed == tool) {
            return Err(format!(
                "MCP server config: prices names {tool} outside the allowlist"
            ));
        }
        let amount = price
            .as_f64()
            .filter(|value| value.is_finite() && *value >= 0.0)
            .ok_or_else(|| {
                format!("MCP server config: prices.{tool} must be a non-negative number")
            })?;
        map.insert(tool.clone(), amount);
    }
    Ok(map)
}
