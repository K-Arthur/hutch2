//! Creator Studio IPC for the edit plan, the delivery check, NLE export and the
//! style profile. Each command is one daemon route; nothing here decides
//! anything. Approving a plan is a command only the person's click reaches: the
//! agent tool bridge never offers it.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use tauri::State;

use crate::commands_media::{LONG_TIMEOUT, READ_TIMEOUT, WRITE_TIMEOUT, call, encode_segment};
use crate::{AppState, platform, setup};

fn plan_path(plan_id: &str, tail: &str) -> String {
    format!("/v1/media/edit-plans/{}{tail}", encode_segment(plan_id))
}

#[tauri::command(async)]
pub fn creator_preflight(
    refresh: Option<bool>,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let body = json!({ "refresh": refresh.unwrap_or(false) });
    call(
        &state,
        "POST",
        "/v1/media/preflight",
        Some(&body),
        LONG_TIMEOUT,
    )
}

#[tauri::command(async)]
pub fn creator_match_script(payload: Value, state: State<'_, AppState>) -> Result<Value, String> {
    call(
        &state,
        "POST",
        "/v1/media/ingest/match-script",
        Some(&payload),
        LONG_TIMEOUT,
    )
}

#[tauri::command(async)]
pub fn creator_normalize_vfr(payload: Value, state: State<'_, AppState>) -> Result<Value, String> {
    call(
        &state,
        "POST",
        "/v1/media/ingest/normalize-vfr",
        Some(&payload),
        LONG_TIMEOUT,
    )
}

#[tauri::command(async)]
pub fn edit_plans_list(state: State<'_, AppState>) -> Result<Value, String> {
    call(&state, "GET", "/v1/media/edit-plans", None, READ_TIMEOUT)
}

#[tauri::command(async)]
pub fn edit_plan_create(payload: Value, state: State<'_, AppState>) -> Result<Value, String> {
    call(
        &state,
        "POST",
        "/v1/media/edit-plans",
        Some(&payload),
        WRITE_TIMEOUT,
    )
}

#[tauri::command(async)]
pub fn edit_plan_get(plan_id: String, state: State<'_, AppState>) -> Result<Value, String> {
    call(&state, "GET", &plan_path(&plan_id, ""), None, READ_TIMEOUT)
}

#[tauri::command(async)]
pub fn edit_plan_approve(
    plan_id: String,
    payload: Value,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    call(
        &state,
        "POST",
        &plan_path(&plan_id, "/approve"),
        Some(&payload),
        WRITE_TIMEOUT,
    )
}

#[tauri::command(async)]
pub fn edit_plan_revise(
    plan_id: String,
    payload: Value,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    call(
        &state,
        "POST",
        &plan_path(&plan_id, "/revise"),
        Some(&payload),
        WRITE_TIMEOUT,
    )
}

#[tauri::command(async)]
pub fn edit_plan_cut_and_render(
    plan_id: String,
    payload: Value,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    call(
        &state,
        "POST",
        &plan_path(&plan_id, "/cut-and-render"),
        Some(&payload),
        WRITE_TIMEOUT,
    )
}

#[tauri::command(async)]
pub fn media_nle_export(
    project_id: String,
    payload: Value,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let path = format!(
        "/v1/media/projects/{}/export-nle",
        encode_segment(&project_id)
    );
    call(&state, "POST", &path, Some(&payload), LONG_TIMEOUT)
}

#[tauri::command(async)]
pub fn media_delivery_check(payload: Value, state: State<'_, AppState>) -> Result<Value, String> {
    call(
        &state,
        "POST",
        "/v1/media/delivery-check",
        Some(&payload),
        LONG_TIMEOUT,
    )
}

#[tauri::command(async)]
pub fn media_qc_get(qc_id: String, state: State<'_, AppState>) -> Result<Value, String> {
    let path = format!("/v1/media/qc/{}", encode_segment(&qc_id));
    call(&state, "GET", &path, None, READ_TIMEOUT)
}

