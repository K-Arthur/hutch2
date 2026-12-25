//! Routes for Creator Mode Upgrade B: preflight, style profiles, ingest,
//! EditPlan playbook/gate, NLE export, and delivery-check QC.

use std::net::TcpStream;
use std::sync::Arc;

use crate::json::Json;
use crate::media::RouteError;

use super::ChannelState;
use super::http;
use super::media::{finish, parse_body, respond};

pub(super) fn route_extended(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    rest: &[&str],
) -> Option<Result<(), String>> {
    let method = request.method.as_str();
    match (method, rest) {
        ("GET", ["preflight"]) => {
            Some(finish(stream, 200, state.media.video_tool_preflight(false)))
        }
        ("POST", ["preflight"]) => {
            let body = match parse_body(request, true) {
                Ok(body) => body,
                Err(error) => return Some(finish(stream, error.0, Err(error))),
            };
            let refresh = body.get("refresh").and_then(Json::as_bool).unwrap_or(false);
            Some(finish(
                stream,
                200,
                state.media.video_tool_preflight(refresh),
            ))
        }
        ("POST", ["ingest", "normalize-vfr"]) => {
            let body = parse_or_ret!(request, stream, false);
            Some(finish(stream, 200, state.media.normalize_vfr(&body)))
        }
        ("POST", ["ingest", "sync-multicam"]) => {
            let body = parse_or_ret!(request, stream, false);
            Some(finish(stream, 200, state.media.sync_multicam(&body)))
        }
        ("POST", ["ingest", "match-script"]) => {
            let body = parse_or_ret!(request, stream, false);
            Some(finish(stream, 200, state.media.match_script(&body)))
        }
        ("POST", ["projects", id, "export-nle"]) => {
            let body = parse_or_ret!(request, stream, true);
            Some(finish(stream, 200, state.media.export_nle(id, &body)))
        }
        ("POST", ["delivery-check"]) => {
            let body = parse_or_ret!(request, stream, false);
            Some(finish(stream, 200, state.media.delivery_check(&body)))
        }
        ("GET", ["qc", id]) => Some(finish(stream, 200, state.media.qc_get(id))),
        ("POST", ["qc", id, "resolve"]) => {
            let body = parse_or_ret!(request, stream, false);
            Some(finish(stream, 200, state.media.qc_resolve(id, &body)))
        }
        _ => route_style(state, request, stream, rest)
            .or_else(|| route_edit_plan(state, request, stream, rest)),
    }
}

pub(super) fn route_style(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    rest: &[&str],
) -> Option<Result<(), String>> {
    match (request.method.as_str(), rest) {
        ("GET", ["style-profiles"]) => Some(finish(stream, 200, state.media.style_profile_list())),
        ("POST", ["style-profiles"]) => {
            let body = match parse_body(request, false) {
                Ok(b) => b,
                Err(e) => return Some(finish(stream, e.0, Err(e))),
            };
            Some(finish(stream, 201, state.media.style_profile_save(&body)))
        }
        ("POST", ["style-profiles", "analyze"]) => {
            let body = match parse_body(request, false) {
                Ok(b) => b,
                Err(e) => return Some(finish(stream, e.0, Err(e))),
            };
            Some(finish(stream, 200, state.media.style_analyze(&body)))
        }
        ("GET", ["style-profiles", id]) => {
            Some(finish(stream, 200, state.media.style_profile_get(id)))
        }
        ("PUT", ["style-profiles", id]) => {
            let mut body = match parse_body(request, false) {
                Ok(b) => b,
                Err(e) => return Some(finish(stream, e.0, Err(e))),
            };
            crate::media::util::set(&mut body, "profile_id", Json::string(*id));
            Some(finish(stream, 200, state.media.style_profile_save(&body)))
        }
        ("DELETE", ["style-profiles", id]) => {
            Some(finish(stream, 200, state.media.style_profile_delete(id)))
        }
        ("POST", ["style-profiles", id, "confirm"]) => {
            Some(finish(stream, 200, state.media.style_profile_confirm(id)))
        }
        _ => None,
    }
}

pub(super) fn route_edit_plan(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    rest: &[&str],
) -> Option<Result<(), String>> {
    match (request.method.as_str(), rest) {
        ("GET", ["edit-plans"]) => Some(finish(stream, 200, state.media.edit_plan_list(None))),
        ("POST", ["edit-plans"]) => {
            let body = match parse_body(request, false) {
                Ok(b) => b,
                Err(e) => return Some(finish(stream, e.0, Err(e))),
            };
            Some(finish(stream, 201, state.media.edit_plan_create(&body)))
        }
        ("GET", ["edit-plans", id]) => Some(finish(stream, 200, state.media.edit_plan_get(id))),
        ("POST", ["edit-plans", id, "approve"]) => {
            let body = match parse_body(request, true) {
                Ok(b) => b,
                Err(e) => return Some(finish(stream, e.0, Err(e))),
            };
            Some(finish(
                stream,
                200,
                state.media.edit_plan_approve(id, &body),
            ))
        }
        ("POST", ["edit-plans", id, "revise"]) => {
            let body = match parse_body(request, false) {
                Ok(b) => b,
                Err(e) => return Some(finish(stream, e.0, Err(e))),
            };
            Some(finish(stream, 200, state.media.edit_plan_revise(id, &body)))
        }
        ("POST", ["edit-plans", id, "cut-and-render"]) => {
            let body = match parse_body(request, true) {
                Ok(b) => b,
                Err(e) => return Some(finish(stream, e.0, Err(e))),
            };
            let result: Result<Json, RouteError> = state.media.cut_and_render(id, &body);
            Some(match result {
                Ok(value) => respond(stream, 202, value),
                Err(err) => finish(stream, err.0, Err(err)),
            })
        }
        _ => None,
    }
}

macro_rules! parse_or_ret {
    ($request:expr, $stream:expr, $allow_empty:expr) => {
        match parse_body($request, $allow_empty) {
            Ok(b) => b,
            Err(e) => return Some(finish($stream, e.0, Err(e))),
        }
    };
}
use parse_or_ret;
