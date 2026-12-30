//! `/v1/media/providers*`, `/v1/media/selection` and `/v1/media/generation*`
//! routes kept in a separate module so the media route file stays small.

use std::net::TcpStream;
use std::sync::Arc;

use crate::json::Json;

use super::media::{finish, parse_body, problem, report, respond};
use super::{ChannelState, http};

pub(super) fn route(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    rest: &[&str],
) -> Option<Result<(), String>> {
    provider_route(state, request, stream, rest)
        .or_else(|| generation_route(state, request, stream, rest))
}

fn provider_route(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    rest: &[&str],
) -> Option<Result<(), String>> {
    let method = request.method.as_str();
    match (method, rest) {
        ("GET", ["providers"]) => Some(providers_list(state, request, stream)),
        ("GET", ["providers", id]) => {
            Some(finish(stream, 200, state.media.media_provider_detail(id)))
        }
        ("POST", ["providers", id, "key"]) => Some(provider_body(request, stream, |body| {
            state.media.store_media_provider_key(id, body)
        })),
        ("GET", ["providers", id, "accounts"]) => Some(finish(
            stream,
            200,
            state.media.media_provider_detail(id).map(|detail| {
                detail
                    .get("accounts")
                    .cloned()
                    .unwrap_or_else(|| Json::Array(Vec::new()))
            }),
        )),
        ("POST", ["providers", id, "check"]) => Some(provider_check(state, request, stream, id)),
        ("PUT", ["providers", id, "endpoint"]) | ("POST", ["providers", id, "endpoint"]) => {
            Some(provider_body(request, stream, |body| {
                state.media.set_media_provider_endpoint(id, body)
            }))
        }
        ("POST", ["providers", id, "accounts", "select"]) => {
            Some(provider_body(request, stream, |body| {
                state.media.select_media_account(id, body)
            }))
        }
        ("DELETE", ["providers", id, "accounts", account_id]) => Some(finish(
            stream,
            200,
            state.media.remove_media_account(id, account_id),
        )),
        ("POST", ["selection"]) | ("PUT", ["selection"]) => {
            Some(provider_body(request, stream, |body| {
                state.media.save_media_selection(body)
            }))
        }
        _ => None,
    }
}

fn providers_list(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let query = match crate::media::providers::MediaQuery::parse(
        request.query_value("category"),
        request.query_value("capability"),
        request
            .query_value("search")
            .or_else(|| request.query_value("q")),
    ) {
        Ok(query) => query,
        Err(error) => {
            problem(stream, 400, "invalid_query", error);
            return Ok(());
        }
    };
    finish(stream, 200, state.media.media_providers_list(&query))
}

fn provider_check(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    id: &str,
) -> Result<(), String> {
    let body = match parse_body(request, true) {
        Ok(body) => body,
        Err(error) => return report(stream, error),
    };
    finish(stream, 200, state.media.check_media_provider(id, &body))
}

fn provider_body(
    request: &http::Request,
    stream: &mut TcpStream,
    call: impl FnOnce(&Json) -> Result<Json, crate::media::RouteError>,
) -> Result<(), String> {
    let body = match parse_body(request, false) {
        Ok(body) => body,
        Err(error) => return report(stream, error),
    };
    finish(stream, 200, call(&body))
}

fn generation_route(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    rest: &[&str],
) -> Option<Result<(), String>> {
    let method = request.method.as_str();
    match (method, rest) {
        ("POST", ["generation"]) | ("POST", ["generate"]) => {
            Some(generation_submit(state, request, stream))
        }
        ("GET", ["generation", "jobs"]) => {
            Some(respond(stream, 200, state.media.generation_jobs()))
        }
        ("GET", ["generation", "jobs", job_id]) => {
            Some(finish(stream, 200, state.media.generation_snapshot(job_id)))
        }
        ("POST", ["generation", "jobs", job_id, "cancel"]) => {
            Some(finish(stream, 202, state.media.cancel_generation(job_id)))
        }
        _ => None,
    }
}

fn generation_submit(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let body = match parse_body(request, false) {
        Ok(body) => body,
        Err(error) => return report(stream, error),
    };
    let key = request.header("idempotency-key").map(str::to_string);
    finish(stream, 202, state.media.submit_generation(&body, key))
}
