use std::net::TcpStream;
use std::sync::Arc;

use crate::json::Json;

use super::problem::Problem;
use super::{ChannelState, http, routes};

pub(super) fn route(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    parts: &[&str],
) -> Option<Result<(), String>> {
    if parts.len() == 2 && parts[0] == "v1" && parts[1] == "digest" {
        return Some(digest(state, request, stream));
    }
    if parts.len() == 2 && parts[0] == "v1" && parts[1] == "brief" {
        return Some(brief(state, request, stream));
    }
    if parts.len() >= 3 && parts[0] == "v1" && parts[1] == "triggers" && parts[2] == "webhook" {
        return Some(webhook(state, request, stream, parts));
    }
    None
}

fn digest(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    if request.method != "GET" {
        routes::respond_problem(
            stream,
            405,
            Problem::new("method_not_allowed", "use GET for /v1/digest"),
        );
        return Ok(());
    }
    let store = routes::store(state)?;
    match crate::scheduler::latest_digest(&store) {
        Ok(Some(digest)) => {
            routes::respond(stream, 200, &digest);
            Ok(())
        }
        Ok(None) => {
            routes::respond_problem(
                stream,
                404,
                Problem::new(
                    "digest_not_ready",
                    "no morning digest has been produced yet",
                ),
            );
            Ok(())
        }
        Err(error) => {
            routes::respond_problem(stream, 502, Problem::new("digest_unavailable", error));
            Ok(())
        }
    }
}

fn brief(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    if request.method != "GET" {
        routes::respond_problem(
            stream,
            405,
            Problem::new("method_not_allowed", "use GET for /v1/brief"),
        );
        return Ok(());
    }
    let store = routes::store(state)?;
    match crate::scheduler::latest_brief(&store) {
        Ok(Some(brief)) => {
            routes::respond(stream, 200, &brief);
            Ok(())
        }
        Ok(None) => {
            routes::respond_problem(
                stream,
                404,
                Problem::new("brief_not_ready", "no morning brief has been produced yet"),
            );
            Ok(())
        }
        Err(error) => {
            routes::respond_problem(stream, 502, Problem::new("brief_unavailable", error));
            Ok(())
        }
    }
}

fn webhook(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    parts: &[&str],
) -> Result<(), String> {
    if request.method != "POST" {
        routes::respond_problem(
            stream,
            405,
            Problem::new("method_not_allowed", "use POST for a webhook trigger"),
        );
        return Ok(());
    }
    let body = match std::str::from_utf8(&request.body) {
        Ok(text) => text,
        Err(_) => {
            routes::respond_problem(
                stream,
                400,
                Problem::new("invalid_body", "webhook body must be UTF-8"),
            );
            return Ok(());
        }
    };
    if let Err(problem) = private_refusal(body) {
        routes::respond_problem(stream, 400, problem);
        return Ok(());
    }
    let path = if parts.len() == 3 {
        "/".to_string()
    } else {
        format!("/{}", parts[3..].join("/"))
    };
    let now = crate::time::now_rfc3339();
    deprecated_use(state, &path, &now, body.len());
    match crate::scheduler::webhook_received(state, &path, body, &now, None) {
        Ok(result) => {
            routes::respond(stream, 200, &with_deprecation(result));
            Ok(())
        }
        Err(error) => {
            routes::respond_problem(stream, 502, Problem::new("trigger_failed", error));
            Ok(())
        }
    }
}

pub(super) fn private_refusal(body: &str) -> Result<(), Problem> {
    let Ok(value) = crate::json::parse(body) else {
        return Ok(());
    };
    match value.get("private") {
        Some(Json::Bool(true)) => Err(Problem::new(
            "private_not_supported",
            "webhook-triggered runs record the event body and cannot be private",
        )),
        Some(Json::Bool(false)) | None => Ok(()),
        Some(_) => Err(Problem::new(
            "invalid_private_flag",
            "private must be a boolean",
        )),
    }
}

/// The bearer-token webhook route still works for one release; each use is
/// recorded so the person can see which callers to move to a hook token.
fn deprecated_use(state: &Arc<ChannelState>, path: &str, now: &str, bytes: usize) {
    let entry = Json::object(vec![
        ("path", Json::string(path)),
        ("route", Json::string("bearer")),
        ("deprecated", Json::from(true)),
        ("received_at", Json::string(now)),
        ("status", Json::string("accepted")),
        ("bytes", Json::from(bytes)),
    ]);
    if let Err(error) = crate::scheduler::hook_deliveries::record(state, entry) {
        eprintln!("hutch hooks: cannot record a deprecated webhook use: {error}");
    }
}

fn with_deprecation(result: Json) -> Json {
    let mut entries = match result {
        Json::Object(entries) => entries,
        other => vec![("result".to_string(), other)],
    };
    entries.push(("deprecated".to_string(), Json::from(true)));
    entries.push((
        "use_instead".to_string(),
        Json::string("POST /hooks/<path> with the trigger's own X-Hutch-Hook-Token"),
    ));
    Json::Object(entries)
}
