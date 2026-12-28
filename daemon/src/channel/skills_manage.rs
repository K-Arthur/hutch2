//! `/v1/skills` routes for managed installs: browse a source, stage and
//! review, commit or discard, check for an update, roll back, remove, list
//! what Hutch installed, recover an interrupted change, and keep the keys
//! whose signed commits mark a source `signed`. These match
//! before the per-skill routes, so `install`, `managed`, `recovery`,
//! `trust` and `catalog` are never read as skill ids.

use std::net::TcpStream;
use std::sync::Arc;

use crate::json::Json;
use crate::skills::install::{self, Refused};
use crate::skills::source::Spec;
use crate::skills::{managed_ops, signers};

use super::http::Request;
use super::problem::Problem;
use super::{ChannelState, routes};

pub(super) fn route(
    state: &Arc<ChannelState>,
    request: &Request,
    stream: &mut TcpStream,
    parts: &[&str],
) -> Option<Result<(), String>> {
    if parts.len() < 3 || parts[0] != "v1" || parts[1] != "skills" {
        return None;
    }
    let app = match super::skills::app_data(state) {
        Ok(app) => app,
        Err(problem) => {
            routes::respond_problem(stream, 503, problem);
            return Some(Ok(()));
        }
    };
    let app = app.as_path();
    let outcome: Result<(u16, Json), Refused> = match (request.method.as_str(), &parts[2..]) {
        ("POST", ["catalog"]) => body(request).and_then(|b| {
            crate::skills::browse::browse(app, &spec(&b)?)
                .map(|v| (200, v))
                .map_err(|e| Refused::new(502, "fetch_failed", e))
        }),
        ("POST", ["install", "stage"]) => body(request).and_then(|b| {
            let folder = text(&b, "folder").unwrap_or_else(|| ".".to_string());
            install::stage(app, &spec(&b)?, &folder).map(|v| (201, v))
        }),
        ("POST", ["install", stage, "commit"]) => body(request).and_then(|b| {
            let digest = text(&b, "digest").unwrap_or_default();
            install::commit(app, stage, &digest).map(|v| (200, v))
        }),
        ("DELETE", ["install", stage]) => install::discard(app, stage).map(|v| (200, v)),
        ("GET", ["managed"]) => managed_ops::list(app).map(|v| (200, v)),
        ("GET", ["trust"]) => Ok((200, signers::to_json(&signers::load(app)))),
        ("POST", ["trust"]) => body(request).and_then(|b| {
            let principal = text(&b, "principal").unwrap_or_default();
            let key = text(&b, "public_key").unwrap_or_default();
            signers::add(app, &principal, &key)
                .map(|list| (200, signers::to_json(&list)))
                .map_err(|e| Refused::new(400, "bad_request", e))
        }),
        ("DELETE", ["trust", principal]) => signers::remove(app, principal)
            .map(|list| (200, signers::to_json(&list)))
            .map_err(|e| Refused::new(500, "write_failed", e)),
        ("GET", ["recovery"]) => managed_ops::pending(app).map(|v| (200, v)),
        ("POST", ["recovery", op]) => body(request).and_then(|b| {
            let action = text(&b, "action").unwrap_or_default();
            managed_ops::recover(app, op, &action).map(|v| (200, v))
        }),
        ("POST", [id, "update"]) => managed_ops::check_update(app, id).map(|v| (200, v)),
        ("POST", [id, "rollback"]) => managed_ops::rollback(app, id).map(|v| (200, v)),
        ("DELETE", [id]) => managed_ops::remove(app, id).map(|v| (200, v)),
        _ => return None,
    };
    Some(answer(stream, outcome))
}

fn answer(stream: &mut TcpStream, outcome: Result<(u16, Json), Refused>) -> Result<(), String> {
    match outcome {
        Ok((status, view)) => routes::respond(stream, status, &view),
        Err(refused) => {
            let mut problem = Problem::new(refused.code, refused.message);
            if let Some(details) = refused.details {
                problem = problem.with_details(details);
            }
            routes::respond_problem(stream, refused.status, problem);
        }
    }
    Ok(())
}

fn body(request: &Request) -> Result<Json, Refused> {
    if request.body.iter().all(u8::is_ascii_whitespace) {
        return Ok(Json::object(vec![]));
    }
    request
        .json()
        .map_err(|error| Refused::new(400, "invalid_json", error.to_string()))
}

fn text(body: &Json, key: &str) -> Option<String> {
    body.get(key).and_then(Json::as_str).map(str::to_string)
}

fn spec(body: &Json) -> Result<Spec, Refused> {
    let repo =
        text(body, "repo").ok_or_else(|| Refused::new(400, "bad_request", "repo is required"))?;
    let reference = text(body, "reference").unwrap_or_else(|| "HEAD".to_string());
    Ok(Spec { repo, reference })
}
