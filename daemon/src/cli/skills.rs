use std::sync::Arc;

use hutch_daemon::json::Json;
use hutch_daemon::policy::PolicyGate;
use hutch_daemon::skills::{self, SkillSession, gate, runner};
use hutch_daemon::store::Store;
use hutch_daemon::supervisor::paths;

use super::options::Options;

const HELP: &str = "hutch-daemon skills <command>

Commands:
  list [--app-data PATH]
      List skills with metadata, source, enable state, scripts and first-use gate state.
  show --id ID [--app-data PATH]
      Show the full skill contents: instructions and every file and script.
  gate --id ID --digest DIGEST [--app-data PATH]
      Record the first-use gate pass for the shown digest.
  enable --id ID | disable --id ID [--app-data PATH]
      Enable or disable a discovered skill without deleting its folder.
  reload [--app-data PATH]
      Re-scan and validate every discovered skill.
  use --id ID [--run-id ID] [--app-data PATH]
      Activate one skill and print its full instructions (on-demand disclosure).
  read --id ID --path PATH [--run-id ID] [--app-data PATH]
      Read one references/ or assets/ text file on demand with budgets.
  run --run-id ID --skill ID --script NAME [--arg VALUE ...] [--app-data PATH]
      Propose and execute a skill script through the policy engine.";

pub fn run(args: &[String]) -> Result<(), String> {
    let command = args.first().map(String::as_str).unwrap_or("help");
    let rest = if args.is_empty() { &[][..] } else { &args[1..] };
    match command {
        "list" | "catalog" => list(rest),
        "show" => show(rest),
        "gate" => pass_gate(rest),
        "enable" => set_enabled(rest, true),
        "disable" => set_enabled(rest, false),
        "reload" => reload(rest),
        "use" => use_skill(rest),
        "read" => read_reference(rest),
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
    println!("{}", skills::catalog_json(&app_data, &store)?);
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

fn set_enabled(args: &[String], enabled: bool) -> Result<(), String> {
    let options = Options::parse(args)?;
    let app_data = options.app_data()?;
    let id = options
        .value("id")
        .ok_or("--id is required for skills enable/disable")?;
    let changed = skills::set_enabled(&app_data, id, enabled)?;
    let value = Json::object(vec![
        ("skill_id", Json::string(id)),
        ("enabled", Json::from(enabled)),
        ("changed", Json::from(changed)),
    ]);
    println!("{value}");
    Ok(())
}

fn reload(args: &[String]) -> Result<(), String> {
    let options = Options::parse(args)?;
    let app_data = options.app_data()?;
    let store = open_store(&app_data)?;
    println!("{}", skills::reload(&app_data, &store)?);
    Ok(())
}

fn use_skill(args: &[String]) -> Result<(), String> {
    let options = Options::parse(args)?;
    let app_data = options.app_data()?;
    let id = options
        .value("id")
        .ok_or("--id is required for skills use")?;
    let store = open_store(&app_data)?;
    let mut session = SkillSession::new();
    let active = match options.value("run-id") {
        Some(run_id)
            if store
                .run(run_id)
                .map_err(|error| error.to_string())?
                .is_some() =>
        {
            session.activate_for_run(&app_data, &store, run_id, id)?
        }
        _ => session.activate(&app_data, &store, None, id)?,
    };
    println!("{}", active.to_json());
    Ok(())
}

fn read_reference(args: &[String]) -> Result<(), String> {
    let options = Options::parse(args)?;
    let app_data = options.app_data()?;
    let id = options
        .value("id")
        .ok_or("--id is required for skills read")?;
    let path = options
        .value("path")
        .ok_or("--path is required for skills read")?;
    let store = open_store(&app_data)?;
    let mut session = SkillSession::new();
    let read = match options.value("run-id") {
        Some(run_id)
            if store
                .run(run_id)
                .map_err(|error| error.to_string())?
                .is_some() =>
        {
            session.read_reference_for_run(&app_data, &store, run_id, id, path)?
        }
        _ => session.read_reference(&app_data, &store, None, id, path)?,
    };
    println!("{}", read.to_json());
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
