use std::sync::mpsc::Sender;

use crate::api;
use crate::api_keys;
use crate::channel::DaemonClient;
use crate::events::{AppEvent, WorkerCommand};

use super::poll::{WorkerState, refresh_setup_state};

pub(super) fn handle_setup_command(
    client: &DaemonClient,
    tx: &Sender<AppEvent>,
    work: &mut WorkerState,
    command: &WorkerCommand,
) -> bool {
    if handle_provider_command(client, tx, work, command) {
        return true;
    }
    handle_workspace_command(client, tx, work, command)
}

fn handle_provider_command(
    client: &DaemonClient,
    tx: &Sender<AppEvent>,
    work: &mut WorkerState,
    command: &WorkerCommand,
) -> bool {
    match command {
        WorkerCommand::ConnectProviderKey { provider, key } => {
            let result = if matches!(provider.as_str(), "opencode-go" | "commandcode") {
                api_keys::connect_plan_key(client, provider, key)
            } else {
                api::connect_provider_key(client, provider, key)
            };
            let _ = tx.send(AppEvent::ProviderConnected(result));
            refresh_setup_state(client, tx, work);
            true
        }
        WorkerCommand::CheckProviderKey { provider } => {
            let result = api_keys::check_provider_key(client, provider);
            let _ = tx.send(AppEvent::ProviderKeyChecked {
                provider: provider.clone(),
                result,
            });
            true
        }
        WorkerCommand::RemoveProviderKey { provider } => {
            let result = api_keys::remove_provider_key(client, provider);
            let _ = tx.send(AppEvent::ProviderKeyRemoved {
                provider: provider.clone(),
                result,
            });
            refresh_setup_state(client, tx, work);
            true
        }
        WorkerCommand::ProbeLocalModel { provider } => {
            let result = api::probe_local_model(client, provider);
            let _ = tx.send(AppEvent::LocalProbed(result));
            true
        }
        WorkerCommand::ConnectLocalModel { provider, model } => {
            let result = api::connect_local_model(client, provider, model);
            let _ = tx.send(AppEvent::LocalConnected(result));
            refresh_setup_state(client, tx, work);
            true
        }
        _ => false,
    }
}

fn handle_workspace_command(
    client: &DaemonClient,
    tx: &Sender<AppEvent>,
    work: &mut WorkerState,
    command: &WorkerCommand,
) -> bool {
    match command {
        WorkerCommand::SetWorkspace { path } => {
            let result = api::set_workspace(client, path);
            let _ = tx.send(AppEvent::WorkspaceSet(result));
            refresh_setup_state(client, tx, work);
            true
        }
        WorkerCommand::CreateMainBot { name } => {
            let result = api::create_main_bot(client, name);
            let _ = tx.send(AppEvent::MainBotCreated(result));
            refresh_setup_state(client, tx, work);
            true
        }
        _ => false,
    }
}
