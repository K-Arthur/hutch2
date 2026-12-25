//! Worker side of `/skills`: one explicit daemon call per slash command.

use std::sync::mpsc::Sender;

use serde_json::Value;

use crate::api_skills;
use crate::channel::DaemonClient;
use crate::events::{AppEvent, WorkerCommand};
use crate::model::Problem;

pub(super) fn handle(
    client: &DaemonClient,
    tx: &Sender<AppEvent>,
    command: &WorkerCommand,
) -> bool {
    let WorkerCommand::SkillsAction { verb, id, path } = command else {
        return false;
    };
    let result = dispatch(client, verb, id.as_deref(), path.as_deref());
    let _ = tx.send(AppEvent::SkillsAction {
        verb: verb.clone(),
        result,
    });
    true
}

fn dispatch(
    client: &DaemonClient,
    verb: &str,
    id: Option<&str>,
    path: Option<&str>,
) -> Result<Value, Problem> {
    match verb {
        "list" | "catalog" => api_skills::list(client),
        "reload" => api_skills::reload(client),
        "enable" => with_id(id, |id| api_skills::set_enabled(client, id, true)),
        "disable" => with_id(id, |id| api_skills::set_enabled(client, id, false)),
        "inspect" | "show" => with_id(id, |id| api_skills::get(client, id)),
        "use" | "activate" => with_id(id, |id| api_skills::activate(client, id)),
        "read" => match (id, path) {
            (Some(id), Some(path)) => api_skills::read_reference(client, id, path),
            _ => Err(problem("usage: /skills read <id> <references/path.md>")),
        },
        other => Err(problem(&format!("unknown /skills action {other}"))),
    }
}

fn with_id(
    id: Option<&str>,
    run: impl FnOnce(&str) -> Result<Value, Problem>,
) -> Result<Value, Problem> {
    let Some(id) = id else {
        return Err(problem("/skills needs a skill id"));
    };
    run(id)
}

fn problem(message: &str) -> Problem {
    Problem::new(0, "bad_command", message.to_string())
}
