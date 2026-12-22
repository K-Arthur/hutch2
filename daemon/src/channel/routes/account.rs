//! `/v1/account` extension routes: link the desktop to a web account, refresh
//! entitlement, and push/pull the encrypted sync bundle. These routes are not
//! in C1 yet; they are recorded as contract-amendment candidates.

use std::net::TcpStream;
use std::sync::Arc;

use crate::account::AccountError;
use crate::json::Json;
use crate::push::PushService;

use super::super::problem::Problem;
use super::super::{ChannelState, http};
use super::{respond, respond_problem, supervisor};

pub fn route(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    parts: &[&str],
) -> Option<Result<(), String>> {
    if parts.len() < 2 || parts[0] != "v1" || parts[1] != "account" {
        return None;
    }
    Some(handle(state, request, stream, parts))
}

fn handle(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    parts: &[&str],
) -> Result<(), String> {
    if parts.len() == 2 {
        return collection(state, request, stream);
    }
    if parts.len() == 3 && parts[2] == "refresh" && request.method == "POST" {
        let push = push(state)?;
        return match push.refresh_account() {
            Ok(view) => respond_ok(stream, &view),
            Err(message) => {
                respond_problem(stream, 503, Problem::new("relay_unavailable", message));
                Ok(())
            }
        };
    }
    if parts.len() == 3 && parts[2] == "sync" && request.method == "POST" {
        respond_problem(
            stream,
            404,
            Problem::new("not_found", "use /sync/push or /sync/pull"),
        );
        return Ok(());
    }
    if parts.len() == 4 && parts[2] == "sync" && request.method == "POST" {
        let push = push(state)?;
        let outcome = match parts[3] {
            "push" => push.account().sync_push(),
            "pull" => push.account().sync_pull(),
            _ => {
                respond_problem(
                    stream,
                    404,
                    Problem::new("not_found", "unknown sync action"),
                );
                return Ok(());
            }
        };
        return respond_account(stream, outcome);
    }
    respond_problem(
        stream,
        405,
        Problem::new("method_not_allowed", "method not allowed"),
    );
    Ok(())
}

fn collection(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let push = push(state)?;
    match request.method.as_str() {
        "GET" => read_view(&push, stream),
        "PUT" | "POST" => link_account(&push, request, stream),
        "DELETE" => {
            let account = push.account();
            match account.clear() {
                Ok(()) => {
                    let _ = push.clear_relay_subscriptions();
                    respond(
                        stream,
                        200,
                        &Json::object(vec![("unlinked", Json::Bool(true))]),
                    );
                    Ok(())
                }
                Err(error) => respond_account_error(stream, &error),
            }
        }
        _ => {
            respond_problem(
                stream,
                405,
                Problem::new("method_not_allowed", "method not allowed"),
            );
            Ok(())
        }
    }
}

fn read_view(push: &PushService, stream: &mut TcpStream) -> Result<(), String> {
    let view = push.account_view();
    if view.get("linked").and_then(Json::as_bool) != Some(true) {
        return respond_ok(stream, &view);
    }
    match push.refresh_account() {
        Ok(refreshed) => respond_ok(stream, &refreshed),
        Err(message) => {
            let with_error = match view {
                Json::Object(mut entries) => {
                    entries.push(("stale".to_string(), Json::Bool(true)));
                    entries.push(("refresh_error".to_string(), Json::string(message)));
                    Json::Object(entries)
                }
                other => other,
            };
            respond_ok(stream, &with_error)
        }
    }
}

fn link_account(
    push: &PushService,
    request: &http::Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let body = match request.json() {
        Ok(value) => value,
        Err(error) => {
            respond_problem(stream, 400, Problem::new("invalid_json", error.to_string()));
            return Ok(());
        }
    };
    let field = |name: &str| body.get(name).and_then(Json::as_str).unwrap_or("");
    let base_url = field("base_url");
    let account_id = field("account_id");
    let account_token = field("account_token");
    let device_id = body.get("device_id").and_then(Json::as_str);
    let sync_key = body.get("sync_key").and_then(Json::as_str);
    let account = push.account();
    match account.link_account(base_url, account_id, account_token, device_id, sync_key) {
        Ok(view) => {
            let active = account
                .cached()
                .ok()
                .flatten()
                .is_some_and(|entitlement| entitlement.relay_enabled);
            if !active {
                let _ = push.clear_relay_subscriptions();
            }
            let mut out = view;
            if let Ok(Some(link)) = account.current_link()
                && let Json::Object(entries) = &mut out
            {
                entries.push(("sync_key".to_string(), Json::string(link.sync_key)));
            }
            respond(stream, 200, &out);
            Ok(())
        }
        Err(error) => respond_account_error(stream, &error),
    }
}

fn respond_account(
    stream: &mut TcpStream,
    outcome: Result<Json, AccountError>,
) -> Result<(), String> {
    match outcome {
        Ok(value) => respond_ok(stream, &value),
        Err(error) => respond_account_error(stream, &error),
    }
}

fn respond_account_error(stream: &mut TcpStream, error: &AccountError) -> Result<(), String> {
    let (code, status) = PushService::account_error_code(error);
    respond_problem(stream, status, Problem::new(code, error.to_string()));
    Ok(())
}

fn respond_ok(stream: &mut TcpStream, value: &Json) -> Result<(), String> {
    respond(stream, 200, value);
    Ok(())
}

fn push(state: &Arc<ChannelState>) -> Result<Arc<PushService>, String> {
    let supervisor = supervisor(state)?;
    Ok(supervisor.push())
}
