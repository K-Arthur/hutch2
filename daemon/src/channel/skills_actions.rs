//! Skill lifecycle routes: enable/disable, reload, on-demand activation and
//! reference reads. Activation/read budgets are kept per run in memory.

use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::Arc;

use crate::channel::http::Request;
use crate::channel::problem::Problem;
use crate::channel::{ChannelState, routes};
use crate::json::Json;
use crate::skills::{self};

pub(super) fn reload(state: &Arc<ChannelState>, stream: &mut TcpStream) -> Result<(), String> {
    let app_data = match app_data(state) {
        Ok(path) => path,
        Err(problem) => return fail(stream, 502, problem),
    };
    let store = match routes::store(state) {
        Ok(store) => store,
        Err(message) => return fail(stream, 502, Problem::new("store_error", message)),
    };
    match skills::reload(&app_data, &store) {
        Ok(view) => {
            state
                .skills_sessions
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clear();
            routes::respond(stream, 200, &view);
            Ok(())
        }
        Err(error) => fail(stream, 502, Problem::new("skill_load_failed", error)),
    }
}

pub(super) fn set_enabled(
    state: &Arc<ChannelState>,
    skill_id: &str,
    enabled: bool,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let app_data = match app_data(state) {
        Ok(path) => path,
        Err(problem) => return fail(stream, 502, problem),
    };
    if !skills::skill_exists(&app_data, skill_id) {
        return fail(
            stream,
            404,
            Problem::new("unknown_skill", format!("unknown skill {skill_id}")),
        );
    }
    match skills::set_enabled(&app_data, skill_id, enabled) {
        Ok(changed) => {
            let view = Json::object(vec![
                ("skill_id", Json::string(skill_id)),
                ("enabled", Json::from(enabled)),
                ("changed", Json::from(changed)),
            ]);
            routes::respond(stream, 200, &view);
            Ok(())
        }
        Err(error) => fail(stream, 502, Problem::new("skill_state_failed", error)),
    }
}

pub(super) fn activate(
    state: &Arc<ChannelState>,
    skill_id: &str,
    request: &Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let body = match optional_json(request) {
        Ok(body) => body,
        Err(error) => return fail(stream, 400, Problem::new("invalid_json", error)),
    };
    let app_data = match app_data(state) {
        Ok(path) => path,
        Err(problem) => return fail(stream, 502, problem),
    };
    if !skills::skill_exists(&app_data, skill_id) {
        return fail(
            stream,
            404,
            Problem::new("unknown_skill", format!("unknown skill {skill_id}")),
        );
    }
    let store = match routes::store(state) {
        Ok(store) => store,
        Err(message) => return fail(stream, 502, Problem::new("store_error", message)),
    };
    let key = session_key(&body);
    let run_id = body
        .get("run_id")
        .and_then(Json::as_str)
        .map(str::to_string);
    let bot_id = body
        .get("bot_id")
        .and_then(Json::as_str)
        .map(str::to_string);
    let new_turn = body
        .get("next_turn")
        .and_then(Json::as_bool)
        .unwrap_or(false);
    let mut sessions = state
        .skills_sessions
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    let session = sessions.entry(key).or_default();
    if new_turn {
        session.next_turn();
    }
    let result = match (&run_id, &bot_id) {
        (Some(run_id), _) => session.activate_for_run(&app_data, &store, run_id, skill_id),
        (None, bot) => session.activate(&app_data, &store, bot.as_deref(), skill_id),
    };
    match result {
        Ok(active) => {
            routes::respond(stream, 200, &active.to_json());
            Ok(())
        }
        Err(error) => fail_skill(stream, error),
    }
}

pub(super) fn read(
    state: &Arc<ChannelState>,
    skill_id: &str,
    request: &Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let body = match request.json() {
        Ok(body) => body,
        Err(error) => return fail(stream, 400, Problem::new("invalid_json", error.to_string())),
    };
    let Some(path) = body.get("path").and_then(Json::as_str) else {
        return fail(
            stream,
            400,
            Problem::new("path_required", "a references/ or assets/ path is required"),
        );
    };
    let app_data = match app_data(state) {
        Ok(path) => path,
        Err(problem) => return fail(stream, 502, problem),
    };
    if !skills::skill_exists(&app_data, skill_id) {
        return fail(
            stream,
            404,
            Problem::new("unknown_skill", format!("unknown skill {skill_id}")),
        );
    }
    let store = match routes::store(state) {
        Ok(store) => store,
        Err(message) => return fail(stream, 502, Problem::new("store_error", message)),
    };
    read_session(state, &app_data, &store, skill_id, path, &body, stream)
}

fn read_session(
    state: &Arc<ChannelState>,
    app_data: &std::path::Path,
    store: &Arc<crate::store::Store>,
    skill_id: &str,
    path: &str,
    body: &Json,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let key = session_key(body);
    let run_id = body
        .get("run_id")
        .and_then(Json::as_str)
        .map(str::to_string);
    let bot_id = body
        .get("bot_id")
        .and_then(Json::as_str)
        .map(str::to_string);
    let new_turn = body
        .get("next_turn")
        .and_then(Json::as_bool)
        .unwrap_or(false);
    let mut sessions = state
        .skills_sessions
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    let session = sessions.entry(key).or_default();
    if new_turn {
        session.next_turn();
    }
    let result = match (&run_id, &bot_id) {
        (Some(run_id), _) => {
            session.read_reference_for_run(app_data, store, run_id, skill_id, path)
        }
        (None, bot) => session.read_reference(app_data, store, bot.as_deref(), skill_id, path),
    };
    match result {
        Ok(read) => {
            routes::respond(stream, 200, &read.to_json());
            Ok(())
        }
        Err(error) => fail_skill(stream, error),
    }
}

fn optional_json(request: &Request) -> Result<Json, String> {
    if request.body.iter().all(u8::is_ascii_whitespace) {
        return Ok(Json::object(vec![]));
    }
    request.json().map_err(|error| error.to_string())
}

fn session_key(body: &Json) -> String {
    body.get("run_id")
        .and_then(Json::as_str)
        .filter(|value| !value.trim().is_empty())
        .map(|value| format!("run:{value}"))
        .unwrap_or_else(|| "default".to_string())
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
                "skills_unavailable",
                "cannot derive the app-data directory from the store path",
            )
        })
}

fn fail_skill(stream: &mut TcpStream, error: String) -> Result<(), String> {
    let code = error
        .split(':')
        .next()
        .unwrap_or("skill_error")
        .trim()
        .to_string();
    let status = if error.contains("unknown skill") {
        404
    } else if error.starts_with("skill_budget_exceeded")
        || error.starts_with("skill_disabled")
        || error.contains("first-use gate")
    {
        409
    } else if error.starts_with("skill_denied") {
        403
    } else if error.starts_with("skill_path_refused")
        || error.starts_with("skill_binary_refused")
        || error.starts_with("skill_file_missing")
    {
        400
    } else {
        502
    };
    let normalized = if error.contains("unknown skill") {
        "unknown_skill".to_string()
    } else if error.contains("first-use gate") {
        "gate_required".to_string()
    } else {
        code
    };
    fail(stream, status, Problem::new(normalized, error))
}

fn fail(stream: &mut TcpStream, status: u16, problem: Problem) -> Result<(), String> {
    routes::respond_problem(stream, status, problem);
    Ok(())
}
