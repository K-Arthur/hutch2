//! `/v1/ready-made` bearer-gated routes: the assistants Hutch ships (Studio and
//! Planner), and adding one. Adding writes skills and a bot; it never allows a
//! skill. That stays with the first-use gate at `/v1/skills/{id}/gate`.

use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::Arc;

use crate::channel::ChannelState;
use crate::channel::http::Request;
use crate::channel::problem::Problem;
use crate::channel::routes;
use crate::ready_made;

pub(super) fn route(
    state: &Arc<ChannelState>,
    request: &Request,
    stream: &mut TcpStream,
    parts: &[&str],
) -> Option<Result<(), String>> {
    if parts.len() < 2 || parts[0] != "v1" || parts[1] != "ready-made" {
        return None;
    }
    Some(match (request.method.as_str(), &parts[2..]) {
        ("GET", []) => list(state, stream),
        ("POST", [id, "add"]) => add(state, id, stream),
        (_, [] | [_, "add"]) => fail(
            stream,
            405,
            Problem::new("method_not_allowed", "method not allowed for this route"),
        ),
        _ => fail(
            stream,
            404,
            Problem::new("not_found", "no route for this path"),
        ),
    })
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
                "ready_made_unavailable",
                "cannot derive the app-data directory from the store path",
            )
        })
}

fn list(state: &Arc<ChannelState>, stream: &mut TcpStream) -> Result<(), String> {
    match app_data(state) {
        Ok(path) => {
            routes::respond(stream, 200, &ready_made::list(&path));
            Ok(())
        }
        Err(problem) => fail(stream, 502, problem),
    }
}

fn add(state: &Arc<ChannelState>, id: &str, stream: &mut TcpStream) -> Result<(), String> {
    let app_data = match app_data(state) {
        Ok(path) => path,
        Err(problem) => return fail(stream, 502, problem),
    };
    let store = match routes::store(state) {
        Ok(store) => store,
        Err(message) => return fail(stream, 502, Problem::new("store_error", message)),
    };
    match ready_made::add(&app_data, &store, id) {
        Ok(view) => {
            routes::respond(stream, 201, &view);
            Ok(())
        }
        Err(error) => {
            let status = match error.code {
                "unknown_ready_made" => 404,
                "ready_made_exists" | "workspace_not_set" => 409,
                _ => 502,
            };
            fail(stream, status, Problem::new(error.code, error.message))
        }
    }
}

fn fail(stream: &mut TcpStream, status: u16, problem: Problem) -> Result<(), String> {
    routes::respond_problem(stream, status, problem);
    Ok(())
}
