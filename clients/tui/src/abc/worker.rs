//! Runs [`AbcCommand`]s on the worker thread and answers with [`AbcEvent`]s.
//! Every failure travels back as the daemon's problem, to be shown on the
//! screen that asked.
use std::fs;
use std::io::Write;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;

use serde_json::{Value, json};

use super::api::{self, PACKAGE_LIMIT};
use super::model::{Conversation, Message};
use super::{AbcCommand, AbcEvent, stream};
use crate::channel::DaemonClient;
use crate::events::AppEvent;
use crate::model::Problem;

/// The live conversation stream, if one is open.
#[derive(Default)]
pub struct AbcWorker {
    watching: Option<Arc<AtomicBool>>,
}

impl AbcWorker {
    pub fn shutdown(&mut self) {
        if let Some(stop) = self.watching.take() {
            stop.store(true, Ordering::SeqCst);
        }
    }
}

/// The worker going away closes the conversation stream with it.
impl Drop for AbcWorker {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Takes an agents, conversations or bot-package command off the worker.
pub fn early(
    client: &DaemonClient,
    tx: &Sender<AppEvent>,
    work: &mut AbcWorker,
    command: &crate::events::WorkerCommand,
) -> bool {
    let crate::events::WorkerCommand::Abc(command) = command else {
        return false;
    };
    handle(client, tx, work, command.clone());
    true
}

fn send(tx: &Sender<AppEvent>, event: AbcEvent) {
    // A closed channel means the app is quitting.
    let _ = tx.send(AppEvent::Abc(event));
}

pub fn handle(
    client: &DaemonClient,
    tx: &Sender<AppEvent>,
    work: &mut AbcWorker,
    command: AbcCommand,
) {
    match command {
        AbcCommand::Watch { id, after } => {
            work.shutdown();
            let stop = Arc::new(AtomicBool::new(false));
            stream::watch(client.clone(), tx.clone(), id, after, Arc::clone(&stop));
            work.watching = Some(stop);
        }
        AbcCommand::Unwatch => work.shutdown(),
        command => {
            let agents_change = matches!(
                command,
                AbcCommand::CreateAgent { .. }
                    | AbcCommand::CloneAgent { .. }
                    | AbcCommand::SetAgentState { .. }
                    | AbcCommand::SaveAgent { .. }
                    | AbcCommand::Install { .. }
                    | AbcCommand::AcceptUpdate { .. }
                    | AbcCommand::RemovePackage { .. }
            );
            send(tx, run(client, command));
            if agents_change {
                // The roster draws from /v1/bots, so it is read again too.
                let _ = tx.send(AppEvent::Bots(crate::api::fetch_bots(client)));
            }
        }
    }
}

fn run(client: &DaemonClient, command: AbcCommand) -> AbcEvent {
    match command {
        AbcCommand::RefreshAgents { archived } => AbcEvent::Agents {
            archived,
            result: api::agents(client, archived),
        },
        AbcCommand::RefreshTemplates => AbcEvent::Templates(api::templates(client)),
        AbcCommand::CreateAgent { body, key } => AbcEvent::AgentChanged {
            what: "added",
            result: api::create_agent(client, &body, &key),
        },
        AbcCommand::CloneAgent { source, body, key } => AbcEvent::AgentChanged {
            what: "duplicated",
            result: api::clone_agent(client, &source, &body, &key),
        },
        AbcCommand::SetAgentState { id, state, key } => AbcEvent::AgentChanged {
            what: if state == "archived" {
                "archived"
            } else {
                "restored"
            },
            result: api::set_agent_state(client, &id, &state, &key),
        },
        AbcCommand::LoadAgent { id } => AbcEvent::AgentLoaded(api::agent(client, &id)),
        AbcCommand::SaveAgent { id, body, key } => {
            AbcEvent::AgentSaved(api::patch_agent(client, &id, &body, &key))
        }
        command => run_conversation(client, command),
    }
}

fn run_conversation(client: &DaemonClient, command: AbcCommand) -> AbcEvent {
    match command {
        AbcCommand::RefreshConversations { query } => {
            AbcEvent::Conversations(api::conversations(client, &query))
        }
        AbcCommand::CreateConversation { body, key } => {
            AbcEvent::Created(api::create_conversation(client, &body, &key))
        }
        AbcCommand::Open { id } => {
            let result = api::conversation(client, &id)
                .and_then(|conversation| Ok((conversation, api::messages(client, &id)?)));
            AbcEvent::Opened { id, result }
        }
        AbcCommand::OpenDirect { agent_id, key } => AbcEvent::Opened {
            id: format!("direct:{agent_id}"),
            result: open_direct(client, &agent_id, &key),
        },
        AbcCommand::Post { id, text, key } => {
            let result = api::post_message(client, &id, &text, &key);
            AbcEvent::Posted { id, text, result }
        }
        AbcCommand::Cancel { id, key } => AbcEvent::Cancelled(api::cancel(client, &id, &key)),
        AbcCommand::Patch { id, patch, key } => AbcEvent::Updated {
            what: "changed",
            result: api::patch_conversation(client, &id, &patch, &key),
        },
        AbcCommand::AddMember { id, agent_id, key } => AbcEvent::Updated {
            what: "added to the group",
            result: api::add_participant(client, &id, &agent_id, &key),
        },
        AbcCommand::RemoveMember { id, agent_id, key } => AbcEvent::Updated {
            what: "removed from the group",
            result: api::remove_participant(client, &id, &agent_id, &key),
        },
        AbcCommand::Handoff { id, body, key } => {
            AbcEvent::HandedOff(api::handoff(client, &id, &body, &key))
        }
        AbcCommand::Import { chats, key } => AbcEvent::Imported(api::import(client, &chats, &key)),
        command => run_package(client, command),
    }
}

/// The newest direct conversation with the agent, or a new one.
fn open_direct(
    client: &DaemonClient,
    agent_id: &str,
    key: &str,
) -> Result<(Conversation, Vec<Message>), Problem> {
    let query = format!("kind=dm&agent_id={}&limit=1", api::encode(agent_id));
    let existing = api::conversations(client, &query)?.items.into_iter().next();
    let conversation = match existing {
        Some(conversation) => conversation,
        None => {
            let body = json!({ "kind": "dm", "agent_id": agent_id });
            api::create_conversation(client, &body, key)?
        }
    };
    let messages = api::messages(client, &conversation.id)?;
    Ok((conversation, messages))
}

fn run_package(client: &DaemonClient, command: AbcCommand) -> AbcEvent {
    match command {
        AbcCommand::RefreshPackages => {
            AbcEvent::Packages(api::packages(client).map(|list| list.packages))
        }
        AbcCommand::ReviewFile { path } => AbcEvent::Reviewed(
            read_package(&path)
                .and_then(|package| Ok((package.clone(), api::review(client, &package)?))),
        ),
        AbcCommand::Install {
            package,
            digest,
            key,
        } => AbcEvent::PackageChanged {
            what: "installed",
            result: api::install(client, &package, &digest, &key),
        },
        AbcCommand::AcceptUpdate { id, key } => AbcEvent::PackageChanged {
            what: "updated",
            result: api::accept_update(client, &id, &key),
        },
        AbcCommand::RemovePackage { id, key } => AbcEvent::PackageChanged {
            what: "removed",
            result: api::remove_package(client, &id, &key),
        },
        AbcCommand::Export { body, path, key } => AbcEvent::Exported(
            api::export(client, &body, &key).and_then(|reply| save_package(&path, &reply)),
        ),
        other => AbcEvent::PackageChanged {
            what: "refused",
            result: Err(Problem::new(
                0,
                "unsupported",
                format!("{other:?} is not a package command"),
            )),
        },
    }
}

fn io_problem(path: &Path, error: std::io::Error) -> Problem {
    Problem::new(0, "io_error", format!("{}: {error}", path.display()))
}

/// Reads a package file the person named, refusing anything over the
/// daemon's size limit before reading it.
pub fn read_package(path: &Path) -> Result<Value, Problem> {
    let size = fs::metadata(path)
        .map_err(|error| io_problem(path, error))?
        .len();
    if size > PACKAGE_LIMIT {
        return Err(Problem::new(
            413,
            "package_too_large",
            format!(
                "{} is {size} bytes; a package is at most {PACKAGE_LIMIT}",
                path.display()
            ),
        ));
    }
    let text = fs::read_to_string(path).map_err(|error| io_problem(path, error))?;
    serde_json::from_str(&text).map_err(|error| {
        Problem::new(
            422,
            "invalid_package",
            format!("not a package file: {error}"),
        )
    })
}

/// Writes the signed package to a new file; an existing file is refused.
fn save_package(path: &Path, reply: &Value) -> Result<(std::path::PathBuf, String), Problem> {
    let package = reply
        .get("package")
        .ok_or_else(|| Problem::new(0, "bad_response", "the export reply has no package"))?;
    let digest = reply
        .get("digest")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let text = serde_json::to_string_pretty(package)
        .map_err(|error| Problem::new(0, "bad_response", error.to_string()))?;
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|error| io_problem(path, error))?;
    file.write_all(text.as_bytes())
        .map_err(|error| io_problem(path, error))?;
    Ok((path.to_path_buf(), digest))
}
