use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use hutch_policy::ActionClass;

use crate::json::{self, Json};
use crate::versions::MCP_CONFIG_VERSION;

#[derive(Clone, Debug)]
pub struct McpServerConfig {
    pub name: String,
    pub transport: String,
    pub command: String,
    pub args: Vec<String>,
    pub env: BTreeMap<String, String>,
    pub cwd: Option<String>,
    pub allowlist: Vec<String>,
    pub tool_classes: BTreeMap<String, ActionClass>,
    pub prices: BTreeMap<String, f64>,
}

impl McpServerConfig {
    pub fn class_for(&self, tool: &str) -> ActionClass {
        self.tool_classes
            .get(tool)
            .copied()
            .unwrap_or(ActionClass::Other)
    }

    pub fn price_for(&self, tool: &str) -> Option<f64> {
        self.prices.get(tool).copied()
    }

    pub fn allows(&self, tool: &str) -> bool {
        self.allowlist.iter().any(|allowed| allowed == tool)
    }

    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("name", Json::string(&self.name)),
            ("transport", Json::string(&self.transport)),
            ("command", Json::string(&self.command)),
            (
                "args",
                Json::Array(self.args.iter().map(Json::string).collect()),
            ),
            (
                "allowlist",
                Json::Array(self.allowlist.iter().map(Json::string).collect()),
            ),
            (
                "tool_classes",
                Json::Object(
                    self.tool_classes
                        .iter()
                        .map(|(tool, class)| (tool.clone(), Json::string(class.as_str())))
                        .collect(),
                ),
            ),
            (
                "prices",
                Json::Object(
                    self.prices
                        .iter()
                        .map(|(tool, price)| (tool.clone(), Json::from(*price)))
                        .collect(),
                ),
            ),
        ])
    }
}

pub fn servers_dir(app_data: &Path) -> PathBuf {
    app_data.join("mcp").join("servers")
}

pub fn server_path(app_data: &Path, name: &str) -> PathBuf {
    servers_dir(app_data).join(format!("{name}.json"))
}

pub fn validate_server_name(name: &str) -> Result<(), String> {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return Err("MCP server name must not be empty".to_string());
    };
    if !first.is_ascii_alphanumeric() {
        return Err(format!(
            "MCP server name {name} must start with a letter or digit"
        ));
    }
    if !chars.all(|value| value.is_ascii_alphanumeric() || value == '_' || value == '-') {
        return Err(format!(
            "MCP server name {name} may contain only letters, digits, '_' and '-'"
        ));
    }
    Ok(())
}

pub fn load_servers(app_data: &Path) -> Result<Vec<McpServerConfig>, String> {
    let directory = servers_dir(app_data);
    let entries = match std::fs::read_dir(&directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("cannot read {}: {error}", directory.display())),
    };
    let mut names: Vec<String> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().and_then(|value| value.to_str()) == Some("json"))
        .filter_map(|path| path.file_stem()?.to_str().map(str::to_string))
        .collect();
    names.sort();
    let mut servers = Vec::new();
    for name in names {
        let server = load_server(app_data, &name)?
            .ok_or_else(|| format!("MCP server config {name} disappeared"))?;
        servers.push(server);
    }
    Ok(servers)
}

pub fn load_server(app_data: &Path, name: &str) -> Result<Option<McpServerConfig>, String> {
    validate_server_name(name)?;
    let path = server_path(app_data, name);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("cannot read {}: {error}", path.display())),
    };
    let value = json::parse(&text)
        .map_err(|error| format!("invalid JSON in {}: {error}", path.display()))?;
    let config = parse_server(&value)?;
    if config.name != name {
        return Err(format!(
            "MCP config {} must be named after its server {}",
            path.display(),
            config.name
        ));
    }
    Ok(Some(config))
}

fn parse_server(value: &Json) -> Result<McpServerConfig, String> {
    let object = value
        .as_object()
        .ok_or_else(|| "MCP server config must be an object".to_string())?;
    for (key, _) in object {
        if !matches!(
            key.as_str(),
            "schema_version"
                | "name"
                | "transport"
                | "command"
                | "args"
                | "env"
                | "cwd"
                | "allowlist"
                | "tool_classes"
                | "prices"
        ) {
            return Err(format!("MCP server config: unknown field {key}"));
        }
    }
    match value.get("schema_version").and_then(Json::as_str) {
        Some(MCP_CONFIG_VERSION) => {}
        Some(other) => {
            return Err(format!(
                "MCP server config schema_version must be {MCP_CONFIG_VERSION}, got {other}"
            ));
        }
        None => return Err("MCP server config is missing schema_version".to_string()),
    }
    let name = required_string(value, "name")?;
    validate_server_name(&name)?;
    let transport = required_string(value, "transport")?;
    if transport != "stdio" {
        return Err(format!(
            "MCP server {name}: only stdio transport is supported"
        ));
    }
    let command = required_string(value, "command")?;
    let args = string_array(value, "args")?;
    let env = string_map(value, "env")?;
    let cwd = optional_string(value, "cwd")?;
    let allowlist = string_array(value, "allowlist")?;
    let tool_classes = class_map(value, &allowlist)?;
    let prices = price_map(value, &allowlist)?;
    Ok(McpServerConfig {
        name,
        transport,
        command,
        args,
        env,
        cwd,
        allowlist,
        tool_classes,
        prices,
    })
}

fn required_string(value: &Json, key: &str) -> Result<String, String> {
    match value.get(key).and_then(Json::as_str) {
        Some(text) if !text.trim().is_empty() => Ok(text.to_string()),
        _ => Err(format!(
            "MCP server config: {key} must be a non-empty string"
        )),
    }
}

fn optional_string(value: &Json, key: &str) -> Result<Option<String>, String> {
    match value.get(key) {
        None | Some(Json::Null) => Ok(None),
        Some(Json::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(format!("MCP server config: {key} must be a string")),
    }
}

fn string_array(value: &Json, key: &str) -> Result<Vec<String>, String> {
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
