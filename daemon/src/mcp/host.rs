use std::path::Path;
use std::sync::Arc;

use hutch_policy::{Action, ActionClass, Money, Target, TargetKind};

use crate::json::Json;
use crate::policy::PolicyGate;
use crate::store::Store;
use crate::tools::{CallResult, ProposedCall, ToolCost, ToolExecution, ToolHost};

use super::config::{McpServerConfig, load_server};
use super::protocol::McpTool;
use super::registry::McpRegistry;

pub fn canonical_name(server: &str, tool: &str) -> String {
    format!("mcp.{server}.{tool}")
}

pub fn offered_tools(
    app_data: &Path,
    store: &Store,
    server_name: &str,
    bot_id: Option<&str>,
) -> Result<Vec<McpTool>, String> {
    let registry = McpRegistry::for_app(app_data, None);
    let result = offered_tools_via(&registry, store, server_name, bot_id);
    registry.shutdown();
    result
}

pub fn offered_tools_via(
    registry: &McpRegistry,
    store: &Store,
    server_name: &str,
    bot_id: Option<&str>,
) -> Result<Vec<McpTool>, String> {
    let config = load_server(registry.app_data(), server_name)?
        .ok_or_else(|| format!("unknown MCP server {server_name}"))?;
    let bot_tools = match bot_id {
        Some(bot_id) => Some(bot_tool_set(registry.app_data(), bot_id)?),
        None => None,
    };
    let listed = registry.list_tools(server_name)?;
    let record = super::lifecycle::load(registry.app_data(), server_name)?;
    let mut offered = Vec::new();
    for mut tool in listed {
        if !config.allows(&tool.name) {
            record_allowlist_refusal(store, None, &config, &tool.name, "tools/list");
            continue;
        }
        if super::lifecycle::tool_blocked(&record, &tool.name).is_some() {
            continue;
        }
        tool.canonical_name = canonical_name(&config.name, &tool.name);
        if let Some(tools) = &bot_tools
            && !tools.iter().any(|value| value == &tool.canonical_name)
        {
            continue;
        }
        offered.push(tool);
    }
    offered.sort_by(|left, right| left.name.cmp(&right.name));
    Ok(offered)
}

pub fn call_tool(
    app_data: &Path,
    store: Arc<Store>,
    gate: Arc<PolicyGate>,
    run_id: &str,
    server_name: &str,
    tool_name: &str,
    arguments: Json,
) -> Result<CallResult, String> {
    let workspace = gate.files().workspace.clone();
    let registry = Arc::new(McpRegistry::for_app(app_data, Some(&workspace)));
    let result = call_tool_via(
        registry.clone(),
        store,
        gate,
        run_id,
        server_name,
        tool_name,
        arguments,
    );
    registry.shutdown();
    result
}

pub fn call_tool_via(
    registry: Arc<McpRegistry>,
    store: Arc<Store>,
    gate: Arc<PolicyGate>,
    run_id: &str,
    server_name: &str,
    tool_name: &str,
    arguments: Json,
) -> Result<CallResult, String> {
    let config = load_server(registry.app_data(), server_name)?
        .ok_or_else(|| format!("unknown MCP server {server_name}"))?;
    check_callable(&registry, &store, run_id, &config, tool_name)?;
    let detail = store
        .run(run_id)
        .map_err(|error| error.to_string())?
        .ok_or_else(|| format!("run {run_id} is not in the transcript store"))?;
    let canonical = canonical_name(server_name, tool_name);
    let class = config.class_for(tool_name);
    let action = build_action(
        &config,
        tool_name,
        &canonical,
        class,
        &detail.run.prompt,
        &arguments,
        gate.files().workspace.to_string_lossy().as_ref(),
    );
    let host = ToolHost::new(Arc::clone(&store), Arc::clone(&gate));
    let receipt_target = format!("mcp:{server_name}:{tool_name}");
    let call = ProposedCall {
        run_id: run_id.to_string(),
        tool_call_id: host.mint_call_id("mcp"),
        tool_name: canonical.clone(),
        source_ref: "hutch:mcp".to_string(),
        raw_input: raw_input(&config, tool_name, &canonical, class, &arguments),
        action,
        summary: format!("MCP server {server_name} tool {tool_name} ({class})"),
        receipt_target: receipt_target.clone(),
    };
    let known_price = config.price_for(tool_name);
    let executable = config.clone();
    let requested_tool = tool_name.to_string();
    host.run(&call, move || {
        execute_call(
            &registry,
            &executable,
            &requested_tool,
            &canonical,
            &receipt_target,
            arguments,
            known_price,
            class,
        )
    })
}

/// Refuse a tool outside the allowlist, one the user switched off, or one
/// parked because it changed since it was reviewed.
fn check_callable(
    registry: &McpRegistry,
    store: &Store,
    run_id: &str,
    config: &McpServerConfig,
    tool_name: &str,
) -> Result<(), String> {
    let server_name = config.name.as_str();
    if !config.allows(tool_name) {
        record_allowlist_refusal(store, Some(run_id), config, tool_name, "tools/call");
        return Err(format!(
            "MCP tool {tool_name} on server {server_name} is outside the per-server allowlist"
        ));
    }
    let record = super::lifecycle::load(registry.app_data(), server_name)?;
    match super::lifecycle::tool_blocked(&record, tool_name) {
        Some(reason) => Err(format!(
            "MCP tool {tool_name} on server {server_name} is {reason}; review it first"
        )),
        None => Ok(()),
    }
}

