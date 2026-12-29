//! Worker side of the Routines screen: the bots, the digest and the routine
//! files on refresh, and the two changes the screen can ask for.

use std::sync::mpsc::Sender;

use crate::api;
use crate::api_routines;
use crate::channel::DaemonClient;
use crate::events::{AppEvent, WorkerCommand};

pub(super) fn handle(
    client: &DaemonClient,
    tx: &Sender<AppEvent>,
    command: &WorkerCommand,
) -> bool {
    match command {
        WorkerCommand::RefreshRoutines => {
            let _ = tx.send(AppEvent::Bots(api::fetch_bots(client)));
            let _ = tx.send(AppEvent::Digest(api::fetch_digest(client)));
            refresh_files(client, tx);
            refresh_hooks(client, tx);
        }
        WorkerCommand::SaveRoutine { .. } | WorkerCommand::PreviewRoutine { .. } => {
            edit(client, tx, command);
        }
        WorkerCommand::IssueHookToken { bot_id, path, key } => {
            let result = api_routines::issue_hook_token(client, bot_id, path, key);
            let ok = result.is_ok();
            let _ = tx.send(AppEvent::HookTokenIssued(result));
            if ok {
                refresh_hooks(client, tx);
            }
        }
        WorkerCommand::RevokeHookToken { bot_id, path } => {
            let result = api_routines::revoke_hook_token(client, bot_id, path);
            let ok = result.is_ok();
            let _ = tx.send(AppEvent::HookTokenRevoked(result));
            if ok {
                refresh_hooks(client, tx);
            }
        }
        WorkerCommand::SetRoutineEnabled { id, enabled, key } => {
            let result = api_routines::set_routine_enabled(client, id, *enabled, key);
            changed(
                client,
                tx,
                id,
                if *enabled { "turn on" } else { "turn off" },
                result,
            );
        }
        WorkerCommand::RunRoutineNow { id, key } => {
            let result = api_routines::run_routine_now(client, id, key);
            changed(client, tx, id, "run", result);
        }
        WorkerCommand::FetchRoutineHistory { id } => {
            let _ = tx.send(AppEvent::RoutineHistory {
                id: id.clone(),
                result: api_routines::fetch_routine_history(client, id),
            });
        }
        _ => return false,
    }
    true
}

fn edit(client: &DaemonClient, tx: &Sender<AppEvent>, command: &WorkerCommand) {
    match command {
        WorkerCommand::SaveRoutine {
            id,
            create,
            body,
            key,
        } => {
            let result = api_routines::save_routine(client, id, *create, body, key);
            let ok = result.is_ok();
            let _ = tx.send(AppEvent::RoutineSaved(result));
            if ok {
                refresh_files(client, tx);
            }
        }
        WorkerCommand::PreviewRoutine { body } => {
            let result = api_routines::preview_routine(client, body);
            let _ = tx.send(AppEvent::RoutinePreview(result));
        }
        _ => {}
    }
}

fn refresh_hooks(client: &DaemonClient, tx: &Sender<AppEvent>) {
    let _ = tx.send(AppEvent::Hooks(api_routines::fetch_hooks(client)));
}

fn refresh_files(client: &DaemonClient, tx: &Sender<AppEvent>) {
    let _ = tx.send(AppEvent::RoutineFiles(api_routines::fetch_routine_files(
        client,
    )));
}

fn changed(
    client: &DaemonClient,
    tx: &Sender<AppEvent>,
    id: &str,
    verb: &str,
    result: Result<serde_json::Value, crate::model::Problem>,
) {
    let ok = result.is_ok();
    let _ = tx.send(AppEvent::RoutineChanged {
        id: id.to_string(),
        verb: verb.to_string(),
        result,
    });
    if ok {
        refresh_files(client, tx);
    }
}
