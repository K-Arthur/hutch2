//! MCP host: lazy-supervised stdio, Streamable HTTP and SSE clients, per-server
//! allowlists, permission tiers, secret injection/redaction and multimodal
//! content normalization.

pub mod config;
mod config_fields;
mod config_parse;
pub mod connection;
pub mod content;
pub mod host;
pub mod http_client;
mod http_raw;
mod http_tls;
pub mod import;
pub mod inspect;
pub mod install;
pub mod lifecycle;
pub mod local;
pub mod logs;
pub mod net_guard;
pub mod oauth;
pub mod presets;
mod process;
pub mod protocol;
pub mod registry;
mod registry_ops;
mod registry_view;
mod secret_shape;
mod sse;
pub mod stdio_env;
mod supervision;
pub mod version;

pub use config::{
    ContentPolicy, McpServerConfig, PermissionTier, load_server, load_servers, server_path,
    servers_dir, validate_server_name,
};
pub use content::{McpCallResult, SavedArtifact};
pub use host::{call_tool, call_tool_via, canonical_name, offered_tools, offered_tools_via};
pub use presets::{
    InstallOptions, find as find_preset, install as install_preset, list_json as presets_json,
};
pub use protocol::{McpClient, McpTool};
pub use registry::McpRegistry;
