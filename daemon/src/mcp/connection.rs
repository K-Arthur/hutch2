use crate::json::Json;

use super::content::{McpCallResult, ParseOptions};
use super::http_client::HttpMcpClient;
use super::protocol::{McpClient, McpTool};

/// Both clients are boxed: a stdio client holds a `Child`, which is much larger
/// on Windows than on Unix, so leaving it inline trips `large_enum_variant` there.
pub enum McpConnection {
    Stdio(Box<McpClient>),
    Http(Box<HttpMcpClient>),
}

impl McpConnection {
    pub fn initialize(&mut self) -> Result<Json, String> {
        match self {
            Self::Stdio(client) => client.initialize(),
            Self::Http(client) => client.initialize(),
        }
    }

    pub fn list_tools(&mut self) -> Result<Vec<McpTool>, String> {
        match self {
            Self::Stdio(client) => client.list_tools(),
            Self::Http(client) => client.list_tools(),
        }
    }

    pub fn call_tool_with(
        &mut self,
        name: &str,
        arguments: Json,
        opts: &ParseOptions<'_>,
    ) -> Result<McpCallResult, String> {
        match self {
            Self::Stdio(client) => client.call_tool_with(name, arguments, opts),
            Self::Http(client) => client.call_tool_with(name, arguments, opts),
        }
    }

    pub fn close(&mut self) {
        match self {
            Self::Stdio(client) => client.close(),
            Self::Http(client) => client.close(),
        }
    }

    pub fn pid(&self) -> Option<u32> {
        match self {
            Self::Stdio(client) => Some(client.pid()),
            Self::Http(_) => None,
        }
    }
}