fn bot_tool_set(app_data: &Path, bot_id: &str) -> Result<Vec<String>, String> {
    let bot = crate::bots::config::load_optional(app_data, bot_id)
        .map_err(|error| format!("bot config: {error}"))?;
    Ok(bot.map(|config| config.tools).unwrap_or_default())
}

fn record_allowlist_refusal(
    store: &Store,
    run_id: Option<&str>,
    config: &McpServerConfig,
    tool: &str,
    stage: &str,
) {
    let raw = Json::object(vec![
        ("event", Json::string("tool_refused")),
        ("server", Json::string(&config.name)),
        ("tool", Json::string(tool)),
        (
            "allowlist",
            Json::Array(config.allowlist.iter().map(Json::string).collect()),
        ),
        ("stage", Json::string(stage)),
        ("reason", Json::string("tool outside per-server allowlist")),
    ]);
    let reason = "MCP tool outside per-server allowlist; refused";
    if let Some(run_id) = run_id {
        let _ = store.append_unmapped(run_id, "hutch:mcp", reason, raw);
    } else {
        let _ = store.append_session_unmapped(
            &format!("mcp-server:{}", config.name),
            "hutch:mcp",
            reason,
            raw,
        );
    }
}

fn build_action(
    config: &McpServerConfig,
    tool: &str,
    canonical: &str,
    class: ActionClass,
    prompt: &str,
    arguments: &Json,
    workspace: &str,
) -> Action {
    let (kind, value) = target_for(config, class, canonical, arguments, workspace);
    Action {
        class,
        tool: canonical.to_string(),
        target: Target {
            kind,
            value,
            display: Some(format!("MCP server {} tool {}", config.name, tool)),
        },
        intent: prompt.to_string(),
        content_summary: Some(format!("mcp {} {}", config.name, tool)),
        recipients: Vec::new(),
        attachments: Vec::new(),
        amount: Some(
            config
                .price_for(tool)
                .map(Money::hutch)
                .unwrap_or_else(Money::unknown),
        ),
        reversible: matches!(
            class,
            ActionClass::Read | ActionClass::Write | ActionClass::Network
        ),
    }
}

fn target_for(
    config: &McpServerConfig,
    class: ActionClass,
    canonical: &str,
    arguments: &Json,
    workspace: &str,
) -> (TargetKind, String) {
    let field = |key: &str| {
        arguments
            .get(key)
            .and_then(Json::as_str)
            .map(str::to_string)
    };
    match class {
        ActionClass::Read | ActionClass::Install | ActionClass::Configure => {
            (TargetKind::App, config.name.clone())
        }
        ActionClass::Write | ActionClass::Delete => (
            TargetKind::Path,
            field("path")
                .or_else(|| field("file"))
                .unwrap_or_else(|| ".".to_string()),
        ),
        ActionClass::Network => match (field("url"), field("domain")) {
            (Some(url), _) => (TargetKind::Url, url),
            (None, Some(domain)) => (TargetKind::Domain, domain),
            _ => (TargetKind::Other, canonical.to_string()),
        },
        ActionClass::Execute => (
            TargetKind::Command,
            field("command").unwrap_or_else(|| canonical.to_string()),
        ),
        ActionClass::Send => match (field("platform"), field("url")) {
            (Some(platform), _) => (TargetKind::Recipient, platform),
            (None, Some(url)) => (TargetKind::Url, url),
            _ => (TargetKind::Other, canonical.to_string()),
        },
        _ => {
            let value = field("path")
                .or_else(|| field("target"))
                .unwrap_or_else(|| workspace.to_string());
            (TargetKind::Other, value)
        }
    }
}

fn raw_input(
    config: &McpServerConfig,
    tool: &str,
    canonical: &str,
    class: ActionClass,
    arguments: &Json,
) -> Json {
    Json::object(vec![
        ("server", Json::string(&config.name)),
        ("tool", Json::string(tool)),
        ("canonical_name", Json::string(canonical)),
        ("class", Json::string(class.as_str())),
        (
            "permission_tier",
            Json::from(config.tier_for(tool).map(|tier| tier.as_str().to_string())),
        ),
        ("arguments", arguments.clone()),
        (
            "card",
            Json::object(vec![
                ("title", Json::string(format!("MCP tool: {canonical}"))),
                ("server", Json::string(&config.name)),
                ("tool", Json::string(tool)),
                ("class", Json::string(class.as_str())),
            ]),
        ),
    ])
}

#[allow(clippy::too_many_arguments)]
fn execute_call(
    registry: &Arc<McpRegistry>,
    config: &McpServerConfig,
    tool: &str,
    canonical: &str,
    receipt_target: &str,
    arguments: Json,
    known_price: Option<f64>,
    class: ActionClass,
) -> Result<ToolExecution, String> {
    let result = registry.call_tool_raw(&config.name, tool, arguments.clone())?;
    let status = if result.is_error {
        "failed"
    } else {
        "completed"
    };
    let cost = ToolCost {
        model: canonical.to_string(),
        provider: format!("mcp:{}", config.name),
        serving_endpoint: Some(config.name.clone()),
        known_usd: known_price,
        provider_cost_usd: result.provider_cost_usd,
    };
    let command = (class == ActionClass::Execute)
        .then(|| {
            arguments
                .get("command")
                .and_then(Json::as_str)
                .map(str::to_string)
        })
        .flatten();
    Ok(ToolExecution {
        output: result.text,
        content: result.blocks,
        status,
        command,
        target: Some(receipt_target.to_string()),
        costs: vec![cost],
    })
}
