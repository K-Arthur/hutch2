//! Media & Video Studio IPC bridge. All calls go through the daemon loopback
//! channel or the confined local preview server; no media engine runs inside
//! the desktop shell process.

use std::fs;
use std::path::Path;
use std::time::Duration;

use serde_json::{Value, json};
use tauri::{AppHandle, State};

use crate::AppState;
use crate::commands_media_stream;
use crate::commands_run::client_wait;
use crate::deliverables::human_size;
use crate::setup;

pub(crate) const READ_TIMEOUT: Duration = Duration::from_secs(4);
pub(crate) const WRITE_TIMEOUT: Duration = Duration::from_secs(12);
pub(crate) const LONG_TIMEOUT: Duration = Duration::from_secs(60);
const MAX_SCAN_DEPTH: usize = 4;
const MAX_SCAN_FILES: usize = 120;
const SKIP_DIRS: [&str; 6] = [
    ".git",
    "node_modules",
    "target",
    "vendor",
    ".venv",
    ".agent",
];

pub(crate) fn encode_segment(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

pub(crate) fn call(
    state: &AppState,
    method: &str,
    path: &str,
    body: Option<&Value>,
    timeout: Duration,
) -> Result<Value, String> {
    let client = client_wait(state, Duration::from_secs(2))
        .map_err(|error| format!("channel_unavailable: {error}"))?;
    client
        .request_problem(method, path, body, timeout)
        .map_err(|problem| {
            let code = if problem.code.is_empty() {
                "http_error"
            } else {
                problem.code.as_str()
            };
            format!("{code}: {}", problem.message)
        })
}

#[tauri::command(async)]
pub fn media_status(state: State<'_, AppState>) -> Result<Value, String> {
    call(&state, "GET", "/v1/media/status", None, READ_TIMEOUT)
}

#[tauri::command(async)]
pub fn media_capabilities(state: State<'_, AppState>) -> Result<Value, String> {
    call(&state, "GET", "/v1/media/capabilities", None, READ_TIMEOUT)
}

#[tauri::command(async)]
pub fn media_probe(path: String, state: State<'_, AppState>) -> Result<Value, String> {
    let body = json!({ "path": path });
    call(&state, "POST", "/v1/media/probe", Some(&body), LONG_TIMEOUT)
}

#[tauri::command(async)]
pub fn media_analyze(payload: Value, state: State<'_, AppState>) -> Result<Value, String> {
    call(
        &state,
        "POST",
        "/v1/media/analyze",
        Some(&payload),
        LONG_TIMEOUT,
    )
}

#[tauri::command(async)]
pub fn media_projects_list(state: State<'_, AppState>) -> Result<Value, String> {
    call(&state, "GET", "/v1/media/projects", None, READ_TIMEOUT)
}

#[tauri::command(async)]
pub fn media_project_create(payload: Value, state: State<'_, AppState>) -> Result<Value, String> {
    call(
        &state,
        "POST",
        "/v1/media/projects",
        Some(&payload),
        WRITE_TIMEOUT,
    )
}

#[tauri::command(async)]
pub fn media_project_get(project_id: String, state: State<'_, AppState>) -> Result<Value, String> {
    let path = format!("/v1/media/projects/{}", encode_segment(&project_id));
    call(&state, "GET", &path, None, READ_TIMEOUT)
}

#[tauri::command(async)]
pub fn media_project_op(
    project_id: String,
    payload: Value,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let path = format!("/v1/media/projects/{}/ops", encode_segment(&project_id));
    call(&state, "POST", &path, Some(&payload), LONG_TIMEOUT)
}

#[tauri::command(async)]
pub fn media_project_undo(
    project_id: String,
    payload: Value,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let path = format!("/v1/media/projects/{}/undo", encode_segment(&project_id));
    call(&state, "POST", &path, Some(&payload), WRITE_TIMEOUT)
}

#[tauri::command(async)]
pub fn media_project_render(
    project_id: String,
    payload: Value,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let path = format!("/v1/media/projects/{}/render", encode_segment(&project_id));
    call(&state, "POST", &path, Some(&payload), WRITE_TIMEOUT)
}

#[tauri::command(async)]
pub fn media_jobs_list(state: State<'_, AppState>) -> Result<Value, String> {
    call(&state, "GET", "/v1/media/jobs", None, READ_TIMEOUT)
}

#[tauri::command(async)]
pub fn media_job_get(job_id: String, state: State<'_, AppState>) -> Result<Value, String> {
    let path = format!("/v1/media/jobs/{}", encode_segment(&job_id));
    call(&state, "GET", &path, None, READ_TIMEOUT)
}

#[tauri::command(async)]
pub fn media_job_cancel(job_id: String, state: State<'_, AppState>) -> Result<Value, String> {
    let path = format!("/v1/media/jobs/{}/cancel", encode_segment(&job_id));
    call(&state, "POST", &path, Some(&json!({})), WRITE_TIMEOUT)
}

#[tauri::command(async)]
pub fn media_job_verify(job_id: String, state: State<'_, AppState>) -> Result<Value, String> {
    let path = format!("/v1/media/jobs/{}/verify", encode_segment(&job_id));
    call(&state, "GET", &path, None, READ_TIMEOUT)
}

#[tauri::command(async)]
pub fn media_thumbnail(payload: Value, state: State<'_, AppState>) -> Result<Value, String> {
    call(
        &state,
        "POST",
        "/v1/media/thumbnail",
        Some(&payload),
        LONG_TIMEOUT,
    )
}

#[tauri::command(async)]
pub fn media_subscribe_events(
    after: Option<u64>,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let client = client_wait(&state, Duration::from_secs(2))
        .map_err(|error| format!("channel_unavailable: {error}"))?;
    let path = format!("/v1/media/events?after={}", after.unwrap_or(0));
    commands_media_stream::start(&state.media_stream, app, client, path)
}

#[tauri::command(async)]
pub fn media_unsubscribe_events(state: State<'_, AppState>) -> Value {
    commands_media_stream::stop(&state.media_stream);
    json!({ "subscribed": false })
}

#[tauri::command(async)]
pub fn media_preview_open(target: String, state: State<'_, AppState>) -> Value {
    match state.preview.open_media(&state.app_data, &target) {
        Ok(opened) => json!({
            "ok": true,
            "preview_id": opened.preview_id,
            "url": opened.url,
            "filename": opened.filename,
            "path": opened.relative_path,
        }),
        Err(error) => json!({
            "ok": false,
            "code": error.code,
            "message": error.message,
        }),
    }
}

#[tauri::command(async)]
pub fn media_preview_close(preview_id: String, state: State<'_, AppState>) -> Value {
    let closed = state.preview.close(&preview_id);
    json!({ "ok": true, "closed": closed })
}

#[tauri::command(async)]
pub fn media_workspace_videos(state: State<'_, AppState>) -> Value {
    let Some(workspace_text) = setup::read_workspace(&state.app_data)
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
    else {
        return json!([]);
    };
    let Ok(workspace) = fs::canonicalize(&workspace_text) else {
        return json!([]);
    };
    let app_root = fs::canonicalize(&state.app_data).ok();
    let mut found = Vec::new();
    scan_videos(&workspace, &workspace, app_root.as_deref(), 0, &mut found);
    found.sort_by(|a, b| a["path"].as_str().cmp(&b["path"].as_str()));
    Value::Array(found)
}

fn scan_videos(
    root: &Path,
    dir: &Path,
    app_root: Option<&Path>,
    depth: usize,
    out: &mut Vec<Value>,
) {
    if depth > MAX_SCAN_DEPTH || out.len() >= MAX_SCAN_FILES {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if out.len() >= MAX_SCAN_FILES {
            break;
        }
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') || SKIP_DIRS.contains(&name.as_str()) {
            continue;
        }
        let Ok(canon) = fs::canonicalize(&path) else {
            continue;
        };
        if let Some(app) = app_root
            && canon.starts_with(app)
            && app.starts_with(root)
        {
            continue;
        }
        let Ok(meta) = fs::metadata(&canon) else {
            continue;
        };
        if meta.is_dir() {
            scan_videos(root, &canon, app_root, depth + 1, out);
        } else if meta.is_file()
            && is_video_ext(&canon)
            && let Ok(rel) = canon.strip_prefix(root)
        {
            let rel_str = rel.to_string_lossy().replace('\\', "/");
            let ext = canon
                .extension()
                .and_then(|value| value.to_str())
                .unwrap_or("video")
                .to_ascii_uppercase();
            out.push(json!({
                "path": rel_str,
                "name": name,
                "kind": ext,
                "bytes": meta.len(),
                "size": human_size(meta.len()),
            }));
        }
    }
}

fn is_video_ext(path: &Path) -> bool {
    path.extension()
        .and_then(|value| value.to_str())
        .is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "mp4" | "mov" | "webm" | "mkv"
            )
        })
}
