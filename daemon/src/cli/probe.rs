use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use hutch_daemon::instance::{Guarded, Role, claim};
use hutch_daemon::json::Json;
use hutch_daemon::supervisor::{
    DaemonState, Failure, Pin, PromptTurn, RunRecord, RunState, StartReceipt, Status, Supervisor,
    SupervisorConfig, installed_record,
};

use crate::proc;

use super::options::Options;

#[derive(Clone, Copy, PartialEq)]
enum Output {
    Json,
    Human,
}

pub fn run(args: &[String]) -> Result<(), String> {
    let options = Options::parse(args)?;
    let output = output_mode(&options);
    let (mut supervisor, pin, app_data) = build_supervisor(&options, output)?;
    install_if_requested(&mut supervisor, &options, &pin, &app_data, output)?;
    let started = supervisor
        .start()
        .map_err(|error| emit_error(output, error.to_string()))?;
    emit_ready(output, &started, false);
    let run_enabled = !options.flag("no-run");
    let mut seen = HashMap::new();
    if run_enabled {
        start_run(&mut supervisor, output, &mut seen)
            .map_err(|message| emit_error(output, message))?;
    }
    let hold = Duration::from_millis(options.u64("hold-ms", 0)?);
    let memory_after = options.optional_u64("memory-after-ms")?;
    watch(
        &mut supervisor,
        output,
        run_enabled,
        hold,
        memory_after,
        started.pid,
        &mut seen,
    );
    finish(&mut supervisor, output, &mut seen);
    Ok(())
}

fn output_mode(options: &Options) -> Output {
    if options.flag("json") {
        Output::Json
    } else {
        Output::Human
    }
}

fn build_supervisor(
    options: &Options,
    output: Output,
) -> Result<(Guarded<Supervisor>, Pin, PathBuf), String> {
    let app_data = options.app_data()?;
    let pin = options.pin()?;
    let instance = claim(&app_data, Role::Probe).map_err(|message| emit_error(output, message))?;
    let mut config = SupervisorConfig::new(app_data.clone());
    config.pin = pin.clone();
    if let Some(directory) = options.value("config-dir") {
        config.config_dir = Some(PathBuf::from(directory));
    }
    if options.flag("no-health") {
        config.health_interval = Duration::from_secs(3_600);
    }
    let supervisor =
        Supervisor::new(config).map_err(|error| emit_error(output, error.to_string()))?;
    // The folder stays held until the supervisor, and so its engine, is gone.
    Ok((instance.guarding(supervisor), pin, app_data))
}

fn install_if_requested(
    supervisor: &mut Supervisor,
    options: &Options,
    pin: &Pin,
    app_data: &Path,
    output: Output,
) -> Result<(), String> {
    let Some(source) = options.value("source") else {
        return Ok(());
    };
    let installed =
        installed_record(app_data).map_err(|error| emit_error(output, error.to_string()))?;
    if options.flag("reinstall") || installed.is_none() {
        supervisor
            .install(Path::new(source), pin)
            .map_err(|error| emit_error(output, error.to_string()))?;
    }
    Ok(())
}

fn start_run(
    supervisor: &mut Supervisor,
    output: Output,
    seen: &mut HashMap<String, RunState>,
) -> Result<(), String> {
    let run = supervisor
        .begin_run(PromptTurn::probe())
        .map_err(|error| error.to_string())?;
    emit_run(output, &run);
    seen.insert(run.run_id.clone(), run.state);
    Ok(())
}

fn watch(
    supervisor: &mut Supervisor,
    output: Output,
    run_enabled: bool,
    hold: Duration,
    memory_after: Option<u64>,
    initial_pid: u32,
    seen: &mut HashMap<String, RunState>,
) {
    let began = Instant::now();
    let mut last_pid = initial_pid;
    let mut last_daemon = supervisor.status().daemon;
    let mut last_failure: Option<String> = None;
    let mut memory_done = false;
    while began.elapsed() < hold {
        if let Some(after) = memory_after
            && !memory_done
            && began.elapsed().as_millis() >= u128::from(after)
        {
            memory_done = true;
            emit_memory(output, last_pid, began.elapsed());
        }
        let status = supervisor.status();
        if status.daemon != last_daemon {
            emit_daemon(output, status.daemon);
            last_daemon = status.daemon;
        }
        if status.daemon == DaemonState::Ready
            && let Some(pid) = status.pid
            && pid != last_pid
        {
            last_pid = pid;
            let latency = status.last_restart_to_ready_ms.unwrap_or(0);
            emit_restart_ready(output, pid, latency);
            if run_enabled && let Err(message) = start_run(supervisor, output, seen) {
                emit_error_event(output, &message);
            }
        }
        emit_run_changes(output, &status, seen);
        emit_new_failure(output, &status, &mut last_failure);
        thread::sleep(Duration::from_millis(20));
    }
}

fn finish(supervisor: &mut Supervisor, output: Output, seen: &mut HashMap<String, RunState>) {
    let stop_result = supervisor.stop();
    let status = supervisor.status();
    emit_run_changes(output, &status, seen);
    match stop_result {
        Ok(receipt) => emit(
            output,
            "stopped",
            vec![("was_running", Json::from(receipt.was_running))],
        ),
        Err(error) => emit_error_event(output, &error.to_string()),
    }
    emit(output, "summary", vec![("status", status.to_json())]);
}