#[tauri::command(async)]
pub fn media_qc_resolve(
    qc_id: String,
    payload: Value,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let path = format!("/v1/media/qc/{}/resolve", encode_segment(&qc_id));
    call(&state, "POST", &path, Some(&payload), WRITE_TIMEOUT)
}

/// Opens one QC contact sheet on the confined preview server. Only a PNG inside
/// the QC folder opens; the page gets a URL, never the file path's bytes.
#[tauri::command(async)]
pub fn media_qc_frame_open(path: String, state: State<'_, AppState>) -> Value {
    match state.preview.open_qc_frame(&state.app_data, &path) {
        Ok(opened) => json!({ "ok": true, "preview_id": opened.preview_id, "url": opened.url }),
        Err(error) => json!({ "ok": false, "code": error.code, "message": error.message }),
    }
}

#[tauri::command(async)]
pub fn style_profiles_list(state: State<'_, AppState>) -> Result<Value, String> {
    call(
        &state,
        "GET",
        "/v1/media/style-profiles",
        None,
        READ_TIMEOUT,
    )
}

#[tauri::command(async)]
pub fn style_profile_get(profile_id: String, state: State<'_, AppState>) -> Result<Value, String> {
    let path = format!("/v1/media/style-profiles/{}", encode_segment(&profile_id));
    call(&state, "GET", &path, None, READ_TIMEOUT)
}

/// Creates a profile, or replaces `profile_id` when one is given.
#[tauri::command(async)]
pub fn style_profile_save(
    profile_id: Option<String>,
    payload: Value,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    match profile_id.filter(|id| !id.is_empty()) {
        Some(id) => {
            let path = format!("/v1/media/style-profiles/{}", encode_segment(&id));
            call(&state, "PUT", &path, Some(&payload), WRITE_TIMEOUT)
        }
        None => call(
            &state,
            "POST",
            "/v1/media/style-profiles",
            Some(&payload),
            WRITE_TIMEOUT,
        ),
    }
}

#[tauri::command(async)]
pub fn style_profile_analyze(payload: Value, state: State<'_, AppState>) -> Result<Value, String> {
    call(
        &state,
        "POST",
        "/v1/media/style-profiles/analyze",
        Some(&payload),
        LONG_TIMEOUT,
    )
}

#[tauri::command(async)]
pub fn style_profile_confirm(
    profile_id: String,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let path = format!(
        "/v1/media/style-profiles/{}/confirm",
        encode_segment(&profile_id)
    );
    call(&state, "POST", &path, Some(&json!({})), WRITE_TIMEOUT)
}

/// The folder an NLE export was written to, confined to `<workspace>/exports`.
/// Anything else (a file, a missing folder, a link or `..` that leaves exports)
/// is refused, so the page can never ask the OS to open an arbitrary path.
fn resolve_export_folder(workspace: &Path, folder: &str) -> Result<PathBuf, String> {
    let exports = fs::canonicalize(workspace.join("exports"))
        .map_err(|_| "There is no exports folder yet.".to_string())?;
    let relative = Path::new(folder);
    if folder.is_empty() || relative.is_absolute() {
        return Err("Only a folder inside your exports can open here.".to_string());
    }
    let resolved = fs::canonicalize(workspace.join(relative))
        .map_err(|_| "That export folder is no longer there.".to_string())?;
    if !resolved.is_dir() || !resolved.starts_with(&exports) {
        return Err("Only a folder inside your exports can open here.".to_string());
    }
    Ok(resolved)
}

/// Opens an NLE export folder in the file manager.
#[tauri::command(async)]
pub fn media_export_folder_open(
    folder: String,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let workspace = setup::read_workspace(&state.app_data)
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .ok_or_else(|| "Choose a workspace folder first.".to_string())?;
    let workspace = fs::canonicalize(&workspace).map_err(|error| format!("workspace: {error}"))?;
    let resolved = resolve_export_folder(&workspace, &folder)?;
    platform::open_folder(&resolved)?;
    Ok(json!({ "ok": true }))
}

#[cfg(test)]
#[path = "commands_creator_plan_tests.rs"]
mod tests;
