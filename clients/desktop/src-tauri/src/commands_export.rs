use std::path::Path;
use std::time::Duration;

use serde_json::{Value, json};
use tauri::State;

use crate::channel::DaemonClient;
use crate::commands_export_files::{
    default_filename, export_filter, utc_date, write_chosen, write_under,
};
use crate::real_chats;
use crate::{AppState, platform, settings_export};

const EXPORT_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug)]
struct ExportTarget {
    run_ids: Vec<String>,
    session_id: String,
    title: String,
    kind: String,
    assistant_id: String,
    allow_live_private: bool,
}

fn client_opt(state: &AppState) -> Option<DaemonClient> {
    state.channel.lock().ok().and_then(|slot| slot.clone())
}

#[tauri::command(async)]
#[allow(clippy::too_many_arguments)]
pub fn export_session(
    format: String,
    chat_id: Option<String>,
    run_id: Option<String>,
    title: Option<String>,
    kind: Option<String>,
    allow_live_private: Option<bool>,
    destination: Option<String>,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    if format != "markdown" && format != "json" {
        return Err("Export format must be markdown or json.".to_string());
    }
    let client = client_opt(&state);
    let target = resolve_target(
        client.as_ref(),
        &state.app_data,
        chat_id.as_deref(),
        run_id.as_deref(),
        title.as_deref(),
        kind.as_deref(),
        allow_live_private.unwrap_or(false),
    )?;
    let response = request_export(client.as_ref(), &target, &format)?;
    let (content, record_count, content_type) = export_payload(&response, &format)?;
    let default_name = default_filename(&target.title, &format, &utc_date());
    let Some(path) = destination_path(destination.as_deref(), &default_name, &format, &content)?
    else {
        return Ok(json!({ "cancelled": true }));
    };
    let filename = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(&default_name)
        .to_string();
    Ok(json!({
        "path": path.to_string_lossy(),
        "filename": filename,
        "format": format,
        "bytes": content.len(),
        "record_count": record_count,
        "content_type": content_type,
    }))
}

fn resolve_target(
    client: Option<&DaemonClient>,
    app_data: &Path,
    chat_id: Option<&str>,
    run_id: Option<&str>,
    title: Option<&str>,
    kind: Option<&str>,
    allow_live_private: bool,
) -> Result<ExportTarget, String> {
    if let Some(run_id) = run_id.map(str::trim).filter(|value| !value.is_empty()) {
        return Ok(run_target(run_id, title, kind, allow_live_private));
    }
    let Some(chat_id) = chat_id.map(str::trim).filter(|value| !value.is_empty()) else {
        return Err("No chat or run was chosen to export.".to_string());
    };
    if chat_id == "main" {
        let runs = fetch_main_runs(client)?;
        if runs.is_empty() {
            return Err("This chat has no saved runs to export yet.".to_string());
        }
        return Ok(ExportTarget {
            run_ids: runs,
            session_id: "main".to_string(),
            title: choose_title(title, "Main chat"),
            kind: "main".to_string(),
            assistant_id: "default".to_string(),
            allow_live_private,
        });
    }
    if chat_id == "private" {
        return Err(
            "Private chats are not saved. Send a message and export while the run is live."
                .to_string(),
        );
    }
    if let Some(local) = real_chats::load_local_chats(app_data)
        .into_iter()
        .find(|chat| chat.id == chat_id)
    {
        if local.linked_run_ids.is_empty() {
            return Err("This chat has no saved runs to export yet.".to_string());
        }
        return Ok(ExportTarget {
            run_ids: local.linked_run_ids,
            session_id: local.id,
            title: choose_title(title, &local.title),
            kind: "chat".to_string(),
            assistant_id: local.assistant_id,
            allow_live_private,
        });
    }
    Ok(ExportTarget {
        run_ids: vec![chat_id.to_string()],
        session_id: chat_id.to_string(),
        title: choose_title(title, "Hutch session"),
        kind: valid_kind(kind).unwrap_or_else(|| "job".to_string()),
        assistant_id: "default".to_string(),
        allow_live_private,
    })
}

fn run_target(
    run_id: &str,
    title: Option<&str>,
    kind: Option<&str>,
    live_private: bool,
) -> ExportTarget {
    ExportTarget {
        run_ids: vec![run_id.to_string()],
        session_id: run_id.to_string(),
        title: choose_title(title, "Hutch session"),
        kind: valid_kind(kind).unwrap_or_else(|| "chat".to_string()),
        assistant_id: "default".to_string(),
        allow_live_private: live_private,
    }
}

fn export_payload(response: &Value, format: &str) -> Result<(String, u64, String), String> {
    let content = response
        .get("content")
        .and_then(Value::as_str)
        .ok_or_else(|| "The daemon sent an export without content.".to_string())?
        .to_string();
    let record_count = response
        .get("record_count")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let content_type = response
        .get("content_type")
        .and_then(Value::as_str)
        .unwrap_or_else(|| default_content_type(format))
        .to_string();
    Ok((content, record_count, content_type))
}

fn destination_path(
    destination: Option<&str>,
    default_name: &str,
    format: &str,
    content: &str,
) -> Result<Option<std::path::PathBuf>, String> {
    match destination.map(str::trim).filter(|value| !value.is_empty()) {
        Some(root) => Ok(Some(write_under(Path::new(root), default_name, content)?)),
        None => match platform::choose_save_path(default_name, export_filter(format)) {
            Ok(Some(chosen)) => Ok(Some(write_chosen(Path::new(&chosen), format, content)?)),
            Ok(None) => Ok(None),
            Err(_) => Ok(Some(write_under(
                &settings_export::default_root(),
                default_name,
                content,
            )?)),
        },
    }
}

