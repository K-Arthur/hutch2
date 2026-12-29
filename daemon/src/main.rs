mod cli;
mod proc;

use cli::failure::Failure;
use hutch_daemon::supervisor::Pin;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Err(failure) = run(&args) {
        eprintln!("hutch-daemon: {}", failure.message);
        std::process::exit(failure.code);
    }
}

fn run(args: &[String]) -> Result<(), Failure> {
    let command = args.first().map(String::as_str).unwrap_or("help");
    let rest = if args.is_empty() { &[][..] } else { &args[1..] };
    // The one command whose failure has a status a client acts on.
    if command == "serve" {
        return cli::serve::run(rest);
    }
    dispatch(command, rest).map_err(Failure::from)
}

fn dispatch(command: &str, rest: &[String]) -> Result<(), String> {
    match command {
        "install" => cli::commands::install(rest),
        "update" => cli::commands::update(rest),
        "probe" => cli::probe::run(rest),
        "runs" => cli::store::runs(rest),
        "run" => cli::store::run(rest),
        "rollups" => cli::store::rollups(rest),
        "policy" => cli::policy::run(rest),
        "proposals" => cli::proposals::run(rest),
        "provider" => cli::provider::run(rest),
        "bot" => cli::bot::run(rest),
        "setup" => cli::setup::run(rest),
        "memory" => cli::memory::run(rest),
        "handoff" => cli::handoff::run(rest),
        "channel" => cli::channel::run(rest),
        "skills" => cli::skills::run(rest),
        "computer" => cli::computer::run(rest),
        "mcp" => cli::mcp::run(rest),
        "mcp-local" => cli::mcp_local::run(rest),
        "agent-bridge" => cli::bridge::run(rest),
        "websearch" => cli::websearch::run(rest),
        "status" => cli::commands::status(rest),
        "vault" => cli::vault::run(rest),
        "logs" => cli::commands::logs(rest),
        "version" => {
            print_version();
            Ok(())
        }
        "help" | "--help" | "-h" => {
            println!("{}", help_text());
            Ok(())
        }
        other => Err(format!("unknown command: {other}\n\n{}", help_text())),
    }
}

fn print_version() {
    let pin = Pin::zeroclaw_spike();
    println!("hutch-daemon {}", env!("CARGO_PKG_VERSION"));
    println!(
        "zeroclaw pin {} commit {} size {} sha256 {}",
        pin.version, pin.commit, pin.size, pin.sha256
    );
}

const HELP: &str = "hutch-daemon <command>

Commands:
  install --release [--app-data PATH]
      Download ZeroClaw's official release for this target, check it against
      the pins built into Hutch, and install it into app-data.
  install --source PATH [--app-data PATH] [pin flags]
      Copy and hash-verify the pinned ZeroClaw binary into Hutch app-data.
  probe [--source PATH] [--reinstall] [--app-data PATH] [--config-dir PATH]
        [--hold-ms N] [--memory-after-ms N] [--no-run] [--no-health] [--json]
      Start, open one ACP session, watch state, then stop. The S1.3 surface.
  serve [--source PATH] [--reinstall] [--app-data PATH] [--config-dir PATH]
        [--port N] [--token TOKEN] [--provider P] [--model M] [--no-health]
      Serve the loopback client channel until POST /v1/daemon/shutdown.
  update --source PATH [pin flags] [--app-data PATH]
      Install a new pin, restart, verify readiness, and roll back on failure.
  runs [--app-data PATH] [--state STATE] [--limit N] [--json]
      List runs from the transcript store, newest first.
  run --run-id ID [--app-data PATH] [--json]
      Show a run with its events, unmapped records and joined tool calls.
  rollups [--run-id ID | --day YYYY-MM-DD | --bot ID] [--app-data PATH] [--json]
      Hutch-computed cost rollups by run, day and bot.
  policy <check|decide|queue> [...]
      Evaluate ACP permission requests through the real C2 engine, apply a
      decision to a parked approval, or print the approval queue.
  proposals submit --file FILE [--run-id ID] [--app-data PATH]
      Park a skill or memory proposal from a completed run for approval.
  provider <fetch|validate|limits|route|run|provision-key> [...]
      Configure C4 providers from live models APIs, show routing decisions,
      run a routed task with request-time cost records, or manage per-bot keys.
  bot <list|show|set> [...]
      Create, edit and list named bots (persona, tools, workspace, schedule).
  setup <options|state|connect-key|check-key|remove-key> [...]
      First-run setup for a client that runs before the channel: the providers
      and plans on offer, the setup state, an API-key connect (key on stdin),
      stored-key validation, and key/login removal.
  memory <show|write> [...]
      Show a bot's memory files or record a run's memory write as transcript events.
  handoff --conversation ID --agent ID --task TEXT [--item MESSAGE_ID ...]
      Hand work to an agent in a job conversation through the running daemon,
      carrying only the named messages.
  channel <status|pair|add|remove> [...]
      Configure Telegram and email as request surfaces (secrets stay in the OS keychain).
  skills <list|show|gate|run> [...]
      View full skill contents, pass the recorded first-use gate, or run a script
      as a policy-gated tool proposal.
  agent-bridge
      Internal. The stdio MCP server ZeroClaw starts so an assistant can use
      Hutch's own media and Studio tools. It relays to this daemon and holds no
      daemon token.
  mcp <list|presets|install|status|reload|tools|call|config|local> [...]
      Configure MCP servers/presets with allowlists, permission tiers and lazy
      supervision, call tools through policy, or run the built-in dry-run server.
  mcp-local
      Built-in zero-auth dry-run / export-bundle stdio MCP server.
  websearch --run-id ID --skill ID --query TEXT [--max-results N] [--app-data PATH]
      Run OpenRouter's openrouter:web_search server tool through policy and spend.
  vault <status|list|verify|audit|init|rotate> [...]
      Inspect the encrypted Vault, install its master key file/keychain entry,
      verify every envelope, or rewrap records under the active key.
  computer install --source PATH --chrome PATH [--app-data PATH] | computer status
      Install or check the pinned browser backend for browser use.
  status [--app-data PATH] [--json]
      Print the supervisor state file.
  logs [--app-data PATH] [--lines N]
      Print the tail of the ZeroClaw daemon log.
  version
      Print the built-in ZeroClaw pin.

Pin flags: --version V --commit C --size N --sha256 H";

fn help_text() -> &'static str {
    HELP
}
