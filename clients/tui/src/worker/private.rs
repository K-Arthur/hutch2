use std::sync::mpsc::Sender;

use crate::api;
use crate::channel::DaemonClient;
use crate::events::{AppEvent, WorkerCommand};

use super::poll::WorkerState;

pub(super) fn handle_private_command(
    client: &DaemonClient,
    tx: &Sender<AppEvent>,
    work: &mut WorkerState,
    command: &WorkerCommand,
) -> bool {
    match command {
        WorkerCommand::FetchPrivateModel {
            bot_id,
            provider,
            model,
        } => {
            let _ = tx.send(AppEvent::PrivateModel(api::fetch_private_model(
                client,
                bot_id,
                provider.as_deref(),
                model.as_deref(),
            )));
            true
        }
        WorkerCommand::StartPrivateRun {
            prompt,
            bot_id,
            provider,
            model,
        } => {
            let result = api::start_private_run(client, prompt, bot_id, provider, model);
            let _ = tx.send(AppEvent::PrivateRunCreated(result));
            true
        }
        WorkerCommand::TrackPrivateRun { run_id } => {
            work.tracked_private = run_id.clone();
            if let Some(id) = work.tracked_private.clone() {
                let result = api::fetch_detail(client, &id);
                let _ = tx.send(AppEvent::RunDetail { run_id: id, result });
            }
            true
        }
        _ => false,
    }
}
