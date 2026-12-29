//! The agent tool bridge: how an assistant's run reaches Hutch's media and
//! Studio tools.
//!
//! ZeroClaw starts one stdio MCP server per session from its own config. That
//! server is `hutch-daemon agent-bridge`, a thin relay to the daemon. The daemon
//! decides everything: which tools the run is offered, whether each call may
//! happen (the same policy gate as any other action, with the full arguments),
//! and what goes in the transcript. The relay holds no daemon token; it holds a
//! bootstrap token from its environment that can only claim the one session
//! Hutch is opening, and the session token that claim returns names one run.

mod call;
mod catalog;
mod registry;
mod rpc;
#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

pub use catalog::{
    BridgeTool, Origin, PERSON_ONLY, SKILL_TOOL_NAMES, action_tool, is_person_only,
    offered_for_bot, parse_catalog, policy_class, skill_tools,
};
pub use registry::{APP_DATA_ENV, BOOTSTRAP_ENV, Grant, Refusal, Registry, SlotGuard};
pub use rpc::{Context, Reply, Runner, handle};

/// The MCP server name in ZeroClaw's config.
pub const SERVER_NAME: &str = "hutch";
/// How ZeroClaw names a bridge tool in a permission request.
pub const AGENT_PREFIX: &str = "hutch__";
/// How the policy layer and an assistant's tool list name a bridge tool.
pub const ACTION_PREFIX: &str = "hutch.";

/// Where the relay finds the daemon: a file in the state folder with the
/// loopback address. The address is not a secret; the relay still needs its
/// bootstrap token to be let in.
pub fn address_path(app_data: &Path) -> PathBuf {
    crate::supervisor::paths::state_dir(app_data).join("agent-bridge.addr")
}

pub fn publish_address(app_data: &Path, port: u16) -> std::io::Result<()> {
    let path = address_path(app_data);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, format!("127.0.0.1:{port}\n"))
}

pub fn read_address(app_data: &Path) -> Result<String, String> {
    let path = address_path(app_data);
    std::fs::read_to_string(&path)
        .map(|text| text.trim().to_string())
        .map_err(|error| format!("cannot read {}: {error}", path.display()))
}

/// Every tool an agent could ever be offered. Built once from the two catalogs.
pub fn catalog() -> &'static [BridgeTool] {
    static CATALOG: OnceLock<Vec<BridgeTool>> = OnceLock::new();
    CATALOG.get_or_init(|| {
        let mut tools = parse_catalog(&crate::media::catalog(), &crate::studio::tool_catalog());
        tools.extend(skill_tools());
        tools.extend(crate::computer::catalog::tools());
        tools.extend(catalog::mail_tools());
        tools
    })
}

/// The bridge tool a permission request names, if it names one.
pub fn permission_tool(raw_name: &str) -> Option<&str> {
    raw_name.strip_prefix(AGENT_PREFIX)
}

/// The `hutch.<tool>` entries an assistant needs in its tool list for the
/// tools its skills declare. Unknown and person-only names get nothing.
pub fn grants_for_declared(declared: &[String]) -> Vec<String> {
    let known = catalog();
    let mut grants: Vec<String> = declared
        .iter()
        .filter(|name| known.iter().any(|tool| &tool.name == *name))
        .map(|name| action_tool(name))
        .collect();
    grants.sort();
    grants.dedup();
    grants
}
