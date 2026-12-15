use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::api;
use crate::channel::DaemonClient;
use crate::events::{AppEvent, WorkerCommand};
use crate::model::RunSummary;
use crate::sse::{SseEvent, open_run_stream, pump_events};

const POLL_INTERVAL: Duration = Duration::from_secs(1);

pub fn spawn_worker(client: DaemonClient, tx: Sender<AppEvent>) -> Sender<WorkerCommand> {
    let (command_tx, command_rx) = mpsc::channel();
    thread::spawn(move || run_worker(client, command_rx, tx));
    command_tx
}

fn run_worker(client: DaemonClient, rx: Receiver<WorkerCommand>, tx: Sender<AppEvent>) {
    let mut stops: Vec<Arc<AtomicBool>> = Vec::new();
    let mut last_status: Option<crate::model::DaemonStatus> = None;
    let mut last_status_error: Option<String> = None;
    let mut next_poll = Instant::now() + POLL_INTERVAL;
    loop {
        let timeout = next_poll.saturating_duration_since(Instant::now());
        match rx.recv_timeout(timeout) {
            Ok(WorkerCommand::Stop) => break,
            Ok(command) => handle_command(&client, &tx, &mut stops, command),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        if Instant::now() >= next_poll {
            poll_status(&client, &tx, &mut last_status, &mut last_status_error);
            next_poll = Instant::now() + POLL_INTERVAL;
        }
    }
    for stop in stops {
        stop.store(true, Ordering::SeqCst);
    }
}

fn poll_status(
    client: &DaemonClient,
    tx: &Sender<AppEvent>,
    last_status: &mut Option<crate::model::DaemonStatus>,
    last_error: &mut Option<String>,
) {
    match api::fetch_status(client) {
        Ok(status) => {
            *last_error = None;
            if last_status.as_ref() != Some(&status) {
                *last_status = Some(status.clone());
                let _ = tx.send(AppEvent::Status(Ok(status)));
            }
        }
        Err(problem) => {
            let text = problem.text();
            if last_error.as_deref() != Some(text.as_str()) {
                *last_error = Some(text);
                let _ = tx.send(AppEvent::Status(Err(problem)));
            }
        }
    }
}

fn handle_command(
    client: &DaemonClient,
    tx: &Sender<AppEvent>,
    stops: &mut Vec<Arc<AtomicBool>>,
    command: WorkerCommand,
) {
    match command {
        WorkerCommand::RefreshAll => refresh_all(client, tx),
        WorkerCommand::StartDaemon => {
            let result = api::start_daemon(client);
            let _ = tx.send(AppEvent::DaemonStarted(result));
        }
        WorkerCommand::SendPrompt { prompt, bot_id } => {
            let result = api::start_run(client, &prompt, &bot_id);
            let _ = tx.send(AppEvent::RunCreated(result));
        }
        WorkerCommand::CancelRun { run_id } => {
            let result = api::cancel_run(client, &run_id);
            let _ = tx.send(AppEvent::RunCancelled(result));
        }
        WorkerCommand::Subscribe { run_id, after } => {
            for stop in stops.drain(..) {
                stop.store(true, Ordering::SeqCst);
            }
            let stop = Arc::new(AtomicBool::new(false));
            stops.push(Arc::clone(&stop));
            let client = client.clone();
            let tx = tx.clone();
            thread::spawn(move || stream_run(client, run_id, after, stop, tx));
        }
        WorkerCommand::RefreshDetail { run_id } => {
            let result = api::fetch_detail(client, &run_id);
            let _ = tx.send(AppEvent::Detail(result));
        }
        WorkerCommand::RenameBot { bot_id, name } => {
            let result = api::rename_bot(client, &bot_id, &name);
            let _ = tx.send(AppEvent::BotRenamed(result));
        }
        WorkerCommand::Stop => {}
    }
}

fn refresh_all(client: &DaemonClient, tx: &Sender<AppEvent>) {
    let _ = tx.send(AppEvent::Status(api::fetch_status(client)));
    let _ = tx.send(AppEvent::DefaultBot(api::fetch_default_bot(client)));
    let _ = tx.send(AppEvent::Bots(api::fetch_bots(client)));
    let _ = tx.send(AppEvent::Providers(api::fetch_providers(client)));
    let caps = api::fetch_caps(client);
    let caps_snapshot = caps.as_ref().ok().cloned();
    let _ = tx.send(AppEvent::Caps(caps));
    let runs = api::fetch_runs(client, 200);
    let runs_snapshot = runs.as_ref().ok().cloned();
    let _ = tx.send(AppEvent::Runs(runs));
    if let Some(runs) = runs_snapshot {
        if let Some(run) = latest_main_run(&runs) {
            let _ = tx.send(AppEvent::Detail(api::fetch_detail(client, &run.id)));
        }
        let spend = api::fetch_spend(client, &runs, caps_snapshot.as_ref());
        let _ = tx.send(AppEvent::Spend(spend));
    }
}

pub fn latest_main_run(runs: &[RunSummary]) -> Option<&RunSummary> {
    runs.iter()
        .find(|run| run.bot_id == "default" || run.bot_id == "hutch")
        .or_else(|| runs.first())
}

fn stream_run(
    client: DaemonClient,
    run_id: String,
    after: u32,
    stop: Arc<AtomicBool>,
    tx: Sender<AppEvent>,
) {
    let mut last = after;
    while !stop.load(Ordering::SeqCst) {
        match open_run_stream(&client, &run_id, last, Duration::from_secs(2)) {
            Ok(mut stream) => {
                let mut on_event = |event: SseEvent| match event {
                    SseEvent::Record(value) => {
                        if let Some(seq) = value.get("run_seq").and_then(Value::as_u64) {
                            last = last.max(seq as u32);
                        }
                        let ended = value.get("type").and_then(Value::as_str) == Some("run.ended");
                        let _ = tx.send(AppEvent::SseRecord(value));
                        if ended {
                            stop.store(true, Ordering::SeqCst);
                        }
                    }
                    SseEvent::State(value) => {
                        let terminal = value
                            .get("terminal")
                            .and_then(Value::as_bool)
                            .unwrap_or(false);
                        let _ = tx.send(AppEvent::SseState(value));
                        if terminal {
                            stop.store(true, Ordering::SeqCst);
                        }
                    }
                };
                if let Err(message) = pump_events(&mut stream, &stop, &mut on_event)
                    && !stop.load(Ordering::SeqCst)
                {
                    let _ = tx.send(AppEvent::SseError {
                        run_id: run_id.clone(),
                        message,
                    });
                }
            }
            Err(problem) => {
                if !stop.load(Ordering::SeqCst) {
                    let _ = tx.send(AppEvent::SseError {
                        run_id: run_id.clone(),
                        message: problem.text(),
                    });
                }
            }
        }
        if stop.load(Ordering::SeqCst) {
            break;
        }
        thread::sleep(Duration::from_millis(250));
    }
}
