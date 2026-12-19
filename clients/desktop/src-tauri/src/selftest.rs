use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::AppState;

pub fn report(app: &AppHandle, name: &str, passed: bool, steps: Vec<String>, details: Value) {
    let value = json!({
        "selftest": name,
        "passed": passed,
        "steps": steps,
        "details": details,
    });
    println!("{value}");
    let code = if passed { 0 } else { 1 };
    let handle = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(150));
        handle.exit(code);
    });
}

/// Writes a screenshot handshake marker in selftest mode and waits for the
/// harness to capture the visible window. Without the env var this is a no-op.
#[tauri::command(async)]
pub fn selftest_marker(name: String, state: State<'_, AppState>) -> Result<Value, String> {
    if state.selftest.is_none() {
        return Err("Selftest markers are only available in selftest mode.".to_string());
    }
    let Some(directory) = std::env::var_os("HUTCH_SELFTEST_SHOT_DIR").map(PathBuf::from) else {
        return Ok(json!({ "skipped": true }));
    };
    fs::create_dir_all(&directory)
        .map_err(|error| format!("cannot create {}: {error}", directory.display()))?;
    let ready = directory.join(format!("{name}.ready"));
    let go = directory.join(format!("{name}.go"));
    fs::write(&ready, "ready").map_err(|error| format!("cannot write marker: {error}"))?;
    let deadline = Instant::now() + Duration::from_secs(45);
    while !go.exists() {
        if Instant::now() >= deadline {
            return Err(format!("screenshot handshake timed out for {name}"));
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    Ok(json!({ "captured": true }))
}

/// Emits one daemon-status event in selftest mode so a harness can trace how
/// the shell updates that view without a real engine state change.
#[tauri::command(async)]
pub fn selftest_daemon_emit(
    app: AppHandle,
    state: State<'_, AppState>,
    view: Value,
) -> Result<Value, String> {
    if state.selftest.is_none() {
        return Err("Daemon events are only emitted in selftest mode.".to_string());
    }
    app.emit("daemon-status", &view)
        .map_err(|error| error.to_string())?;
    Ok(json!({ "emitted": true }))
}

/// Resizes the main window for a compact-window selftest screenshot.
#[tauri::command(async)]
pub fn selftest_resize_window(
    width: f64,
    height: f64,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    if state.selftest.is_none() {
        return Err("Window resizing is only available in selftest mode.".to_string());
    }
    let window = app
        .get_webview_window("main")
        .ok_or_else(|| "the main window is unavailable".to_string())?;
    window
        .set_size(tauri::Size::Logical(tauri::LogicalSize::new(width, height)))
        .map_err(|error| error.to_string())?;
    Ok(json!({ "width": width, "height": height }))
}
