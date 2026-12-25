//! `/v1/studio/plans*` plan, item lifecycle, variant and action handlers.

use std::net::TcpStream;
use std::sync::Arc;

use super::{finish, parse_body, problem, report};
use crate::channel::{ChannelState, http};

pub(super) fn route(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    rest: &[&str],
) -> Result<(), String> {
    match (request.method.as_str(), rest) {
        ("GET", ["plans"]) => {
            let _guard = state.studio.lock_ops();
            let result = state.studio.list_plans();
            drop(_guard);
            finish(stream, 200, result)
        }
        ("POST", ["plans"]) => plans_create(state, request, stream),
        ("GET", ["plans", id]) => get_plan(state, stream, id),
        ("PATCH" | "PUT", ["plans", id]) => update_plan(state, request, stream, id),
        ("DELETE", ["plans", id]) => delete_plan(state, stream, id),
        ("POST", ["plans", plan, "items"]) => add_item(state, request, stream, plan),
        ("POST", ["plans", plan, "variants", "derive"]) => derive(state, request, stream, plan),
        ("GET", ["plans", plan, "items", item]) => get_item(state, stream, plan, item),
        ("GET", ["plans", plan, "items", item, "preflight"]) => {
            let _guard = state.studio.lock_ops();
            let result = state.studio.preflight_item(plan, item);
            drop(_guard);
            finish(stream, 200, result)
        }
        ("PATCH" | "PUT", ["plans", plan, "items", item]) => {
            update_item(state, request, stream, plan, item)
        }
        ("DELETE", ["plans", plan, "items", item]) => delete_item(state, stream, plan, item),
        ("POST", ["plans", plan, "items", item, action]) => {
            item_action(state, request, stream, plan, item, action)
        }
        _ => {
            if known_path(rest) {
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
                    format!("no studio route for {}", request.path),
                )
            }
        }
    }
}

fn known_path(rest: &[&str]) -> bool {
    matches!(
        rest,
        ["plans"]
            | ["plans", _]
            | ["plans", _, "items"]
            | ["plans", _, "items", _]
            | ["plans", _, "items", _, _]
            | ["plans", _, "variants", "derive"]
    )
}

fn plans_create(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let body = match parse_body(request, false) {
        Ok(body) => body,
        Err(error) => return report(stream, error),
    };
    let _guard = state.studio.lock_ops();
    let result = state.studio.create_plan(&body);
    drop(_guard);
    finish(stream, 201, result)
}

fn get_plan(state: &Arc<ChannelState>, stream: &mut TcpStream, id: &str) -> Result<(), String> {
    let _guard = state.studio.lock_ops();
    let result = state.studio.get_plan(id);
    drop(_guard);
    finish(stream, 200, result)
}

fn update_plan(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    id: &str,
) -> Result<(), String> {
    let body = match parse_body(request, false) {
        Ok(body) => body,
        Err(error) => return report(stream, error),
    };
    let _guard = state.studio.lock_ops();
    let result = state.studio.update_plan(id, &body);
    drop(_guard);
    finish(stream, 200, result)
}

fn delete_plan(state: &Arc<ChannelState>, stream: &mut TcpStream, id: &str) -> Result<(), String> {
    let _guard = state.studio.lock_ops();
    let result = state.studio.delete_plan(id);
    drop(_guard);
    finish(stream, 200, result)
}

fn add_item(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    plan: &str,
) -> Result<(), String> {
    let body = match parse_body(request, false) {
        Ok(body) => body,
        Err(error) => return report(stream, error),
    };
    let _guard = state.studio.lock_ops();
    let result = state.studio.add_item(plan, &body);
    drop(_guard);
    finish(stream, 201, result)
}

fn derive(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    plan: &str,
) -> Result<(), String> {
    let body = match parse_body(request, false) {
        Ok(body) => body,
        Err(error) => return report(stream, error),
    };
    let _guard = state.studio.lock_ops();
    let result = state.studio.derive_variants(plan, &body);
    drop(_guard);
    finish(stream, 201, result)
}

fn get_item(
    state: &Arc<ChannelState>,
    stream: &mut TcpStream,
    plan: &str,
    item: &str,
) -> Result<(), String> {
    let _guard = state.studio.lock_ops();
    let result = state.studio.get_item(plan, item);
    drop(_guard);
    finish(stream, 200, result)
}

fn update_item(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    plan: &str,
    item: &str,
) -> Result<(), String> {
    let body = match parse_body(request, false) {
        Ok(body) => body,
        Err(error) => return report(stream, error),
    };
    let _guard = state.studio.lock_ops();
    let result = state.studio.update_item(plan, item, &body);
    drop(_guard);
    finish(stream, 200, result)
}

fn delete_item(
    state: &Arc<ChannelState>,
    stream: &mut TcpStream,
    plan: &str,
    item: &str,
) -> Result<(), String> {
    let _guard = state.studio.lock_ops();
    let result = state.studio.delete_item(plan, item);
    drop(_guard);
    finish(stream, 200, result)
}

fn item_action(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    plan: &str,
    item: &str,
    action: &str,
) -> Result<(), String> {
    let body = match parse_body(request, true) {
        Ok(body) => body,
        Err(error) => return report(stream, error),
    };
    let known = matches!(
        action,
        "validate"
            | "draft"
            | "submit"
            | "schedule"
            | "approve"
            | "reschedule"
            | "publish"
            | "export"
    );
    if !known {
        return problem(
            stream,
            404,
            "not_found",
            format!("unknown item action {action}"),
        );
    }
    let _guard = state.studio.lock_ops();
    let result = match action {
        "validate" => state.studio.validate_item(plan, item),
        "draft" => state.studio.mark_draft(plan, item),
        "submit" => state.studio.submit_item(plan, item),
        "schedule" => state.studio.schedule_item(plan, item, &body),
        "approve" => state.studio.approve_item(plan, item, &body),
        "reschedule" => state.studio.reschedule_item(plan, item, &body),
        "publish" => state.studio.publish_item(plan, item, &body),
        _ => state.studio.export_item(plan, item),
    };
    drop(_guard);
    finish(stream, 200, result)
}
