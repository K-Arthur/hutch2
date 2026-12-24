use std::env;
use std::path::Path;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager};

use crate::AppState;
use crate::channel::DaemonClient;
use crate::daemon_service::{DaemonService, LaunchOptions};

/// Build the daemon launch options from whatever is configured so far. The
/// channel must be able to start before a provider exists so onboarding and
/// Settings can use the live setup routes; the engine binary is checked when
/// the engine is actually started.
pub fn launch_options(app_data: &Path) -> LaunchOptions {
    let engine = crate::setup::selected_engine(app_data);
    let provider = engine
        .as_ref()
        .and_then(|value| value.get("provider"))
        .and_then(Value::as_str)
        .map(str::to_string);
    let model = engine
        .as_ref()
        .and_then(|value| value.get("model"))
        .and_then(Value::as_str)
        .map(str::to_string);
    let source = crate::platform::find_zeroclaw(app_data);
    let env = engine
        .as_ref()
        .map(crate::platform::engine_env)
        .unwrap_or_default();
    LaunchOptions {
        source,
        provider,
        model,
        pin_args: Vec::new(),
        env,
    }
}

pub fn set_service_error(app: &AppHandle, error: Option<String>) {
    let state = app.state::<AppState>();
    if let Ok(mut slot) = state.service_error.lock() {
        *slot = error;
    }
    state.connecting.store(false, Ordering::SeqCst);
    emit_view(app);
}

fn emit_view(app: &AppHandle) {
    let state = app.state::<AppState>();
    let view = crate::commands_run::daemon_view(&state);
    let _ = app.emit("daemon-status", &view);
}

/// Start the daemon channel in the background at app startup.
pub fn start_channel(app: AppHandle, app_data: std::path::PathBuf) {
    std::thread::spawn(move || {
        let state = app.state::<AppState>();
        state.connecting.store(true, Ordering::SeqCst);
        emit_view(&app);
        if env::var("HUTCH_DAEMON_URL").is_err() && env::var("HUTCH_NO_DAEMON_SPAWN").is_ok() {
            state.connecting.store(false, Ordering::SeqCst);
            emit_view(&app);
            return;
        }
        if let Err(error) = ensure_service(&app, &app_data) {
            set_service_error(&app, Some(error));
        }
    });
}

/// Make sure a live channel is attached, spawning or attaching as configured.
/// A channel that no longer answers is dropped and replaced.
pub fn ensure_service(app: &AppHandle, app_data: &Path) -> Result<(), String> {
    let guard_state = app.state::<AppState>();
    let _guard = guard_state
        .connect_lock
        .lock()
        .map_err(|error| format!("the connection lock is unavailable: {error}"))?;
    if channel_answers(app) {
        return Ok(());
    }
    detach_stale(app, false);
    {
        let state = app.state::<AppState>();
        state.connecting.store(true, Ordering::SeqCst);
        if let Ok(mut slot) = state.service_error.lock() {
            *slot = None;
        }
    }
    emit_view(app);
    let result = if env::var("HUTCH_DAEMON_URL").is_ok() {
        connect_external(app, app_data)
    } else {
        spawn_daemon(app, app_data)
    };
    match &result {
        Ok(()) => {
            let state = app.state::<AppState>();
            state.connecting.store(false, Ordering::SeqCst);
            if let Ok(mut slot) = state.service_error.lock() {
                *slot = None;
            }
            emit_view(app);
        }
        Err(error) => set_service_error(app, Some(error.clone())),
    }
    result
}

/// Force a fresh connection attempt, used by the Retry control.
pub fn retry_connection(app: &AppHandle, app_data: &Path) -> Result<(), String> {
    if channel_answers(app) {
        return Ok(());
    }
    detach_stale(app, true);
    ensure_service(app, app_data)
}

pub(crate) fn channel_answers(app: &AppHandle) -> bool {
    let state = app.state::<AppState>();
    let client = state.channel.lock().ok().and_then(|slot| slot.clone());
    client.is_some_and(|client| {
        client
            .get("/v1/daemon/status", Duration::from_secs(2))
            .is_ok()
    })
}

