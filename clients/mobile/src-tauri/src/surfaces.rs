//! Content-free run and approval surfaces for S3.6.
//!
//! While the app process lives, this tracker polls the shipped C1 routes and
//! sends only content-free counts, state words, cost numbers and raw ids to
//! the native bridge. Native code computes HMAC-keyed references with the key
//! in S3.3 secure storage before anything is stored on the notification,
//! widget or Live Activity. No prompt, reply, bot name or approval detail is
//! ever part of a surface snapshot.

use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};
use tauri::AppHandle;

use crate::c1::{ApiError, interpret};
use crate::daemon_client;
use crate::shell;
use crate::surface_model::{approval_ids, build_update};

const POLL_INTERVAL: Duration = Duration::from_millis(2000);
const SURFACE_RUN_LIMIT: u32 = 20;

/// Start the app-process surface tracker. A missing native bridge is an error
/// only when a mobile surface call is attempted; the host build stays valid.
pub fn start(app: AppHandle) {
    let spawned = thread::Builder::new()
        .name("hutch-surfaces".to_string())
        .spawn(move || {
            loop {
                tick(&app);
                thread::sleep(POLL_INTERVAL);
            }
        });
    if let Err(error) = spawned {
        eprintln!("hutch surfaces: cannot start tracker: {error}");
    }
}

fn tick(app: &AppHandle) {
    let ctx = match shell::context(app) {
        Ok(ctx) => ctx,
        Err(error) => {
            if !error.starts_with("unpaired") {
                mark_stale(app);
            }
            return;
        }
    };
    let runs = get_surface_json(&ctx, &format!("/v1/runs?limit={SURFACE_RUN_LIMIT}"));
    let spend = get_surface_json(&ctx, "/v1/spend");
    match (runs, spend) {
        (Ok(runs), Ok(spend)) => {
            let now_ms = now_millis();
            let update = build_update(&runs, &spend, now_ms);
            if let Err(error) = hutch_push::update_surfaces(app, update) {
                eprintln!("hutch surfaces: update failed: {error}");
            }
        }
        (Err(_), _) | (_, Err(_)) => mark_stale(app),
    }
}

fn get_surface_json(ctx: &shell::Context, path: &str) -> Result<Value, ApiError> {
    let response = daemon_client::request(&ctx.paired.base_url, "GET", path, &ctx.token, &[], None)
        .map_err(ApiError::Unreachable)?;
    interpret(response)
}

fn mark_stale(app: &AppHandle) {
    if let Err(error) = hutch_push::mark_surfaces_stale(app)
        && !error.contains("unavailable")
    {
        eprintln!("hutch surfaces: stale mark failed: {error}");
    }
}

/// Resolve one opaque surface tap against the live daemon run list.
#[tauri::command]
pub fn take_surface_route(app: AppHandle) -> Result<Value, String> {
    let pending = hutch_push::take_pending_surface(&app)?;
    let (Some(kind), Some(reference)) = (pending.kind, pending.reference) else {
        return Ok(json!({}));
    };
    let ctx = shell::context(&app)?;
    let runs = get_surface_json(&ctx, &format!("/v1/runs?limit={SURFACE_RUN_LIMIT}"))
        .map_err(ApiError::into_command_string)?;
    match kind.as_str() {
        "approval" => resolve_approval(&app, reference, &runs),
        "run" => resolve_run(&app, reference, &runs),
        _ => Ok(json!({})),
    }
}

fn resolve_approval(app: &AppHandle, reference: String, runs: &Value) -> Result<Value, String> {
    let ids = approval_ids(runs);
    let raw = hutch_push::resolve_surface_ref(app, "approval".into(), reference, ids)?
        .id
        .unwrap_or_default();
    if raw.is_empty() {
        return Ok(json!({}));
    }
    Ok(json!({"kind": "approval", "approvalId": raw}))
}

fn resolve_run(app: &AppHandle, reference: String, runs: &Value) -> Result<Value, String> {
    let ids: Vec<String> = runs
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|run| run.get("id").and_then(Value::as_str))
                .filter(|id| !id.starts_with("private-"))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    let raw = hutch_push::resolve_surface_ref(app, "run".into(), reference, ids)?
        .id
        .unwrap_or_default();
    if raw.is_empty() {
        return Ok(json!({}));
    }
    Ok(json!({"kind": "run", "runId": raw}))
}

fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|value| value.as_millis() as u64)
        .unwrap_or(0)
}
