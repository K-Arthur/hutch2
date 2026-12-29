//! Worker side of Settings · Computer use: reads the checks, the browsers
//! open now and one agent's access, and makes the two changes the screen
//! can ask for.

use std::sync::mpsc::Sender;

use crate::api_computer;
use crate::channel::DaemonClient;
use crate::events::{AppEvent, WorkerCommand};

pub(super) fn handle(
    client: &DaemonClient,
    tx: &Sender<AppEvent>,
    command: &WorkerCommand,
) -> bool {
    match command {
        WorkerCommand::RefreshComputer { agent } => {
            let _ = tx.send(AppEvent::ComputerDiagnostics(
                api_computer::fetch_diagnostics(client),
            ));
            sessions(client, tx);
            if let Some(agent) = agent {
                access(client, tx, agent);
            }
        }
        WorkerCommand::ComputerCheckAgain => {
            let _ = tx.send(AppEvent::ComputerDiagnostics(api_computer::check_again(
                client,
            )));
        }
        WorkerCommand::SetBrowser { bot_id, on, key } => {
            let result = api_computer::set_browser(client, bot_id, *on, key);
            let verb = if *on {
                "turn on the browser for"
            } else {
                "turn off the browser for"
            };
            let ok = result.is_ok();
            let _ = tx.send(AppEvent::ComputerChanged {
                verb: format!("{verb} {bot_id}"),
                result,
            });
            if ok {
                access(client, tx, bot_id);
            }
        }
        WorkerCommand::StopBrowser { bot_id } => {
            let result = api_computer::stop_browser(client, bot_id);
            let _ = tx.send(AppEvent::ComputerChanged {
                verb: format!("stop {bot_id}'s browser"),
                result,
            });
            sessions(client, tx);
        }
        WorkerCommand::OpenApprovalPicture { approval_id } => {
            let result = api_computer::open_approval_picture(client, approval_id);
            let _ = tx.send(AppEvent::ApprovalPicture(approval_id.clone(), result));
        }
        _ => return false,
    }
    true
}

fn sessions(client: &DaemonClient, tx: &Sender<AppEvent>) {
    let _ = tx.send(AppEvent::ComputerSessions(api_computer::fetch_sessions(
        client,
    )));
}

fn access(client: &DaemonClient, tx: &Sender<AppEvent>, agent: &str) {
    let _ = tx.send(AppEvent::ComputerAccess(api_computer::fetch_access(
        client, agent,
    )));
}
