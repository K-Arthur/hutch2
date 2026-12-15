use std::sync::Arc;

use hutch_daemon::json::Json;
use hutch_daemon::policy::PolicyGate;
use hutch_daemon::skills::{self, gate, runner};
use hutch_daemon::store::Store;
use hutch_daemon::supervisor::paths;

use super::options::Options;

const HELP: &str = "hutch-daemon skills <command>

Commands:
  list [--app-data PATH]
      List skills with digest, scripts, web_search flag and first-use gate state.
  show --id ID [--app-data PATH]
      Show the full skill contents: instructions and every file and script.
  gate --id ID --digest DIGEST [--app-data PATH]
      Record the first-use gate pass for the shown digest.
  run --run-id ID --skill ID --script NAME [--arg VALUE ...] [--app-data PATH]
      Propose and execute a skill script through the policy engine.";

pub fn run(args: &[String]) -> Result<(), String> {
    let command = args.first().map(String::as_str).unwrap_or("help");
    let rest = if args.is_empty() { &[][..] } else { &args[1..] };
    match command {
        "list" => list(rest),
        "show" => show(rest),
        "gate" => pass_gate(rest),
        "run" => run_script(rest),
        "help" | "--help" | "-h" => {
            println!("{HELP}");
            Ok(())
        }
        other => Err(format!("unknown skills command: {other}\n\n{HELP}")),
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
    let store = open_store(&app_data)?;
    let skills = skills::load_skills(&app_data)?;
    let mut views = Vec::new();
    for skill in &skills {
        let status = gate::gate_status(&store, skill)?;
        views.push(skill.summary_json(&status));
    }
    println!("{}", Json::Array(views));
    Ok(())
}

fn show(args: &[String]) -> Result<(), String> {
    let options = Options::parse(args)?;
    let app_data = options.app_data()?;
    let id = options
        .value("id")
        .ok_or("--id is required for skills show")?;
    let store = open_store(&app_data)?;
    let skill = skills::load_skill(&app_data, id)?;
    let status = gate::gate_status(&store, &skill)?;
    println!("{}", skill.full_json(&status));
    Ok(())
}

fn pass_gate(args: &[String]) -> Result<(), String> {
    let options = Options::parse(args)?;
    let app_data = options.app_data()?;
    let id = options
        .value("id")
        .ok_or("--id is required for skills gate")?;
    let digest = options
        .value("digest")
        .ok_or("--digest is required for skills gate")?;
    let store = open_store(&app_data)?;
    let skill = skills::load_skill(&app_data, id)?;
    let status = gate::pass_gate(&store, &skill, digest)?;
    let value = Json::object(vec![
        ("skill_id", Json::string(&skill.id)),
        ("digest", Json::string(&skill.digest)),
        ("gate", status.to_json()),
    ]);
    println!("{value}");
    Ok(())
}

fn run_script(args: &[String]) -> Result<(), String> {
    let options = Options::parse(args)?;
    let app_data = options.app_data()?;
    let run_id = options
        .value("run-id")
        .ok_or("--run-id is required for skills run")?;
    let skill_id = options
        .value("skill")
        .ok_or("--skill is required for skills run")?;
    let script = options
        .value("script")
        .ok_or("--script is required for skills run")?;
    let store = open_store(&app_data)?;
    let policy_gate = Arc::new(PolicyGate::open(&app_data, Arc::clone(&store))?);
    let values: Vec<String> = options
        .values("arg")
        .into_iter()
        .map(str::to_string)
        .collect();
    let result = runner::invoke_script(runner::ScriptTask {
        app_data: &app_data,
        store,
        gate: policy_gate,
        run_id,
        skill_id,
        script_name: script,
        args: &values,
    })?;
    println!("{}", result.to_json());
    Ok(())
}
