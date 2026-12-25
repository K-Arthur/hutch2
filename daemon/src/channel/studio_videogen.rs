//! `/v1/studio/videogen/*` routes: adapter list, provider config, upfront
//! cost estimate, 480p fast-draft submit, 720p/1080p promote confirmation,
//! job status/cancel, and non-destructive B-roll / jump-cut rescue insert.

use std::net::TcpStream;
use std::sync::Arc;

use crate::json::Json;
use crate::media::provenance::GeneratedBrollInsert;

use super::ChannelState;
use super::http;
use super::studio::{finish, parse_body, problem, report, respond};

pub(super) fn route(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    rest: &[&str],
) -> Result<(), String> {
    let method = request.method.as_str();
    match (method, rest) {
        ("GET", ["videogen", "adapters"]) => {
            respond(stream, 200, state.studio.videogen_list_adapters())
        }
        ("POST", ["videogen", "providers"]) => {
            let body = match parse_body(request, false) {
                Ok(b) => b,
                Err(e) => return report(stream, e),
            };
            finish(stream, 200, state.studio.videogen_configure_provider(&body))
        }
        ("POST", ["videogen", "estimate"]) => {
            let body = match parse_body(request, false) {
                Ok(b) => b,
                Err(e) => return report(stream, e),
            };
            finish(stream, 200, state.studio.videogen_estimate(&body))
        }
        ("GET", ["videogen", "jobs"]) => finish(stream, 200, state.studio.videogen_list_jobs()),
        ("POST", ["videogen", "jobs"]) => submit_job(state, request, stream),
        ("GET", ["videogen", "jobs", id]) => finish(stream, 200, state.studio.videogen_get_job(id)),
        ("POST", ["videogen", "jobs", id, "promote"]) => {
            let body = match parse_body(request, true) {
                Ok(b) => b,
                Err(e) => return report(stream, e),
            };
            finish(stream, 200, state.studio.videogen_promote_job(id, &body))
        }
        ("POST", ["videogen", "jobs", id, "cancel"]) => {
            finish(stream, 200, state.studio.videogen_cancel_job(id))
        }
        ("POST", ["videogen", "jobs", id, "insert"]) => insert_job(state, request, stream, id),
        _ => fallback(request, stream, rest),
    }
}

fn submit_job(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let body = match parse_body(request, false) {
        Ok(b) => b,
        Err(e) => return report(stream, e),
    };
    match state.studio.videogen_submit_draft(&body) {
        Ok(job) => {
            let hit = job.get("cache_hit").and_then(Json::as_bool) == Some(true);
            respond(stream, if hit { 200 } else { 202 }, job)
        }
        Err(err) => report(stream, err),
    }
}

fn insert_job(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    job_id: &str,
) -> Result<(), String> {
    let body = match parse_body(request, false) {
        Ok(b) => b,
        Err(e) => return report(stream, e),
    };
    let project_id = body.get("project_id").and_then(Json::as_str).unwrap_or("");
    if project_id.is_empty() {
        return problem(stream, 400, "invalid_request", "project_id is required");
    }
    let job = match state.studio.videogen_get_job(job_id) {
        Ok(job) => job,
        Err(err) => return report(stream, err),
    };
    if job.get("state").and_then(Json::as_str) != Some("completed") {
        return problem(
            stream,
            409,
            "videogen_not_completed",
            "only completed videogen jobs can be inserted into a timeline",
        );
    }
    finish(
        stream,
        200,
        state.media.insert_generated_broll(GeneratedBrollInsert {
            project_id,
            job: &job,
            options: &body,
        }),
    )
}

fn fallback(request: &http::Request, stream: &mut TcpStream, rest: &[&str]) -> Result<(), String> {
    let known = matches!(
        rest,
        ["videogen", "adapters"]
            | ["videogen", "providers"]
            | ["videogen", "estimate"]
            | ["videogen", "jobs"]
            | ["videogen", "jobs", _]
            | ["videogen", "jobs", _, "promote"]
            | ["videogen", "jobs", _, "cancel"]
            | ["videogen", "jobs", _, "insert"]
    );
    if known {
        problem(
            stream,
            405,
            "method_not_allowed",
            format!("method {} not allowed", request.method),
        )
    } else {
        problem(
            stream,
            404,
            "not_found",
            format!("no studio videogen route for {}", request.path),
        )
    }
}
