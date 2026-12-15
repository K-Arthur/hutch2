use hutch_daemon::bots;
use hutch_daemon::json::{self, Json};

use super::options::Options;

const HELP: &str = "hutch-daemon bot <command>

Commands:
  list [--app-data PATH]
      List configured bots and the built-in main-assistant identity as JSON.
  show --id ID [--app-data PATH]
      Show one bot configuration joined with its router model choice.
  set --file PATH [--app-data PATH]
      Create or update a bot from a JSON body file (the same shape as
      POST/PATCH /v1/bots).";

pub fn run(args: &[String]) -> Result<(), String> {
    let command = args.first().map(String::as_str).unwrap_or("help");
    let rest = if args.is_empty() { &[][..] } else { &args[1..] };
    match command {
        "list" => list(rest),
        "show" => show(rest),
        "set" => set(rest),
        "help" | "--help" | "-h" => {
            println!("{HELP}");
            Ok(())
        }
        other => Err(format!("unknown bot command: {other}\n\n{HELP}")),
    }
}

fn list(args: &[String]) -> Result<(), String> {
    let options = Options::parse(args)?;
    let app_data = options.app_data()?;
    let views = bots::list_views(&app_data)?;
    println!("{}", Json::Array(views));
    Ok(())
}

fn show(args: &[String]) -> Result<(), String> {
    let options = Options::parse(args)?;
    let app_data = options.app_data()?;
    let id = options.value("id").ok_or("--id is required for bot show")?;
    let view = bots::get_view(&app_data, id).map_err(|error| error.message)?;
    println!("{view}");
    Ok(())
}

fn set(args: &[String]) -> Result<(), String> {
    let options = Options::parse(args)?;
    let app_data = options.app_data()?;
    let path = options
        .value("file")
        .ok_or("--file is required for bot set")?;
    let text =
        std::fs::read_to_string(path).map_err(|error| format!("cannot read {path}: {error}"))?;
    let mut body =
        json::parse(&text).map_err(|error| format!("invalid JSON in {path}: {error}"))?;
    let id = body
        .get("id")
        .and_then(Json::as_str)
        .map(str::to_string)
        .ok_or("bot set body needs an id")?;
    let exists = bots::config::load_optional(&app_data, &id)
        .map_err(|error| error.to_string())?
        .is_some();
    let view = if exists {
        strip_id(&mut body);
        bots::patch_from_json(&app_data, &id, &body).map_err(|error| error.message)?
    } else {
        bots::create_from_json(&app_data, &body).map_err(|error| error.message)?
    };
    println!("{view}");
    Ok(())
}

fn strip_id(body: &mut Json) {
    if let Json::Object(entries) = body {
        entries.retain(|(key, _)| key != "id");
    }
}
