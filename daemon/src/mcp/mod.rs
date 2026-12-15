//! MCP host: configured servers connected directly over newline-delimited
//! JSON-RPC stdio, per-server tool allowlists, and policy-gated tool calls.

pub mod config;
pub mod host;
pub mod protocol;

pub use config::{
    McpServerConfig, load_server, load_servers, server_path, servers_dir, validate_server_name,
};
pub use host::{call_tool, canonical_name, offered_tools};
pub use protocol::{McpCallResult, McpClient, McpTool};
