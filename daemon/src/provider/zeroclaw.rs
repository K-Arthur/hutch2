use std::path::Path;

use super::store_config::{self, LoadedConfig};
use super::types::*;

const PROXY_FAMILY: &str = "custom";
/// Kept for callers that report the family and alias of the proxy route.
const PROXY_ALIAS: &str = "hutch_proxy";
const SEED_MODEL: &str = "deepseek/deepseek-v4.1-flash-1214";
const DEFAULT_MAX_TOKENS: u32 = 4096;
const BRIDGE_SERVER: &str = crate::agent_bridge::SERVER_NAME;
/// Longer than the longest time Hutch parks a call for the person's decision.
const BRIDGE_TOOL_TIMEOUT_SECS: u32 = 900;

/// The only ZeroClaw built-ins Hutch adds to the eleven core tools that
/// `optional = []` keeps. `ask_user` must stay: ZeroClaw builds its approval
/// back-channel from that tool's channel handle, so without it every call
/// that needs approval is refused inside ZeroClaw and never reaches Hutch's
/// gate (zeroclaw-runtime tools/mod.rs:3623, agent.rs:5124; seen on the real
/// engine). `delegate` is listed only when an agent has delegates. ZeroClaw's
/// own scheduler, browser and screenshot tools are never offered: Hutch's
/// routines and computer use run through Hutch's routes and bridge, where the
/// gate sees every call.
const OFFERED_BUILTINS: &[&str] = &["ask_user", "delegate"];

/// Core tools ZeroClaw may run without asking: reads inside the workspace or
/// the agent's own memory. Every risk profile names this list, so ZeroClaw's
/// default list (which approves `web_fetch`, `web_search_tool` and
/// `browser_open` on its own) never applies.
const LOCAL_READS: &[&str] = &[
    "file_read",
    "glob_search",
    "content_search",
    "memory_recall",
];

/// Tools that always come to Hutch's gate, even after an "allow always"
/// answer inside a session: anything that reaches the network.
const ALWAYS_ASK: &[&str] = &["web_fetch", "web_search_tool", "browser_open"];

#[derive(Clone, Debug)]
pub struct RenderedConfig {
    pub text: String,
    pub family: String,
    pub alias: String,
    pub credential_ref: Option<String>,
    pub env_name: String,
    /// The agent ids rendered as `[agents.<id>]`, in config order. Each needs
    /// a proxy token in the child's environment under [`key_env`].
    pub agents: Vec<String>,
}

/// One agent as ZeroClaw sees it: its id and the model it names.
#[derive(Clone, Debug)]
struct AgentEntry {
    id: String,
    model: String,
    context_window: Option<u32>,
    /// Rendered agents this one may delegate to, in bounded mode.
    delegates: Vec<String>,
}

/// How deep ZeroClaw lets a delegation chain go. Hutch's supervised risk
/// profiles keep a bounded delegate from delegating again (it has no one to
/// ask for approval), so in practice a chain stops at one level.
const MAX_DELEGATION_DEPTH: u32 = 2;

/// ZeroClaw ignores an environment override for a provider alias that has a
/// dash, so each agent's provider entry is named by the hex of its id.
pub fn provider_alias(agent_id: &str) -> String {
    let hex: String = agent_id.bytes().map(|byte| format!("{byte:02x}")).collect();
    format!("hutch_{hex}")
}

/// The environment variable that carries an agent's proxy token to ZeroClaw.
/// The token never enters `config.toml`.
pub fn key_env(agent_id: &str) -> String {
    format!(
        "ZEROCLAW_providers__models__{PROXY_FAMILY}__{}__api_key",
        provider_alias(agent_id)
    )
}

pub fn render(app_data: &Path, proxy_base: &str) -> Result<Option<RenderedConfig>, String> {
    render_with(app_data, proxy_base, None)
}

/// `bridge` is the command ZeroClaw starts as its MCP server for Hutch's own
/// tools. With none, the config names no MCP server at all.
pub fn render_with(
    app_data: &Path,
    proxy_base: &str,
    bridge: Option<&Path>,
) -> Result<Option<RenderedConfig>, String> {
    if store_config::load_providers(app_data)?.is_empty() {
        return Ok(None);
    }
    let config = store_config::load_config(app_data)?;
    let ids = rendered_agent_ids(app_data)?;
    let mut entries = Vec::new();
    for agent_id in &ids {
        let model = selected_model(&config, agent_id)?;
        entries.push(AgentEntry {
            id: agent_id.clone(),
            model: model.id,
            context_window: Some(model.context_length),
            delegates: delegates_of(app_data, agent_id, &ids)?,
        });
    }
    let keys = crate::plugins::trust::public_keys(app_data);
    Ok(Some(rendered(&entries, proxy_base, bridge, &keys)))
}

