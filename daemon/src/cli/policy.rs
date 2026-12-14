use std::path::Path;
use std::sync::Arc;

use hutch_daemon::json::{self, Json};
use hutch_daemon::policy::{ApprovalState, GateOutcome, PolicyGate, bridge};
use hutch_daemon::store::{RunStart, Store};
use hutch_daemon::supervisor::paths;

use super::options::Options;

pub fn run(args: &[String]) -> Result<(), String> {
    let command = args.first().map(String::as_str).unwrap_or("help");
    let rest = if args.is_empty() { &[][..] } else { &args[1..] };
    match command {
        "check" => check(rest),
        "decide" => decide(rest),
        "queue" => queue(rest),
        "help" | "--help" | "-h" => {
            println!("{}", help_text());
            Ok(())
        }
        other => Err(format!(
            "unknown policy command: {other}\n\n{}",
            help_text()
        )),
    }
}

fn check(args: &[String]) -> Result<(), String> {
    let options = Options::parse(args)?;
    let app_data = options.app_data()?;
    let run_id = options
        .value("run-id")
        .ok_or("--run-id is required for policy check")?;
    let request_path = options
        .value("acp-request")
        .ok_or("--acp-request is required for policy check")?;
    let store = Arc::new(
        Store::open(paths::transcript_path(&app_data)).map_err(|error| error.to_string())?,
    );
    let now = hutch_daemon::time::now_rfc3339();
    ensure_run(&store, &options, run_id, &now)?;
    let gate = PolicyGate::open(&app_data, Arc::clone(&store))?;
    let text = std::fs::read_to_string(Path::new(request_path))
        .map_err(|error| format!("cannot read {request_path}: {error}"))?;
    let params =
        json::parse(&text).map_err(|error| format!("invalid ACP request JSON: {error}"))?;
    let permission = bridge::parse_permission(&params)?;
    let outcome = gate.evaluate(&permission, run_id, &now)?;
    let (decision, approval_id) = match outcome {
        GateOutcome::Immediate(decision) => (decision, Json::Null),
        GateOutcome::Parked { decision, approval } => (decision, Json::string(&approval.id)),
    };
    let value = Json::object(vec![
        ("decision", bridge::decision_json(&decision)),
        ("approval_id", approval_id),
        (
            "policy",
            Json::object(vec![
                ("available", Json::from(gate.files().config.available)),
                (
                    "notes",
                    Json::Array(gate.files().notes.iter().map(Json::string).collect()),
                ),
            ]),
        ),
    ]);
    println!("{value}");
    Ok(())
}

fn ensure_run(store: &Store, options: &Options, run_id: &str, now: &str) -> Result<(), String> {
    if store
        .run(run_id)
        .map_err(|error| error.to_string())?
        .is_some()
    {
        return Ok(());
    }
    let prompt = options.value("prompt").unwrap_or("policy evidence harness");
    let bot_id = options.value("bot-id").unwrap_or("default");
    store
        .start_run(RunStart {
            run_id: run_id.to_string(),
            session_id: options.value("session-id").map(str::to_string),
            prompt: prompt.to_string(),
            bot_id: bot_id.to_string(),
            backend: "zeroclaw".to_string(),
            provider: options
                .value("provider")
                .unwrap_or("unconfigured")
                .to_string(),
            model: options.value("model").unwrap_or("unconfigured").to_string(),
            routing_chain: Vec::new(),
            routing_index: 0,
            turn: 1,
            occurred_at: now.to_string(),
        })
        .map(|_| ())
        .map_err(|error| error.to_string())
}

fn decide(args: &[String]) -> Result<(), String> {
    let options = Options::parse(args)?;
    let app_data = options.app_data()?;
    let approval_id = options
        .value("approval-id")
        .ok_or("--approval-id is required for policy decide")?;
    let decision = options
        .value("decision")
        .ok_or("--decision is required for policy decide")?;
    let decided_by = options.value("decided-by").unwrap_or("test-harness");
    let store = Arc::new(
        Store::open(paths::transcript_path(&app_data)).map_err(|error| error.to_string())?,
    );
    let gate = PolicyGate::open(&app_data, store)?;
    let approval = gate.decide(approval_id, decision, decided_by)?;
    println!("{}", approval.to_json());
    Ok(())
}

fn queue(args: &[String]) -> Result<(), String> {
    let options = Options::parse(args)?;
    let app_data = options.app_data()?;
    let state = match options.value("state") {
        Some(value) => Some(
            ApprovalState::parse(value).ok_or_else(|| format!("unknown approval state {value}"))?,
        ),
        None => None,
    };
    let store = Arc::new(
        Store::open(paths::transcript_path(&app_data)).map_err(|error| error.to_string())?,
    );
    let gate = PolicyGate::open(&app_data, store)?;
    let approvals = gate.approvals(state)?;
    let value = Json::Array(
        approvals
            .iter()
            .map(|approval| approval.to_json())
            .collect(),
    );
    println!("{value}");
    Ok(())
}

fn help_text() -> &'static str {
    "hutch-daemon policy <command>

Commands:
  check --run-id ID --acp-request FILE [--app-data PATH] [--session-id ID]
        [--bot-id ID] [--prompt TEXT] [--provider NAME] [--model NAME]
      Evaluate one ACP permission request through the real C2 engine and the
      append-only store. Prints the C2 decision and the parked approval id.
  decide --approval-id ID --decision approve_once|approve_class|deny
         [--decided-by ID] [--app-data PATH]
      Apply a decision to a parked approval and print the C1 approval.
  queue [--state pending|approved|denied|expired|withdrawn] [--app-data PATH]
      Print the C1 approval queue from the store."
}
