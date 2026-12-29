//! `/v1/coding/workspaces` routes.

use std::net::TcpStream;
use std::sync::Arc;

use crate::json::Json;

use super::{
    cached_response, fail_coding, fail_problem, json_body, method_not_allowed, not_found,
    optional_text, reject_unknown, remember_response, required_text, respond,
};
use crate::channel::{ChannelState, http};

pub(super) fn route(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    parts: &[&str],
) -> Result<(), ()> {
    match (parts.len(), request.method.as_str()) {
        (3, "GET") => {
            respond(stream, 200, &state.coding.workspace.workspaces_json());
            Ok(())
        }
        (3, "POST") => add(state, request, stream),
        (4, "GET") => show(state, stream, parts[3]),
        (5, "GET") if parts[4] == "changes" => changes(state, stream, parts[3]),
        (5, "POST") if parts[4] == "trust" => trust(state, request, stream, parts[3]),
        (5, "POST") if parts[4] == "worktrees" => worktree(state, request, stream, parts[3]),
        (5, "POST") if parts[4] == "commit" => commit(state, request, stream, parts[3]),
        (3..=5, _) => {
            method_not_allowed(stream);
            Ok(())
        }
        _ => {
            not_found(stream, &request.path);
            Ok(())
        }
    }
}

fn add(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
) -> Result<(), ()> {
    if let Some(value) = cached_response(state, request, "coding-workspace-add") {
        respond(stream, 201, &value);
        return Ok(());
    }
    let body = json_body(request, stream)?;
    if let Err(problem) = reject_unknown(&body, &["path", "name"]) {
        crate::channel::routes::respond_problem(stream, 400, problem);
        return Ok(());
    }
    let path = required_text(&body, "path", stream)?;
    let name = match optional_text(&body, "name") {
        Ok(name) => name,
        Err(problem) => {
            crate::channel::routes::respond_problem(stream, 400, problem);
            return Ok(());
        }
    };
    match state.coding.workspace.add_workspace(&path, name.as_deref()) {
        Ok(value) => {
            remember_response(state, request, "coding-workspace-add", &value);
            respond(stream, 201, &value);
        }
        Err(error) => fail_coding(stream, error),
    }
    Ok(())
}

fn show(state: &Arc<ChannelState>, stream: &mut TcpStream, id: &str) -> Result<(), ()> {
    match state.coding.workspace.workspace_json(id) {
        Ok(value) => respond(stream, 200, &value),
        Err(error) => fail_coding(stream, error),
    }
    Ok(())
}

fn changes(state: &Arc<ChannelState>, stream: &mut TcpStream, id: &str) -> Result<(), ()> {
    match state.coding.workspace.workspace_changes(id) {
        Ok(value) => respond(stream, 200, &value),
        Err(error) => fail_coding(stream, error),
    }
    Ok(())
}

fn trust(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    id: &str,
) -> Result<(), ()> {
    let scope = format!("coding-workspace-trust:{id}");
    if let Some(value) = cached_response(state, request, &scope) {
        respond(stream, 200, &value);
        return Ok(());
    }
    let body = json_body(request, stream)?;
    if let Err(problem) = reject_unknown(&body, &["trusted"]) {
        crate::channel::routes::respond_problem(stream, 400, problem);
        return Ok(());
    }
    let Some(trusted) = body.get("trusted").and_then(Json::as_bool) else {
        fail_problem(stream, 400, "invalid_request", "trusted must be a boolean");
        return Ok(());
    };
    match state.coding.workspace.set_workspace_trusted(id, trusted) {
        Ok(value) => {
            remember_response(state, request, &scope, &value);
            respond(stream, 200, &value);
        }
        Err(error) => fail_coding(stream, error),
    }
    Ok(())
}

fn worktree(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    id: &str,
) -> Result<(), ()> {
    let body = json_body(request, stream)?;
    if let Err(problem) = reject_unknown(&body, &["branch", "base"]) {
        crate::channel::routes::respond_problem(stream, 400, problem);
        return Ok(());
    }
    let branch = required_text(&body, "branch", stream)?;
    let base = match optional_text(&body, "base") {
        Ok(base) => base,
        Err(problem) => {
            crate::channel::routes::respond_problem(stream, 400, problem);
            return Ok(());
        }
    };
    match state
        .coding
        .workspace
        .add_worktree(id, &branch, base.as_deref())
    {
        Ok(value) => respond(stream, 201, &value),
        Err(error) => fail_coding(stream, error),
    }
    Ok(())
}

fn commit(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    id: &str,
) -> Result<(), ()> {
    let scope = format!("coding-commit:{id}");
    if let Some(value) = cached_response(state, request, &scope) {
        respond(stream, 202, &value);
        return Ok(());
    }
    let body = json_body(request, stream)?;
    if let Err(problem) = reject_unknown(&body, &["message", "files"]) {
        crate::channel::routes::respond_problem(stream, 400, problem);
        return Ok(());
    }
    let message = required_text(&body, "message", stream)?;
    let files = match parse_files(&body) {
        Ok(files) => files,
        Err(problem) => {
            crate::channel::routes::respond_problem(stream, 400, problem);
            return Ok(());
        }
    };
    match state
        .coding
        .workspace
        .commit_workspace(id, &message, files.as_deref())
    {
        Ok(value) => {
            remember_response(state, request, &scope, &value);
            respond(stream, 202, &value);
        }
        Err(error) => fail_coding(stream, error),
    }
    Ok(())
}

fn parse_files(body: &Json) -> Result<Option<Vec<String>>, crate::channel::problem::Problem> {
    match body.get("files") {
        None | Some(Json::Null) => Ok(None),
        Some(Json::Array(items)) => {
            let mut files = Vec::new();
            for item in items {
                let Some(path) = item
                    .as_str()
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                else {
                    return Err(crate::channel::problem::Problem::new(
                        "invalid_request",
                        "files must contain non-empty path strings",
                    ));
                };
                files.push(path.to_string());
            }
            Ok(Some(files))
        }
        Some(_) => Err(crate::channel::problem::Problem::new(
            "invalid_request",
            "files must be an array of paths",
        )),
    }
}
