use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::channel::http::Request;
use crate::channel::problem::Problem;
use crate::channel::{ChannelState, routes};
use crate::json::Json;
use crate::skills::{self, gate};

pub(super) fn route(
    state: &Arc<ChannelState>,
    request: &Request,
    stream: &mut TcpStream,
    parts: &[&str],
) -> Option<Result<(), String>> {
    if parts.len() < 2 || parts[0] != "v1" || parts[1] != "skills" {
        return None;
    }
    Some(match (request.method.as_str(), parts.len()) {
        ("GET", 2) => list(state, stream),
        ("GET", 3) => get(state, parts[2], stream),
        ("POST", 4) if parts[3] == "gate" => pass_gate(state, parts[2], request, stream),
        ("GET" | "POST", _) => {
            routes::respond_problem(
                stream,
                405,
                Problem::new("method_not_allowed", "method not allowed for this route"),
            );
            Ok(())
        }
        _ => {
            routes::respond_problem(
                stream,
                404,
                Problem::new("not_found", "no route for this path"),
            );
            Ok(())
        }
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
                "skills_unavailable",
                "cannot derive the app-data directory from the store path",
            )
        })
}

fn list(state: &Arc<ChannelState>, stream: &mut TcpStream) -> Result<(), String> {
    let app_data = match app_data(state) {
        Ok(path) => path,
        Err(problem) => return fail(stream, 502, problem),
    };
    let store = match routes::store(state) {
        Ok(store) => store,
        Err(message) => return fail(stream, 502, Problem::new("store_error", message)),
    };
    let skills = match skills::load_skills(&app_data) {
        Ok(skills) => skills,
        Err(error) => return fail(stream, 502, Problem::new("skill_load_failed", error)),
    };
    let mut views = Vec::new();
    for skill in &skills {
        let status = match gate::gate_status(&store, skill) {
            Ok(status) => status,
            Err(error) => return fail(stream, 502, Problem::new("store_error", error)),
        };
        views.push(skill.summary_json(&status));
    }
    routes::respond(stream, 200, &Json::Array(views));
    Ok(())
}

fn get(state: &Arc<ChannelState>, skill_id: &str, stream: &mut TcpStream) -> Result<(), String> {
    let app_data = match app_data(state) {
        Ok(path) => path,
        Err(problem) => return fail(stream, 502, problem),
    };
    let store = match routes::store(state) {
        Ok(store) => store,
        Err(message) => return fail(stream, 502, Problem::new("store_error", message)),
    };
    if !existing_skill(&app_data, skill_id) {
        return fail(
            stream,
            404,
            Problem::new("unknown_skill", format!("unknown skill {skill_id}")),
        );
    }
    let skill = match skills::load_skill(&app_data, skill_id) {
        Ok(skill) => skill,
        Err(error) => return fail(stream, 502, Problem::new("skill_load_failed", error)),
    };
    let status = match gate::gate_status(&store, &skill) {
        Ok(status) => status,
        Err(error) => return fail(stream, 502, Problem::new("store_error", error)),
    };
    routes::respond(stream, 200, &skill.full_json(&status));
    Ok(())
}

fn pass_gate(
    state: &Arc<ChannelState>,
    skill_id: &str,
    request: &Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let app_data = match app_data(state) {
        Ok(path) => path,
        Err(problem) => return fail(stream, 502, problem),
    };
    let store = match routes::store(state) {
        Ok(store) => store,
        Err(message) => return fail(stream, 502, Problem::new("store_error", message)),
    };
    if !existing_skill(&app_data, skill_id) {
        return fail(
            stream,
            404,
            Problem::new("unknown_skill", format!("unknown skill {skill_id}")),
        );
    }
    let body = match request.json() {
        Ok(body) => body,
        Err(error) => return fail(stream, 400, Problem::new("invalid_json", error.to_string())),
    };
    let Some(digest) = body.get("digest").and_then(Json::as_str) else {
        return fail(
            stream,
            400,
            Problem::new(
                "digest_required",
                "the shown skill digest is required to pass the gate",
            ),
        );
    };
    let skill = match skills::load_skill(&app_data, skill_id) {
        Ok(skill) => skill,
        Err(error) => return fail(stream, 502, Problem::new("skill_load_failed", error)),
    };
    match gate::pass_gate(&store, &skill, digest) {
        Ok(status) => {
            let view = Json::object(vec![
                ("skill_id", Json::string(&skill.id)),
                ("digest", Json::string(&skill.digest)),
                ("gate", status.to_json()),
            ]);
            routes::respond(stream, 200, &view);
            Ok(())
        }
        Err(error) if error.contains("digest mismatch") => {
            fail(stream, 409, Problem::new("gate_digest_mismatch", error))
        }
        Err(error) => fail(stream, 502, Problem::new("gate_record_failed", error)),
    }
}

fn existing_skill(app_data: &Path, skill_id: &str) -> bool {
    if skills::validate_skill_id(skill_id).is_err() {
        return false;
    }
    skills::skill_dir(app_data, skill_id).is_dir()
}

fn fail(stream: &mut TcpStream, status: u16, problem: Problem) -> Result<(), String> {
    routes::respond_problem(stream, status, problem);
    Ok(())
}
