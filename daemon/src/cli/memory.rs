use std::sync::Arc;

use hutch_daemon::bots;
use hutch_daemon::json::Json;
use hutch_daemon::store::Store;
use hutch_daemon::supervisor::paths;

use super::options::Options;

const HELP: &str = "hutch-daemon memory <command>

Commands:
  show --bot ID [--app-data PATH]
      Print the bot's memory paths and the exact memory string loaded for a run.
  write --run-id ID (--text TEXT | --file PATH) [--app-data PATH]
      Write the run's own bot memory file and append memory.write tool events
      (file and diff) to that run's transcript.";

pub fn run(args: &[String]) -> Result<(), String> {
    let command = args.first().map(String::as_str).unwrap_or("help");
    let rest = if args.is_empty() { &[][..] } else { &args[1..] };
    match command {
        "show" => show(rest),
        "write" => write(rest),
        "help" | "--help" | "-h" => {
            println!("{HELP}");
            Ok(())
        }
        other => Err(format!("unknown memory command: {other}\n\n{HELP}")),
    }
}

fn show(args: &[String]) -> Result<(), String> {
    let options = Options::parse(args)?;
    let app_data = options.app_data()?;
    let bot_id = options
        .value("bot")
        .ok_or("--bot is required for memory show")?;
    let content = bots::memory::load(&app_data, bot_id)?;
    let view = Json::object(vec![
        ("bot_id", Json::string(bot_id)),
        (
            "about_you_path",
            Json::string(
                bots::memory::about_you_path(&app_data)
                    .display()
                    .to_string(),
            ),
        ),
        (
            "memory_path",
            Json::string(
                bots::memory::bot_memory_path(&app_data, bot_id)
                    .display()
                    .to_string(),
            ),
        ),
        ("content", Json::string(content)),
    ]);
    println!("{view}");
    Ok(())
}

fn write(args: &[String]) -> Result<(), String> {
    let options = Options::parse(args)?;
    let app_data = options.app_data()?;
    let run_id = options
        .value("run-id")
        .ok_or("--run-id is required for memory write")?;
    let content = match (options.value("text"), options.value("file")) {
        (Some(text), None) => text.to_string(),
        (None, Some(file)) => {
            std::fs::read_to_string(file).map_err(|error| format!("cannot read {file}: {error}"))?
        }
        _ => return Err("memory write needs exactly one of --text or --file".to_string()),
    };
    let store = Arc::new(
        Store::open(paths::transcript_path(&app_data)).map_err(|error| error.to_string())?,
    );
    let outcome = bots::memory::write_for_run(&app_data, &store, run_id, &content)?;
    println!("{}", outcome.to_json());
    Ok(())
}