/// The config the engine starts with: the provider-backed render, or, before
/// any provider is connected, the seed model for every agent.
pub fn render_for_engine(
    app_data: &Path,
    proxy_base: &str,
    bridge: Option<&Path>,
) -> Result<RenderedConfig, String> {
    if let Some(rendered) = render_with(app_data, proxy_base, bridge)? {
        return Ok(rendered);
    }
    let ids = rendered_agent_ids(app_data)?;
    let mut entries = Vec::new();
    for id in &ids {
        entries.push(AgentEntry {
            id: id.clone(),
            model: SEED_MODEL.to_string(),
            context_window: None,
            delegates: delegates_of(app_data, id, &ids)?,
        });
    }
    let keys = crate::plugins::trust::public_keys(app_data);
    Ok(rendered(&entries, proxy_base, bridge, &keys))
}

pub fn render_seed(proxy_base: &str) -> RenderedConfig {
    render_seed_with(proxy_base, None)
}

pub fn render_seed_with(proxy_base: &str, bridge: Option<&Path>) -> RenderedConfig {
    let entries = [AgentEntry {
        id: crate::bots::config::MAIN_BOT_ID.to_string(),
        model: SEED_MODEL.to_string(),
        context_window: None,
        delegates: Vec::new(),
    }];
    rendered(&entries, proxy_base, bridge, &[])
}

/// The main agent always, then every configured agent that is not archived.
/// An archive marker that cannot be read is an error: rendering an agent the
/// user may have archived would hand it a working token.
fn rendered_agent_ids(app_data: &Path) -> Result<Vec<String>, String> {
    let main = crate::bots::config::MAIN_BOT_ID.to_string();
    let mut ids = vec![main.clone()];
    for bot in crate::bots::config::list(app_data)? {
        if bot.id == main || crate::bots::lifecycle::is_archived(app_data, &bot.id)? {
            continue;
        }
        ids.push(bot.id);
    }
    Ok(ids)
}

/// The agent's delegates that the config also renders; an archived or
/// missing one is left out so ZeroClaw never sees a dangling alias.
fn delegates_of(
    app_data: &Path,
    agent_id: &str,
    rendered: &[String],
) -> Result<Vec<String>, String> {
    let Some(config) = crate::bots::config::load_optional(app_data, agent_id)? else {
        return Ok(Vec::new());
    };
    Ok(config
        .delegates
        .into_iter()
        .filter(|id| rendered.contains(id))
        .collect())
}

fn rendered(
    entries: &[AgentEntry],
    proxy_base: &str,
    bridge: Option<&Path>,
    trusted_keys: &[String],
) -> RenderedConfig {
    RenderedConfig {
        text: render_text(entries, proxy_base, bridge, trusted_keys),
        family: PROXY_FAMILY.to_string(),
        alias: PROXY_ALIAS.to_string(),
        credential_ref: None,
        env_name: String::new(),
        agents: entries.iter().map(|entry| entry.id.clone()).collect(),
    }
}

/// Picks an agent's ZeroClaw model with the shared router selection seam,
/// falling back to the first declared model when no rule matches. The proxy
/// still routes every call; this is the model ZeroClaw names in its request.
fn selected_model(config: &LoadedConfig, agent_id: &str) -> Result<ModelMetadata, String> {
    let choice = config
        .router
        .bots
        .get(agent_id)
        .cloned()
        .unwrap_or_default();
    let Some(rule) = config
        .router
        .difficulty_rules
        .iter()
        .find(|rule| rule.difficulty == Difficulty::Standard)
        .or_else(|| config.router.difficulty_rules.first())
    else {
        return fallback_first(config);
    };
    let order = super::selection::provider_order(config);
    let request = super::routing::RunRequest::new("zeroclaw-config");
    super::selection::select_candidate(config, &order, rule, &choice, &request)
        .map(|(_, model, _, _)| model)
        .or_else(|_| fallback_first(config))
}

fn fallback_first(config: &LoadedConfig) -> Result<ModelMetadata, String> {
    for provider in config.providers.values() {
        if let Some(model) = provider.models.first() {
            return Ok(model.clone());
        }
    }
    Err("provider configuration has no models".to_string())
}

