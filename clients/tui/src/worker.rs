use crate::api;
use crate::api_work;
use crate::channel::DaemonClient;
use crate::events::{AppEvent, WorkerCommand};
use crate::model::RunSummary;
use crate::sse::{SseEvent, open_run_stream, pump_events};
use crate::work::approval::ApprovalView;
use serde_json::Value;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::Duration;
mod creator;
mod creator_plan;
mod export;
mod poll;
mod private;
mod setup;
mod skills;
mod voice;
use poll::{
    WorkerState, refresh_all, refresh_approvals, refresh_rules, refresh_spend, refresh_work,
};
use private::handle_private_command;
use setup::handle_setup_command;
pub fn spawn_worker(client: DaemonClient, tx: Sender<AppEvent>) -> Sender<WorkerCommand> {
    let (command_tx, command_rx) = mpsc::channel();
    thread::spawn(move || run_worker(client, command_rx, tx));
    command_tx
}
fn run_worker(client: DaemonClient, rx: Receiver<WorkerCommand>, tx: Sender<AppEvent>) {
    let mut work = WorkerState::new();
    while let Ok(command) = rx.recv() {
        match command {
            WorkerCommand::Stop => break,
            command => handle_command(&client, &tx, &mut work, command),
        }
    }
    voice::shutdown(&client, &mut work.voice);
    creator::shutdown(&mut work.creator);
    for stop in work.stops {
        stop.store(true, Ordering::SeqCst);
    }
}

fn handled_early(
    client: &DaemonClient,
    tx: &Sender<AppEvent>,
    work: &mut WorkerState,
    command: &WorkerCommand,
) -> bool {
    handle_setup_command(client, tx, work, command)
        || skills::handle(client, tx, command)
        || handle_private_command(client, tx, work, command)
        || voice::handle(client, tx, work, command)
        || creator::handle(client, tx, work, command)
        || creator_plan::handle(client, tx, command)
        || crate::abc::worker::early(client, tx, &mut work.abc, command)
}

fn handle_command(
    client: &DaemonClient,
    tx: &Sender<AppEvent>,
    work: &mut WorkerState,
    command: WorkerCommand,
) {
    if handled_early(client, tx, work, &command) {
        return;
    }
    match command {
        WorkerCommand::RefreshAll => refresh_all(client, tx, work),
        WorkerCommand::RefreshWork => refresh_work(client, tx, work),
        WorkerCommand::RefreshSpend => refresh_spend(client, tx, work),
        command @ (WorkerCommand::RefreshBrief
        | WorkerCommand::RefreshStatus
        | WorkerCommand::RefreshDigest
        | WorkerCommand::RefreshFeedInstructions
        | WorkerCommand::SaveFeedInstructions { .. }
        | WorkerCommand::RestoreFeedInstructions { .. }
        | WorkerCommand::RefreshSettings
        | WorkerCommand::RefreshProviders
        | WorkerCommand::RefreshRoutines) => handle_t5_command(client, tx, command),
        command @ (WorkerCommand::StartDaemon
        | WorkerCommand::StopDaemon
        | WorkerCommand::RestartDaemon
        | WorkerCommand::SendPrompt { .. }
        | WorkerCommand::CancelRun { .. }
        | WorkerCommand::RefreshDetail { .. }
        | WorkerCommand::RenameBot { .. }
        | WorkerCommand::UpdateCaps { .. }) => handle_simple_command(client, tx, command),
        WorkerCommand::Subscribe { run_id, after } => subscribe(client, tx, work, run_id, after),
        WorkerCommand::FetchRunDetail { run_id } => fetch_run_detail(client, tx, run_id),
        WorkerCommand::RefreshChats => refresh_chats(client, tx),
        WorkerCommand::UpdateBotModel {
            bot_id,
            provider,
            model,
            persistent,
            key,
        } => update_model(client, tx, &bot_id, &provider, &model, persistent, &key),
        WorkerCommand::DecideApproval {
            approval,
            decision,
            key,
        } => decide(client, tx, work, approval, decision, key),
        WorkerCommand::RevokeRule { rule_id, key } => revoke(client, tx, work, rule_id, key),
        WorkerCommand::EditRule {
            rule_id,
            patch,
            key,
        } => edit(client, tx, work, rule_id, patch, key),
        WorkerCommand::PatchBot { .. } | WorkerCommand::CreateBot { .. } => {
            handle_bot_command(client, tx, command);
        }
        command @ WorkerCommand::ExportSession { .. } => export::handle(client, tx, command),
        _ => {}
    }
}

