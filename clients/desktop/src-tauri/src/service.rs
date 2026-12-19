use std::path::Path;
use std::time::{Duration, Instant};

use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager};

use crate::AppState;
use crate::daemon_service::{DaemonService, LaunchOptions};

pub fn launch_options(app_data: &Path) -> Result<LaunchOptions, String> {
    let engine = crate::setup::selected_engine(app_data)
        .ok_or("the provider and router are not configured yet")?;
    let provider = engine
        .get("provider")
        .and_then(Value::as_str)
        .unwrap_or("default")
        .to_string();
    let model = engine
        .get("model")
        .and_then(Value::as_str)
        .unwrap_or("default")
        .to_string();
    let source = crate::platform::find_zeroclaw(app_data);
    if source.is_none() && !app_data.join("installed.json").exists() {
        return Err(
            "The pinned ZeroClaw engine is not installed. Install it with hutch-daemon install, then retry."
                .to_string(),
        );
    }
    Ok(LaunchOptions {
        source,
        provider: Some(provider),
        model: Some(model),
        pin_args: Vec::new(),
        env: crate::platform::engine_env(&engine),
    })
}

pub fn ensure_service(app: &AppHandle, app_data: &Path) -> Result<(), String> {
    {
        let state = app.state::<AppState>();
        let connected = state
            .channel
            .lock()
            .map_err(|error| format!("the channel is unavailable: {error}"))?
            .is_some();
        if connected {
            return Ok(());
        }
    }
    if std::env::var("HUTCH_DAEMON_URL").is_ok() {
        return wait_for_channel(app, Duration::from_secs(5));
    }
    let options = launch_options(app_data)?;
    let service = DaemonService::start_with(app_data, options)?;
    let client = service.client();
    {
        let state = app.state::<AppState>();
        *state
            .service
            .lock()
            .map_err(|error| format!("the service slot is unavailable: {error}"))? = Some(service);
        *state
            .channel
            .lock()
            .map_err(|error| format!("the channel is unavailable: {error}"))? = Some(client);
    }
    let state = app.state::<AppState>();
    state.presence_wake.notify();
    let view = crate::commands_run::daemon_view(&state);
    let _ = app.emit("daemon-status", &view);
    Ok(())
}

fn wait_for_channel(app: &AppHandle, timeout: Duration) -> Result<(), String> {
    let deadline = Instant::now() + timeout;
    loop {
        let state = app.state::<AppState>();
        let connected = state
            .channel
            .lock()
            .map_err(|error| format!("the channel is unavailable: {error}"))?
            .is_some();
        if connected {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err("the daemon channel did not connect".to_string());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

pub fn start_engine(app: &AppHandle, app_data: &Path) -> Result<Value, String> {
    ensure_service(app, app_data)?;
    let state = app.state::<AppState>();
    let client = crate::commands_run::client_wait(&state, Duration::from_secs(5))?;
    let _ = client.post(
        "/v1/daemon/start",
        Some(&serde_json::json!({})),
        Duration::from_secs(30),
    );
    wait_running(&client)
}

fn wait_running(client: &crate::channel::DaemonClient) -> Result<Value, String> {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let status = client.get("/v1/daemon/status", Duration::from_secs(3))?;
        match status.get("state").and_then(Value::as_str) {
            Some("running") => return Ok(status),
            Some("failed" | "crashed") => {
                return Err(format!(
                    "the engine did not start: {}",
                    status
                        .get("detail")
                        .and_then(Value::as_str)
                        .unwrap_or("no detail")
                ));
            }
            _ => {}
        }
        if Instant::now() >= deadline {
            return Err("the engine did not become ready".to_string());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}