/// Let go of a channel that no longer answers. Only a daemon this app started is
/// stopped; one that was attached to only gets its lease back, and one at
/// `HUTCH_DAEMON_URL` is never asked to stop. `retry` is the person asking to try
/// again: then a daemon this app started is replaced even while a terminal is
/// attached to it, since it serves nobody. Otherwise (a stale channel found on the
/// way to something else) a daemon a terminal is using is left alone.
fn detach_stale(app: &AppHandle, retry: bool) {
    let state = app.state::<AppState>();
    if let Ok(mut slot) = state.channel.lock() {
        *slot = None;
    }
    let service = state.service.lock().ok().and_then(|mut slot| slot.take());
    if let Some(mut service) = service {
        if retry {
            service.replace();
        } else {
            service.shutdown();
        }
    }
}

fn connect_external(app: &AppHandle, app_data: &Path) -> Result<(), String> {
    let url =
        env::var("HUTCH_DAEMON_URL").map_err(|_| "HUTCH_DAEMON_URL is not set".to_string())?;
    if url.trim().is_empty() {
        return Err(
            "HUTCH_DAEMON_URL is empty; set a loopback http:// URL or unset it.".to_string(),
        );
    }
    let token = external_token(app_data)?;
    let client = DaemonClient::new(url, token);
    attach_client(app, client).map_err(|error| {
        format!(
            "{error}. Check HUTCH_DAEMON_URL, HUTCH_CHANNEL_TOKEN and the daemon log, then retry."
        )
    })
}

fn external_token(app_data: &Path) -> Result<String, String> {
    if let Ok(token) = env::var("HUTCH_CHANNEL_TOKEN")
        && !token.trim().is_empty()
    {
        return Ok(token.trim().to_string());
    }
    let path = app_data.join("state").join("channel-token");
    if let Ok(text) = std::fs::read_to_string(&path) {
        let token = text.trim();
        if !token.is_empty() {
            return Ok(token.to_string());
        }
    }
    Err(format!(
        "HUTCH_DAEMON_URL is set but no channel token was provided. Set HUTCH_CHANNEL_TOKEN or let the daemon create {}.",
        path.display()
    ))
}

fn spawn_daemon(app: &AppHandle, app_data: &Path) -> Result<(), String> {
    let options = launch_options(app_data);
    let service = DaemonService::connect(app_data, &options)?;
    let client = service.client();
    {
        let state = app.state::<AppState>();
        *state
            .service
            .lock()
            .map_err(|error| format!("the service slot is unavailable: {error}"))? = Some(service);
    }
    attach_client(app, client).map_err(|error| {
        format!(
            "{error}. Check that hutch-daemon is built and on PATH or HUTCH_DAEMON_BIN, then retry."
        )
    })
}

fn attach_client(app: &AppHandle, client: DaemonClient) -> Result<(), String> {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match client.status() {
            Ok(_) => {
                let state = app.state::<AppState>();
                *state
                    .channel
                    .lock()
                    .map_err(|error| format!("the channel is unavailable: {error}"))? =
                    Some(client);
                if let Ok(mut slot) = state.service_error.lock() {
                    *slot = None;
                }
                state.connecting.store(false, Ordering::SeqCst);
                crate::real_chats_cache::invalidate();
                state.presence_wake.notify();
                emit_view(app);
                return Ok(());
            }
            Err(error) => {
                if Instant::now() >= deadline {
                    return Err(format!("the daemon service did not answer: {error}"));
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    }
}

pub fn start_engine(app: &AppHandle, app_data: &Path) -> Result<Value, String> {
    if !engine_installed(app_data) {
        return Err(
            "The pinned ZeroClaw engine is not installed. Run `hutch-daemon install --source /path/to/zeroclaw`, then retry."
                .to_string(),
        );
    }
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

fn engine_installed(app_data: &Path) -> bool {
    app_data.join("installed.json").exists() || crate::platform::find_zeroclaw(app_data).is_some()
}

fn wait_running(client: &DaemonClient) -> Result<Value, String> {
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