fn render_text(
    entries: &[AgentEntry],
    proxy_base: &str,
    bridge: Option<&Path>,
    trusted_keys: &[String],
) -> String {
    let mut text = String::from("schema_version = 4\n\n[tools]\n");
    let delegation = entries.iter().any(|entry| !entry.delegates.is_empty());
    let offered: Vec<&str> = OFFERED_BUILTINS
        .iter()
        .copied()
        .filter(|name| *name != "delegate" || delegation)
        .collect();
    text.push_str(&format!("optional = {}\n", toml_list(&offered)));
    for entry in entries {
        text.push_str(&agent_section(entry, proxy_base, bridge.is_some()));
    }
    text.push_str(&format!(
        "\n[runtime_profiles.default]\nmax_delegation_depth = {MAX_DELEGATION_DEPTH}\n"
    ));
    text.push_str(&crate::plugins::policy::zeroclaw_section(trusted_keys));
    if let Some(command) = bridge {
        text.push_str(&bridge_section(command));
    }
    text
}

/// One agent: its own provider entry (so its calls carry its own token), its
/// own risk profile jailed to the workspace Hutch passes as `cwd`, and the
/// agent block that ties them together.
fn agent_section(entry: &AgentEntry, proxy_base: &str, bridge: bool) -> String {
    let alias = provider_alias(&entry.id);
    let mut text = format!("\n[providers.models.{PROXY_FAMILY}.{alias}]\n");
    text.push_str(&format!("model = \"{}\"\n", escape(&entry.model)));
    if let Some(context_window) = entry.context_window {
        text.push_str(&format!("context_window = {context_window}\n"));
    }
    text.push_str(&format!("max_tokens = {DEFAULT_MAX_TOKENS}\n"));
    text.push_str(&format!("uri = \"{}\"\n", escape(proxy_base)));
    text.push_str(&format!("\n[agents.{}]\n", entry.id));
    text.push_str(&format!("model_provider = \"{PROXY_FAMILY}.{alias}\"\n"));
    text.push_str(&format!("risk_profile = \"{alias}\"\n"));
    text.push_str("runtime_profile = \"default\"\n");
    if bridge {
        text.push_str(&format!("mcp_bundles = [\"{BRIDGE_SERVER}\"]\n"));
        text.push_str("acp_enable_mcp = true\n");
    }
    // Reach comes only from the explicit list: no same-profile peers.
    text.push_str("delegate_same_risk_profile = false\n");
    if !entry.delegates.is_empty() {
        let list: Vec<String> = entry
            .delegates
            .iter()
            .map(|id| format!("{{ agent = \"{}\", mode = \"bounded\" }}", escape(id)))
            .collect();
        text.push_str(&format!("delegates = [{}]\n", list.join(", ")));
    }
    text.push_str(&format!(
        "\n[risk_profiles.{alias}]\nlevel = \"supervised\"\nworkspace_only = true\n"
    ));
    text.push_str(&format!("auto_approve = {}\n", toml_list(LOCAL_READS)));
    text.push_str(&format!("always_ask = {}\n", toml_list(ALWAYS_ASK)));
    if !entry.delegates.is_empty() {
        text.push_str(&format!(
            "\n[risk_profiles.{alias}.delegation_policy]\nmode = \"allow\"\n"
        ));
    }
    text
}

/// ZeroClaw starts this command over stdio for each session. It carries no
/// credential: the bootstrap token reaches it through ZeroClaw's environment.
fn bridge_section(command: &Path) -> String {
    let mut text = String::from("\n[mcp]\nenabled = true\n\n[[mcp.servers]]\n");
    text.push_str(&format!(
        "name = \"{BRIDGE_SERVER}\"\ntransport = \"stdio\"\n"
    ));
    text.push_str(&format!(
        "command = \"{}\"\nargs = [\"agent-bridge\"]\n",
        escape(&command.to_string_lossy())
    ));
    text.push_str(&format!("tool_timeout_secs = {BRIDGE_TOOL_TIMEOUT_SECS}\n"));
    text.push_str(&format!(
        "\n[mcp_bundles.{BRIDGE_SERVER}]\nservers = [\"{BRIDGE_SERVER}\"]\n"
    ));
    text
}

fn toml_list(names: &[&str]) -> String {
    let quoted: Vec<String> = names.iter().map(|name| format!("\"{name}\"")).collect();
    format!("[{}]", quoted.join(", "))
}

fn escape(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

#[cfg(test)]
#[path = "zeroclaw_tools_tests.rs"]
mod tools_tests;
