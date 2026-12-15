use std::sync::Arc;

use hutch_daemon::json::{self, Json};
use hutch_daemon::mcp;
use hutch_daemon::policy::PolicyGate;
use hutch_daemon::store::Store;
use hutch_daemon::supervisor::paths;

use super::options::Options;

const HELP: &str = "hutch-daemon mcp <command>

Commands:
  list [--app-data PATH]
      List configured MCP servers and their per-server tool allowlists.
  tools --server NAME [--bot ID] [--app-data PATH]
      Connect over stdio, list tools and show only allowed/offered tools.
  call --run-id ID --server NAME --tool TOOL [--args JSON] [--app-data PATH]
      Propose and execute an MCP tool through the policy engine.
  config --server NAME [--app-data PATH]
      Print the config path and contents for one server.";

pub fn run(args: &[String]) -> Result<(), String> {
    let command = args.first().map(String::as_str).unwrap_or("help");
    let rest = if args.is_empty() { &[][..] } else { &args[1..] };
    match command {
        "list" => list(rest),
        "tools" => tools(rest),
        "call" => call(rest),
        "config" => config(rest),
        "help" | "--help" | "-h" => {
            println!("{HELP}");
            Ok(())
        }
        other => Err(format!("unknown mcp command: {other}\n\n{HELP}")),
    }
}

fn open_store(app_data: &std::path::Path) -> Result<Arc<Store>, String> {
    Store::open(paths::transcript_path(app_data))
        .map(Arc::new)
        .map_err(|error| error.to_string())
}

fn list(args: &[String]) -> Result<(), String> {
    let options = Options::parse(args)?;
    let app_data = options.app_data()?;
    let servers = mcp::load_servers(&app_data)?;
    let views = servers.iter().map(|server| server.to_json()).collect();
    println!("{}", Json::Array(views));
    Ok(())
}

fn tools(args: &[String]) -> Result<(), String> {
    let options = Options::parse(args)?;
    let app_data = options.app_data()?;
    let server = options
        .value("server")
        .ok_or("--server is required for mcp tools")?;
    let store = open_store(&app_data)?;
    let offered = mcp::offered_tools(&app_data, &store, server, options.value("bot"))?;
    let views = offered.iter().map(|tool| tool.to_json()).collect();
    println!("{}", Json::Array(views));
    Ok(())
}

fn call(args: &[String]) -> Result<(), String> {
    let options = Options::parse(args)?;
    let app_data = options.app_data()?;
    let run_id = options
        .value("run-id")
        .ok_or("--run-id is required for mcp call")?;
    let server = options
        .value("server")
        .ok_or("--server is required for mcp call")?;
    let tool = options
        .value("tool")
        .ok_or("--tool is required for mcp call")?;
    let arguments = match options.value("args") {
        Some(text) => json::parse(text).map_err(|error| format!("invalid --args JSON: {error}"))?,
        None => Json::object(vec![]),
    };
    let store = open_store(&app_data)?;
    let policy_gate = Arc::new(PolicyGate::open(&app_data, Arc::clone(&store))?);
    let result = mcp::call_tool(
        &app_data,
        store,
        policy_gate,
        run_id,
        server,
        tool,
        arguments,
    )?;
    println!("{}", result.to_json());
    Ok(())
}

fn config(args: &[String]) -> Result<(), String> {
    let options = Options::parse(args)?;
    let app_data = options.app_data()?;
    let server = options
        .value("server")
        .ok_or("--server is required for mcp config")?;
    let path = mcp::server_path(&app_data, server);
    let value = mcp::load_server(&app_data, server)?
        .ok_or_else(|| format!("unknown MCP server {server}"))?;
    let output = Json::object(vec![
        ("path", Json::string(path.to_string_lossy())),
        ("config", value.to_json()),
    ]);
    println!("{output}");
    Ok(())
}
