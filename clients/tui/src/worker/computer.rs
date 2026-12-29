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
        WorkerCommand::AddComputerSite {
            bot_id,
            value,
            include_subdomains,
            key,
        } => add_site(client, tx, bot_id, value, *include_subdomains, key),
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
        _ => return handle_session(client, tx, command),
    }
    true
}

fn handle_session(client: &DaemonClient, tx: &Sender<AppEvent>, command: &WorkerCommand) -> bool {
    match command {
        WorkerCommand::TakeoverBrowser(bot_id) => changed(
            client,
            tx,
            api_computer::takeover(client, bot_id),
            format!("take over {bot_id}'s browser"),
        ),
        WorkerCommand::HandbackBrowser(bot_id) => changed(
            client,
            tx,
            api_computer::handback(client, bot_id),
            format!("hand back {bot_id}'s browser"),
        ),
        WorkerCommand::PauseBrowser(bot_id) => changed(
            client,
            tx,
            api_computer::pause(client, bot_id),
            format!("pause {bot_id}'s browser"),
        ),
        WorkerCommand::ResumeBrowser(bot_id) => changed(
            client,
            tx,
            api_computer::resume(client, bot_id),
            format!("resume {bot_id}'s browser"),
        ),
        WorkerCommand::FetchComputerScreen(run_id) => {
            let _ = tx.send(AppEvent::ComputerScreen(api_computer::fetch_run_screen(
                client, run_id,
            )));
        }
        _ => return false,
    }
    true
}

fn add_site(
    client: &DaemonClient,
    tx: &Sender<AppEvent>,
    bot_id: &str,
    value: &str,
    include_subdomains: bool,
    key: &str,
) {
    let result = api_computer::add_site(client, bot_id, value, include_subdomains, key);
    let ok = result.is_ok();
    let _ = tx.send(AppEvent::ComputerChanged {
        verb: format!("add {value} to {bot_id}'s allowed sites"),
        result,
    });
    if ok {
        access(client, tx, bot_id);
    }
}

fn changed(
    client: &DaemonClient,
    tx: &Sender<AppEvent>,
    result: Result<serde_json::Value, crate::model::Problem>,
    verb: String,
) {
    let _ = tx.send(AppEvent::ComputerChanged { verb, result });
    sessions(client, tx);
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
