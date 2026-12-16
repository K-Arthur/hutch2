use std::sync::Arc;

use hutch_daemon::json::{self, Json};
use hutch_daemon::policy::PolicyGate;
use hutch_daemon::store::Store;
use hutch_daemon::supervisor::paths;

use super::options::Options;

const HELP: &str = "hutch-daemon proposals <command>

Commands:
  submit --file FILE [--run-id ID] [--app-data PATH]
      Park a skill create/edit or memory edit proposal from a completed run
      for approval. The JSON body names run_id, kind and the draft contents.
  help
      Show this help.";

pub fn run(args: &[String]) -> Result<(), String> {
    let command = args.first().map(String::as_str).unwrap_or("help");
    let rest = if args.is_empty() { &[][..] } else { &args[1..] };
    match command {
        "submit" => submit(rest),
        "help" | "--help" | "-h" => {
            println!("{HELP}");
            Ok(())
        }
        other => Err(format!("unknown proposals command: {other}\n\n{HELP}")),
    }
}

fn submit(args: &[String]) -> Result<(), String> {
    let options = Options::parse(args)?;
    let app_data = options.app_data()?;
    let file = options
        .value("file")
        .ok_or("--file is required for proposals submit")?;
    let text =
        std::fs::read_to_string(file).map_err(|error| format!("cannot read {file}: {error}"))?;
    let value = json::parse(&text).map_err(|error| format!("invalid proposal JSON: {error}"))?;
    let value = match options.value("run-id") {
        Some(run_id) => inject_run_id(value, run_id)?,
        None => value,
    };
    let store = Arc::new(
        Store::open(paths::transcript_path(&app_data)).map_err(|error| error.to_string())?,
    );
    let gate = PolicyGate::open(&app_data, Arc::clone(&store))?;
    let view = gate
        .submit_proposal(&value)
        .map_err(|error| format!("{}: {}", error.code, error.message))?;
    println!("{view}");
    Ok(())
}

fn inject_run_id(value: Json, run_id: &str) -> Result<Json, String> {
    let Json::Object(mut entries) = value else {
        return Err("the proposal body must be an object".to_string());
    };
    if let Some((_, existing)) = entries.iter().find(|(key, _)| key == "run_id") {
        if existing.as_str() != Some(run_id) {
            return Err("--run-id does not match the body run_id".to_string());
        }
        return Ok(Json::Object(entries));
    }
    entries.push(("run_id".to_string(), Json::string(run_id)));
    Ok(Json::Object(entries))
}
