use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use hutch_policy::ActionClass;

use crate::json::{self, Json};
use crate::versions::MCP_CONFIG_VERSION;

use super::config_parse::parse_server;

/// Per-MCP/per-tool permission tiers. They map to the policy action class used
/// for the tool call; external publish always maps to `Send` and parks for
/// human approval.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PermissionTier {
    AutoAllowRead,
    AutoAllowWorkspaceWrite,
    RequireApprovalExternalPublish,
}

impl PermissionTier {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "auto_allow_read" => Some(Self::AutoAllowRead),
            "auto_allow_workspace_write" => Some(Self::AutoAllowWorkspaceWrite),
            "require_approval_external_publish" => Some(Self::RequireApprovalExternalPublish),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::AutoAllowRead => "auto_allow_read",
            Self::AutoAllowWorkspaceWrite => "auto_allow_workspace_write",
            Self::RequireApprovalExternalPublish => "require_approval_external_publish",
        }
    }

    pub fn action_class(self) -> ActionClass {
        match self {
            Self::AutoAllowRead => ActionClass::Read,
            Self::AutoAllowWorkspaceWrite => ActionClass::Write,
            Self::RequireApprovalExternalPublish => ActionClass::Send,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ContentPolicy {
    pub images: bool,
    pub audio: bool,
}

impl Default for ContentPolicy {
    fn default() -> Self {
        Self {
            images: true,
            audio: true,
        }
    }
}

#[derive(Clone, Debug)]
pub struct McpServerConfig {
    pub name: String,
    pub transport: String,
    pub command: String,
    pub args: Vec<String>,
    pub env: BTreeMap<String, String>,
    pub cwd: Option<String>,
    pub url: Option<String>,
    pub source: Option<String>,
    pub version: Option<String>,
    pub sha256: Option<String>,
    pub description: Option<String>,
    pub license: Option<String>,
    pub preset: Option<String>,
    pub launch: String,
    pub idle_timeout_s: f64,
    pub connect_timeout_s: f64,
    pub tool_timeout_s: f64,
    pub max_output_bytes: usize,
    pub content: ContentPolicy,
    pub env_refs: BTreeMap<String, String>,
    pub header_refs: BTreeMap<String, String>,
    pub oauth_ref: Option<String>,
    /// Client id for a sign-in server that offers no dynamic registration.
    pub oauth_client_id: Option<String>,
    pub permission_tier: Option<PermissionTier>,
    pub tool_tiers: BTreeMap<String, PermissionTier>,
    pub allow_remote: bool,
    /// Admit private-network addresses (LAN, CGNAT, ULA). Metadata and
    /// link-local addresses stay refused.
    pub allow_private_network: bool,
    pub allowlist: Vec<String>,
    pub tool_classes: BTreeMap<String, ActionClass>,
    pub prices: BTreeMap<String, f64>,
}

impl McpServerConfig {
    /// Explicit permission tier for a tool, if configured per-tool or per-server.
    pub fn tier_for(&self, tool: &str) -> Option<PermissionTier> {
        self.tool_tiers.get(tool).copied().or(self.permission_tier)
    }

    /// Policy action class: an explicit tier wins, otherwise the configured
    /// `tool_classes` map, otherwise `Other`.
    pub fn class_for(&self, tool: &str) -> ActionClass {
        match self.tier_for(tool) {
            Some(tier) => tier.action_class(),
            None => self
                .tool_classes
                .get(tool)
                .copied()
                .unwrap_or(ActionClass::Other),
        }
    }

    pub fn price_for(&self, tool: &str) -> Option<f64> {
        self.prices.get(tool).copied()
    }

    pub fn allows(&self, tool: &str) -> bool {
        self.allowlist.iter().any(|allowed| allowed == tool)
    }

    pub fn is_http(&self) -> bool {
        matches!(self.transport.as_str(), "streamable_http" | "sse")
    }

    /// Every credential reference the server needs at spawn time.
    pub fn credential_refs(&self) -> Vec<String> {
        let mut refs: Vec<String> = self
            .env_refs
            .values()
            .chain(self.header_refs.values())
            .cloned()
            .collect();
        if let Some(reference) = &self.oauth_ref {
            refs.push(reference.clone());
        }
        refs.sort();
        refs.dedup();
        refs
    }

    /// Sanitized JSON: secret-bearing `env` values are never emitted.
    pub fn to_json(&self) -> Json {
        let mut fields = vec![
            ("name", Json::string(&self.name)),
            ("transport", Json::string(&self.transport)),
            ("command", Json::string(&self.command)),
            (
                "args",
                Json::Array(self.args.iter().map(Json::string).collect()),
            ),
            ("url", Json::from(self.url.clone())),
            ("cwd", Json::from(self.cwd.clone())),
            ("source", Json::from(self.source.clone())),
            ("version", Json::from(self.version.clone())),
            ("sha256", Json::from(self.sha256.clone())),
            ("description", Json::from(self.description.clone())),
            ("license", Json::from(self.license.clone())),
            ("preset", Json::from(self.preset.clone())),
        ];
        fields.extend(self.runtime_json());
        fields.extend(self.credentials_json());
        fields.extend(self.policy_json());
        Json::object(fields)
    }

    fn runtime_json(&self) -> Vec<(&'static str, Json)> {
        vec![
            ("launch", Json::string(&self.launch)),
            ("idle_timeout_s", Json::from(self.idle_timeout_s)),
            ("connect_timeout_s", Json::from(self.connect_timeout_s)),
            ("tool_timeout_s", Json::from(self.tool_timeout_s)),
            ("max_output_bytes", Json::from(self.max_output_bytes)),
            (
                "content",
                Json::object(vec![
                    ("images", Json::from(self.content.images)),
                    ("audio", Json::from(self.content.audio)),
                ]),
            ),
        ]
    }

    fn credentials_json(&self) -> Vec<(&'static str, Json)> {
        vec![
            ("env_refs", string_object(&self.env_refs)),
            ("header_refs", string_object(&self.header_refs)),
            ("oauth_ref", Json::from(self.oauth_ref.clone())),
        ]
    }

    fn policy_json(&self) -> Vec<(&'static str, Json)> {
        vec![
            (
                "permission_tier",
                Json::from(self.permission_tier.map(|tier| tier.as_str().to_string())),
            ),
            (
                "tool_tiers",
                Json::Object(
                    self.tool_tiers
                        .iter()
                        .map(|(tool, tier)| (tool.clone(), Json::string(tier.as_str())))
                        .collect(),
                ),
            ),
            ("oauth_client_id", Json::from(self.oauth_client_id.clone())),
            ("allow_remote", Json::from(self.allow_remote)),
            (
                "allow_private_network",
                Json::from(self.allow_private_network),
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
        ]
    }
}

fn string_object(map: &BTreeMap<String, String>) -> Json {
    Json::Object(
        map.iter()
            .map(|(key, value)| (key.clone(), Json::string(value)))
            .collect(),
    )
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

pub type ConfigReport = (Vec<McpServerConfig>, Vec<(String, String)>);

fn server_names(app_data: &Path) -> Result<Vec<String>, String> {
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
    Ok(names)
}

/// Every server config, failing on the first one that does not load.
pub fn load_servers(app_data: &Path) -> Result<Vec<McpServerConfig>, String> {
    let (servers, broken) = load_servers_report(app_data)?;
    match broken.into_iter().next() {
        Some((_, error)) => Err(error),
        None => Ok(servers),
    }
}

/// Every server config that loads, plus `(name, error)` for each that does
/// not, so one bad file does not hide the others.
pub fn load_servers_report(app_data: &Path) -> Result<ConfigReport, String> {
    let mut servers = Vec::new();
    let mut broken = Vec::new();
    for name in server_names(app_data)? {
        match load_server(app_data, &name) {
            Ok(Some(server)) => servers.push(server),
            Ok(None) => {}
            Err(error) => broken.push((name, error)),
        }
    }
    Ok((servers, broken))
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

pub(super) fn version() -> &'static str {
    MCP_CONFIG_VERSION
}