fn fetch_run_detail(client: &DaemonClient, tx: &Sender<AppEvent>, run_id: String) {
    let result = api::fetch_detail(client, &run_id);
    let _ = tx.send(AppEvent::RunDetail { run_id, result });
}

fn handle_bot_command(client: &DaemonClient, tx: &Sender<AppEvent>, command: WorkerCommand) {
    match command {
        WorkerCommand::PatchBot { bot_id, patch, key } => {
            let _ = tx.send(AppEvent::BotPatched(api_work::patch_bot(
                client, &bot_id, &patch, &key,
            )));
        }
        WorkerCommand::CreateBot { body, key } => {
            let _ = tx.send(AppEvent::BotCreated(api_work::create_bot(
                client, &body, &key,
            )));
        }
        _ => {}
    }
}

fn handle_t5_command(client: &DaemonClient, tx: &Sender<AppEvent>, command: WorkerCommand) {
    match command {
        WorkerCommand::RefreshBrief => {
            let _ = tx.send(AppEvent::Brief(api::fetch_brief(client)));
        }
        WorkerCommand::RefreshStatus => {
            let _ = tx.send(AppEvent::Status(api::fetch_status(client)));
        }
        WorkerCommand::RefreshDigest => {
            let _ = tx.send(AppEvent::Digest(api::fetch_digest(client)));
        }
        WorkerCommand::RefreshFeedInstructions => {
            let _ = tx.send(AppEvent::FeedInstructions(
                api_work::fetch_feed_instructions(client),
            ));
        }
        WorkerCommand::SaveFeedInstructions { content, label } => {
            let _ = tx.send(AppEvent::FeedInstructionsSaved(
                api_work::save_feed_instructions(client, &content, label.as_deref()),
            ));
        }
        WorkerCommand::RestoreFeedInstructions { version_id } => {
            let _ = tx.send(AppEvent::FeedInstructionsRestored(
                api_work::restore_feed_instructions(client, &version_id),
            ));
        }
        WorkerCommand::RefreshSettings => {
            let _ = tx.send(AppEvent::Caps(api::fetch_caps(client)));
        }
        WorkerCommand::RefreshProviders => {
            let _ = tx.send(AppEvent::Providers(api::fetch_providers(client)));
            let _ = tx.send(AppEvent::Bots(api::fetch_bots(client)));
        }
        WorkerCommand::RefreshRoutines => {
            let _ = tx.send(AppEvent::Bots(api::fetch_bots(client)));
            let _ = tx.send(AppEvent::Digest(api::fetch_digest(client)));
        }
        _ => {}
    }
}

fn handle_simple_command(client: &DaemonClient, tx: &Sender<AppEvent>, command: WorkerCommand) {
    match command {
        WorkerCommand::StartDaemon => {
            let result = api::start_daemon(client);
            let _ = tx.send(AppEvent::DaemonStarted(result));
        }
        WorkerCommand::StopDaemon => {
            let result = api::stop_daemon(client);
            let _ = tx.send(AppEvent::DaemonStopped(result));
        }
        WorkerCommand::RestartDaemon => {
            let result = restart_daemon(client);
            let _ = tx.send(AppEvent::DaemonRestarted(result));
        }
        WorkerCommand::SendPrompt {
            prompt,
            bot_id,
            persistent,
        } => {
            let result = api::start_run(client, &prompt, &bot_id, persistent);
            let _ = tx.send(AppEvent::RunCreated(result));
        }
        WorkerCommand::CancelRun { run_id } => {
            let result = api::cancel_run(client, &run_id);
            let _ = tx.send(AppEvent::RunCancelled(result));
        }
        WorkerCommand::RefreshDetail { run_id } => {
            let result = api::fetch_detail(client, &run_id);
            let _ = tx.send(AppEvent::Detail(result));
        }
        WorkerCommand::RenameBot { bot_id, name } => {
            let result = api::rename_bot(client, &bot_id, &name);
            let _ = tx.send(AppEvent::BotRenamed(result));
        }
        WorkerCommand::UpdateCaps { caps, key } => {
            let result = api_work::update_caps(client, &caps, &key);
            let _ = tx.send(AppEvent::CapsUpdated(result));
        }
        _ => {}
    }
}