fn fetch_main_runs(client: Option<&DaemonClient>) -> Result<Vec<String>, String> {
    let client = client.ok_or_else(|| {
        "The daemon is not connected. Start the engine and try again.".to_string()
    })?;
    let value = client
        .get("/v1/runs?limit=200", Duration::from_secs(10))
        .map_err(|error| format!("The run list could not be read: {error}"))?;
    let Some(items) = value.as_array() else {
        return Err(
            "The daemon sent the run list in a shape this app does not understand.".to_string(),
        );
    };
    Ok(select_main_runs(items))
}

/// Main chat has no linked run list in local storage, so export follows the
/// TUI's plain main-chat classification: default/main assistant runs only,
/// never private, scheduled, triggered, channel or other-assistant work.
fn select_main_runs(items: &[Value]) -> Vec<String> {
    let mut runs: Vec<(String, String)> = items
        .iter()
        .filter(|run| !real_chats::is_private_run(run))
        .filter(|run| {
            matches!(
                run.get("bot_id").and_then(Value::as_str),
                Some("default" | "hutch")
            )
        })
        .filter(|run| !is_non_plain_origin(run.get("origin")))
        .filter_map(|run| {
            let id = run.get("id").and_then(Value::as_str)?.to_string();
            let created = run
                .get("created_at")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            Some((created, id))
        })
        .collect();
    runs.sort_by(|left, right| left.0.cmp(&right.0));
    runs.into_iter().map(|(_, id)| id).collect()
}

fn is_non_plain_origin(origin: Option<&Value>) -> bool {
    let Some(origin) = origin.filter(|value| value.is_object()) else {
        return false;
    };
    if origin
        .get("job_chat_id")
        .and_then(Value::as_str)
        .is_some_and(|value| !value.is_empty())
    {
        return true;
    }
    matches!(
        origin.get("kind").and_then(Value::as_str),
        Some("schedule" | "trigger" | "channel")
    )
}

fn request_export(
    client: Option<&DaemonClient>,
    target: &ExportTarget,
    format: &str,
) -> Result<Value, String> {
    let client = client.ok_or_else(|| {
        "The daemon is not connected. Start the engine and try again.".to_string()
    })?;
    let body = json!({
        "format": format,
        "run_ids": target.run_ids,
        "session": {
            "id": target.session_id,
            "title": target.title,
            "kind": target.kind,
            "assistant_id": target.assistant_id,
            "assistant_name": "Hutch",
        },
        "allow_live_private": target.allow_live_private,
    });
    client
        .post("/v1/exports/transcript", Some(&body), EXPORT_TIMEOUT)
        .map_err(|error| format!("The export could not be made: {error}"))
}

fn choose_title(title: Option<&str>, fallback: &str) -> String {
    title
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(fallback)
        .to_string()
}

fn valid_kind(kind: Option<&str>) -> Option<String> {
    kind.map(str::trim)
        .filter(|value| matches!(*value, "main" | "chat" | "job" | "task"))
        .map(str::to_string)
}

fn default_content_type(format: &str) -> &'static str {
    if format == "json" {
        "application/json; charset=utf-8"
    } else {
        "text/markdown; charset=utf-8"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> std::path::PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "hutch-export-target-{name}-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&path).expect("temp dir");
        path
    }

    #[test]
    fn resolve_target_reads_a_local_chats_linked_runs() {
        let root = temp_dir("local");
        let chats = vec![real_chats::LocalChat {
            id: "local-42".to_string(),
            title: "Desk notes".to_string(),
            assistant_id: "default".to_string(),
            created_at: 1,
            linked_run_ids: vec!["run-1".to_string(), "run-2".to_string()],
        }];
        real_chats::save_local_chats(&root, &chats).expect("chats");
        let target =
            resolve_target(None, &root, Some("local-42"), None, None, None, false).expect("target");
        assert_eq!(target.run_ids, vec!["run-1", "run-2"]);
        assert_eq!(target.title, "Desk notes");
        assert_eq!(target.kind, "chat");
        let error =
            resolve_target(None, &root, None, None, None, None, false).expect_err("no chat chosen");
        assert!(error.contains("No chat or run"));
        let unknown = resolve_target(None, &root, Some("run-9"), None, None, None, true)
            .expect("job treated as run");
        assert_eq!(unknown.run_ids, vec!["run-9"]);
        assert!(unknown.allow_live_private);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn main_chat_export_keeps_only_plain_main_runs_in_order() {
        let runs = vec![
            json!({"id": "run-b", "bot_id": "default", "created_at": "2026-12-24T01:00:02Z", "origin": {"ref": "supervisor", "kind": "supervisor"}}),
            json!({"id": "run-a", "bot_id": "hutch", "created_at": "2026-12-24T01:00:01Z", "origin": null}),
            json!({"id": "run-private", "bot_id": "default", "created_at": "2026-12-24T01:00:00Z", "private": true}),
            json!({"id": "run-schedule", "bot_id": "default", "created_at": "2026-12-24T01:00:00Z", "origin": {"ref": "schedule:default", "kind": "schedule"}}),
            json!({"id": "run-channel", "bot_id": "default", "created_at": "2026-12-24T01:00:00Z", "origin": {"ref": "channel:slack", "kind": "channel", "job_chat_id": "job-1"}}),
            json!({"id": "run-other-bot", "bot_id": "writer", "created_at": "2026-12-24T01:00:00Z", "origin": null}),
        ];
        assert_eq!(select_main_runs(&runs), vec!["run-a", "run-b"]);
    }
}