fn emit_ready(output: Output, receipt: &StartReceipt, restart: bool) {
    emit(
        output,
        "ready",
        vec![
            ("pid", Json::from(receipt.pid)),
            ("start_to_ready_ms", Json::from(receipt.start_to_ready_ms)),
            ("restart", Json::from(restart)),
        ],
    );
}

fn emit_restart_ready(output: Output, pid: u32, restart_to_ready_ms: u64) {
    emit(
        output,
        "ready",
        vec![
            ("pid", Json::from(pid)),
            ("start_to_ready_ms", Json::from(restart_to_ready_ms)),
            ("restart", Json::from(true)),
        ],
    );
}

fn emit_run(output: Output, run: &RunRecord) {
    emit(
        output,
        "run",
        vec![
            ("run_id", Json::string(&run.run_id)),
            ("session_id", Json::from(run.session_id.clone())),
            ("state", Json::string(run.state.as_str())),
        ],
    );
}

fn emit_daemon(output: Output, state: DaemonState) {
    emit(
        output,
        "daemon",
        vec![("state", Json::string(state.as_str()))],
    );
}

fn emit_run_changes(output: Output, status: &Status, seen: &mut HashMap<String, RunState>) {
    for run in &status.runs {
        if seen.get(&run.run_id) != Some(&run.state) {
            emit(
                output,
                "run_state",
                vec![
                    ("run_id", Json::string(&run.run_id)),
                    ("session_id", Json::from(run.session_id.clone())),
                    ("state", Json::string(run.state.as_str())),
                    ("detail", Json::from(run.detail.clone())),
                ],
            );
            seen.insert(run.run_id.clone(), run.state);
        }
    }
}

fn emit_new_failure(output: Output, status: &Status, last: &mut Option<String>) {
    let Some(failure) = &status.failure else {
        return;
    };
    let key = format!("{}:{}", failure.kind.as_str(), failure.message);
    if last.as_deref() == Some(key.as_str()) {
        return;
    }
    emit_failure(output, failure);
    *last = Some(key);
}

fn emit_failure(output: Output, failure: &Failure) {
    emit(
        output,
        "failure",
        vec![
            ("kind", Json::string(failure.kind.as_str())),
            ("message", Json::string(&failure.message)),
            (
                "log_tail",
                Json::Array(failure.log_tail.iter().map(Json::from).collect()),
            ),
            ("at", Json::string(&failure.at)),
        ],
    );
}

fn emit_memory(output: Output, pid: u32, after_ready: Duration) {
    let after = after_ready.as_millis() as u64;
    match proc::sample(pid) {
        Some(sample) => emit(
            output,
            "memory",
            vec![
                ("pid", Json::from(pid)),
                ("after_ready_ms", Json::from(after)),
                ("rss_kb", Json::from(sample.rss_kb)),
                ("pss_kb", Json::from(sample.pss_kb)),
                ("swap_kb", Json::from(sample.swap_kb)),
                ("process_count", Json::from(sample.process_count)),
            ],
        ),
        None => emit(
            output,
            "memory",
            vec![
                ("pid", Json::from(pid)),
                ("after_ready_ms", Json::from(after)),
                ("supported", Json::from(false)),
            ],
        ),
    }
}

fn emit_error(output: Output, message: String) -> String {
    emit_error_event(output, &message);
    message
}

fn emit_error_event(output: Output, message: &str) {
    emit(output, "error", vec![("message", Json::string(message))]);
}

fn emit(output: Output, event: &str, fields: Vec<(&str, Json)>) {
    let mut entries = vec![("event", Json::string(event))];
    entries.extend(fields);
    let value = Json::object(entries);
    match output {
        Output::Json => println!("{value}"),
        Output::Human => println!("{}", human(event, &value)),
    }
}

fn human(event: &str, value: &Json) -> String {
    match event {
        "ready" => {
            let restart = if text(value, "restart") == "true" {
                " (restart)"
            } else {
                ""
            };
            format!(
                "ready pid={} start-to-ready={}ms{restart}",
                text(value, "pid"),
                text(value, "start_to_ready_ms")
            )
        }
        "run" => format!(
            "run {} state={} session={}",
            text(value, "run_id"),
            text(value, "state"),
            text(value, "session_id")
        ),
        "run_state" => format!(
            "run {} state={}",
            text(value, "run_id"),
            text(value, "state")
        ),
        "daemon" => format!("daemon {}", text(value, "state")),
        "failure" => format!(
            "failure {}: {}",
            text(value, "kind"),
            text(value, "message")
        ),
        "memory" => format!(
            "memory rss={}kB pss={}kB swap={}kB processes={}",
            text(value, "rss_kb"),
            text(value, "pss_kb"),
            text(value, "swap_kb"),
            text(value, "process_count")
        ),
        "stopped" => "stopped".to_string(),
        "summary" => format!("summary {value}"),
        "error" => format!("error: {}", text(value, "message")),
        other => format!("{other} {value}"),
    }
}

fn text(value: &Json, key: &str) -> String {
    match value.get(key) {
        Some(Json::String(text)) => text.clone(),
        Some(other) => other.to_string(),
        None => "-".to_string(),
    }
}
