use std::path::Path;
use std::time::Duration;

use serde_json::{Value, json};
use tauri::State;

use crate::AppState;
use crate::channel::DaemonClient;
use crate::platform;

const BRIEF_TIMEOUT: Duration = Duration::from_secs(5);

#[tauri::command(async)]
pub fn brief_view(state: State<'_, AppState>) -> Value {
    let client = match client(&state) {
        Ok(client) => client,
        Err(message) => return unavailable(0, "channel_unavailable", message),
    };
    match client.request_problem("GET", "/v1/brief", None, BRIEF_TIMEOUT) {
        Ok(brief) => json!({ "status": "ready", "brief": brief }),
        Err(problem) if problem.status == 404 && problem.code == "brief_not_ready" => {
            json!({ "status": "not_ready", "message": problem.message })
        }
        Err(problem) => json!({ "status": "unavailable", "error": problem.to_json() }),
    }
}

#[tauri::command(async)]
pub fn open_brief_source(path: String, state: State<'_, AppState>) -> Result<Value, String> {
    let client = client(&state)?;
    let brief = client.get("/v1/brief", BRIEF_TIMEOUT)?;
    let source = brief_sources(&brief)
        .into_iter()
        .find(|source| source.get("path").and_then(Value::as_str) == Some(path.as_str()))
        .ok_or_else(|| "That file is not named by the current morning brief.".to_string())?;
    if source.get("change").and_then(Value::as_str) == Some("removed") {
        return Err("The brief records this file as removed, so it cannot be opened.".to_string());
    }
    platform::open_path(Path::new(&path))?;
    Ok(json!({ "opened": path }))
}

fn client(state: &AppState) -> Result<DaemonClient, String> {
    state
        .channel
        .lock()
        .map_err(|error| format!("the channel is unavailable: {error}"))?
        .clone()
        .ok_or_else(|| {
            "The Hutch daemon service is not connected. Choose Retry to start it.".to_string()
        })
}

fn unavailable(status: u16, code: &str, message: String) -> Value {
    json!({
        "status": "unavailable",
        "error": {
            "status": status,
            "code": code,
            "message": message,
            "retryable": true,
            "details": Value::Null,
        }
    })
}

fn brief_sources(brief: &Value) -> Vec<&Value> {
    let mut sources = Vec::new();
    for section in ["priorities", "overnight_changes", "waiting_approvals"] {
        for line in brief
            .get(section)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if let Some(source) = line.get("source") {
                sources.push(source);
            }
        }
    }
    if let Some(source) = brief
        .get("standing_rules")
        .and_then(|line| line.get("source"))
    {
        sources.push(source);
    }
    sources
}
