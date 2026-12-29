use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::Arc;

use crate::bots;
use crate::channel::ChannelState;
use crate::channel::http::Request;
use crate::channel::problem::Problem;
use crate::json::Json;

use super::routes;

pub(super) fn route(
    state: &Arc<ChannelState>,
    request: &Request,
    stream: &mut TcpStream,
    parts: &[&str],
) -> Result<(), String> {
    if parts.len() == 2 {
        return match request.method.as_str() {
            "GET" => list(state, stream),
            "POST" => create(state, request, stream),
            _ => not_allowed(stream),
        };
    }
    if parts.len() == 3 {
        let bot_id = parts[2];
        return match request.method.as_str() {
            "GET" => get(state, bot_id, stream),
            "PATCH" => patch(state, bot_id, request, stream),
            _ => not_allowed(stream),
        };
    }
    not_found(stream)
}

fn app_data(state: &Arc<ChannelState>) -> Result<PathBuf, Problem> {
    let store = routes::store(state).map_err(|message| Problem::new("store_error", message))?;
    store
        .path()
        .parent()
        .and_then(|path| path.parent())
        .map(PathBuf::from)
        .ok_or_else(|| {
            Problem::new(
                "bot_config_unavailable",
                "cannot derive the app-data directory from the store path",
            )
        })
}

fn list(state: &Arc<ChannelState>, stream: &mut TcpStream) -> Result<(), String> {
    let app_data = match app_data(state) {
        Ok(path) => path,
        Err(problem) => return fail(stream, 502, problem),
    };
    let router = match state.config_cache.router(&app_data) {
        Ok(router) => router,
        Err(error) => return fail(stream, 502, Problem::new("bot_config_unavailable", error)),
    };
    match bots::list_views_cached(&app_data, router.as_deref()) {
        Ok(views) => send(stream, 200, &Json::Array(views)),
        Err(error) => fail(stream, 502, Problem::new("bot_config_unavailable", error)),
    }
}

fn get(state: &Arc<ChannelState>, bot_id: &str, stream: &mut TcpStream) -> Result<(), String> {
    let app_data = match app_data(state) {
        Ok(path) => path,
        Err(problem) => return fail(stream, 502, problem),
    };
    let router = match state.config_cache.router(&app_data) {
        Ok(router) => router,
        Err(error) => return fail(stream, 502, Problem::new("bot_config_unavailable", error)),
    };
    match bots::get_view_cached(&app_data, bot_id, router.as_deref()) {
        Ok(view) => send(stream, 200, &view),
        Err(error) => fail(
            stream,
            status(error.code),
            Problem::new(error.code, error.message),
        ),
    }
}

fn create(
    state: &Arc<ChannelState>,
    request: &Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let app_data = match app_data(state) {
        Ok(path) => path,
        Err(problem) => return fail(stream, 502, problem),
    };
    mutate(state, request, stream, &app_data, None)
}

fn patch(
    state: &Arc<ChannelState>,
    bot_id: &str,
    request: &Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let app_data = match app_data(state) {
        Ok(path) => path,
        Err(problem) => return fail(stream, 502, problem),
    };
    mutate(state, request, stream, &app_data, Some(bot_id))
}

fn mutate(
    state: &Arc<ChannelState>,
    request: &Request,
    stream: &mut TcpStream,
    app_data: &std::path::Path,
    bot_id: Option<&str>,
) -> Result<(), String> {
    let Some(key) = idempotency_key(request) else {
        return fail(
            stream,
            400,
            Problem::new("idempotency_key_required", "Idempotency-Key is required"),
        );
    };
    let guard = super::lock(&state.bot_mutations);
    if let Some(existing) = replay(state, &key)? {
        drop(guard);
        let view = bots::get_view(app_data, &existing)
            .unwrap_or_else(|_| Json::object(vec![("id", Json::string(existing))]));
        return send(stream, 200, &view);
    }
    let body = match request.json() {
        Ok(body) => body,
        Err(error) => {
            drop(guard);
            return fail(stream, 400, Problem::new("invalid_json", error.to_string()));
        }
    };
    let result = match bot_id {
        Some(id) => bots::patch_from_json(app_data, id, &body),
        None => bots::create_from_json(app_data, &body),
    };
    if let Ok(view) = &result
        && let Some(id) = view.get("id").and_then(Json::as_str)
    {
        remember(state, key, id);
    }
    drop(guard);
    match result {
        Ok(view) => {
            let status = if bot_id.is_some() { 200 } else { 201 };
            send(stream, status, &view)
        }
        Err(error) => fail(
            stream,
            status(error.code),
            Problem::new(error.code, error.message),
        ),
    }
}

fn replay(state: &Arc<ChannelState>, key: &str) -> Result<Option<String>, String> {
    let existing = state
        .bot_keys
        .lock()
        .map_err(|error| error.to_string())?
        .get(key)
        .cloned();
    Ok(existing)
}

fn remember(state: &Arc<ChannelState>, key: String, bot_id: &str) {
    if let Ok(mut keys) = state.bot_keys.lock() {
        keys.insert(key, bot_id.to_string());
    }
}

fn idempotency_key(request: &Request) -> Option<String> {
    let key = request.header("idempotency-key")?;
    (key.len() >= 8).then(|| key.to_string())
}

fn status(code: &str) -> u16 {
    match code {
        "unknown_bot" => 404,
        "bot_exists" | "router_config_unavailable" | "delegate_archived" | "delegate_wider" => 409,
        "internal_error" => 500,
        _ => 400,
    }
}

/// `/v1/bots` keeps serving agent views through C1 1.x; every response says
/// it is deprecated and names `/v1/agents` as its successor.
const DEPRECATION: [(&str, &str); 2] = [
    ("Deprecation", "true"),
    ("Link", "</v1/agents>; rel=\"successor-version\""),
];

fn send(stream: &mut TcpStream, status: u16, value: &Json) -> Result<(), String> {
    if let Err(error) = crate::channel::http::respond_with_headers(
        stream,
        status,
        "application/json; charset=utf-8",
        &DEPRECATION,
        value.to_string().as_bytes(),
    ) {
        eprintln!("hutch channel: cannot write the response: {error}");
    }
    Ok(())
}

fn fail(stream: &mut TcpStream, status: u16, problem: Problem) -> Result<(), String> {
    send(stream, status, &problem.to_json())
}

fn not_allowed(stream: &mut TcpStream) -> Result<(), String> {
    fail(
        stream,
        405,
        Problem::new("method_not_allowed", "method not allowed"),
    )
}

fn not_found(stream: &mut TcpStream) -> Result<(), String> {
    fail(stream, 404, Problem::new("not_found", "not found"))
}
