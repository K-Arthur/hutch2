use std::sync::Arc;

use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, State};

use crate::AppState;
use crate::preview;

/// Open a Files HTML attachment in the sandboxed preview server.
///
/// Returns `{ok:true, preview_id, url, filename, path}` on success or
/// `{ok:false, code, message}` for an honest refusal. The token is random and
/// never logged; change events carry only the preview id and relative paths.
#[tauri::command(async)]
pub fn file_preview_open(file_id: String, app: AppHandle, state: State<'_, AppState>) -> Value {
    let handle = app.clone();
    let sink: preview::ChangeSink = Arc::new(move |preview_id, changed, missing| {
        let _ = handle.emit(
            "preview-changed",
            json!({
                "preview_id": preview_id,
                "changed": changed,
                "missing": missing,
            }),
        );
    });
    match state.preview.open(&state.app_data, &file_id, sink) {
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

/// Revoke a preview token and stop its watcher thread.
#[tauri::command(async)]
pub fn file_preview_close(preview_id: String, state: State<'_, AppState>) -> Value {
    let closed = state.preview.close(&preview_id);
    json!({ "ok": true, "closed": closed })
}

/// Read an HTML attachment as UTF-8 source for the escaped Source view with
/// the same workspace confinement and size cap as Preview.
#[tauri::command(async)]
pub fn file_preview_source(file_id: String, state: State<'_, AppState>) -> Value {
    match state.preview.source_text(&state.app_data, &file_id) {
        Ok(text) => json!({ "ok": true, "text": text }),
        Err(error) => json!({
            "ok": false,
            "code": error.code,
            "message": error.message,
        }),
    }
}

/// Open an http(s) URL from a previewed page in the system browser. Any other
/// scheme, credentials, whitespace or control characters are rejected.
#[tauri::command(async)]
pub fn preview_open_external(url: String) -> Result<Value, String> {
    let safe = preview::validate_external_url(&url)?;
    crate::platform::open_url(&safe)?;
    Ok(json!({ "ok": true }))
}

/// Open the canonical previewed HTML file itself in the system browser after
/// re-validating it is still inside the workspace and exists.
#[tauri::command(async)]
pub fn preview_open_in_browser(
    preview_id: String,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    state.preview.open_in_browser(&preview_id)?;
    Ok(json!({ "ok": true }))
}