fn restart_daemon(
    client: &DaemonClient,
) -> Result<crate::model::DaemonStatus, crate::model::Problem> {
    api::stop_daemon(client).map_err(|problem| {
        crate::model::Problem::new(
            problem.status,
            "restart_failed",
            format!("stop before restart failed: {}", problem.text()),
        )
    })?;
    api::start_daemon(client)
}

fn update_model(
    client: &DaemonClient,
    tx: &Sender<AppEvent>,
    bot_id: &str,
    provider: &str,
    model: &str,
    persistent: bool,
    key: &str,
) {
    let result = api_work::update_bot_model(client, bot_id, provider, model, persistent, key);
    let _ = tx.send(AppEvent::BotModelUpdated(result));
    let _ = tx.send(AppEvent::Bots(api::fetch_bots(client)));
}

fn refresh_chats(client: &DaemonClient, tx: &Sender<AppEvent>) {
    let runs = match api::fetch_runs(client, 200) {
        Ok(runs) => runs,
        Err(problem) => {
            let _ = tx.send(AppEvent::Runs(Err(problem)));
            return;
        }
    };
    let details = runs
        .iter()
        .filter(|run| !run.id.is_empty())
        .map(|run| (run.id.clone(), api::fetch_detail(client, &run.id)))
        .collect();
    let _ = tx.send(AppEvent::Details(details));
    let _ = tx.send(AppEvent::Runs(Ok(runs)));
}

fn subscribe(
    client: &DaemonClient,
    tx: &Sender<AppEvent>,
    work: &mut WorkerState,
    run_id: String,
    after: u32,
) {
    for stop in work.stops.drain(..) {
        stop.store(true, Ordering::SeqCst);
    }
    let stop = Arc::new(AtomicBool::new(false));
    work.stops.push(Arc::clone(&stop));
    let client = client.clone();
    let tx = tx.clone();
    thread::spawn(move || stream_run(client, run_id, after, stop, tx));
}

fn decide(
    client: &DaemonClient,
    tx: &Sender<AppEvent>,
    work: &mut WorkerState,
    approval: ApprovalView,
    decision: String,
    key: String,
) {
    let result = api_work::decide_approval(client, &approval, &decision, &key);
    let _ = tx.send(AppEvent::ApprovalDecided {
        approval_id: approval.id.clone(),
        decision,
        key,
        result,
    });
    refresh_approvals(client, tx, work);
    refresh_rules(client, tx, work);
    let run_id = approval.run_id.clone();
    let detail = api::fetch_detail(client, &run_id);
    let _ = tx.send(AppEvent::RunDetail {
        run_id,
        result: detail,
    });
}

fn revoke(
    client: &DaemonClient,
    tx: &Sender<AppEvent>,
    work: &mut WorkerState,
    rule_id: String,
    key: String,
) {
    let result = api_work::revoke_rule(client, &rule_id, &key);
    let _ = tx.send(AppEvent::RuleChanged { rule_id, result });
    refresh_rules(client, tx, work);
}

fn edit(
    client: &DaemonClient,
    tx: &Sender<AppEvent>,
    work: &mut WorkerState,
    rule_id: String,
    patch: Value,
    key: String,
) {
    let result = api_work::edit_rule(client, &rule_id, &patch, &key);
    let _ = tx.send(AppEvent::RuleChanged { rule_id, result });
    refresh_rules(client, tx, work);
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
                    SseEvent::Voice { .. } | SseEvent::Media { .. } => {}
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
