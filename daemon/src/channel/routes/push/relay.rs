//! `/v1/push/relay` extension routes: subscription registration rides S3.2
//! pairing, and the phone confirms setup after decrypting a test push. These
//! routes are not in C1 yet; they are recorded as a contract amendment
//! candidate alongside the S3.1 push routes.

use std::net::TcpStream;
use std::sync::Arc;

use crate::json::Json;
use crate::push::RelayRegisterError;

use crate::channel::problem::Problem;

use super::super::push_request::method_not_allowed;
use super::super::{respond, respond_problem, supervisor};

pub(super) fn route(
    state: &Arc<crate::channel::ChannelState>,
    request: &crate::channel::http::Request,
    stream: &mut TcpStream,
    parts: &[&str],
) -> Option<Result<(), String>> {
    if parts.len() < 4 || parts[0] != "v1" || parts[1] != "push" || parts[2] != "relay" {
        return None;
    }
    if parts.len() == 4 && parts[3] == "subscriptions" {
        return Some(match request.method.as_str() {
            "POST" => register(state, request, stream),
            _ => method_not_allowed(stream, "POST"),
        });
    }
    if parts.len() == 6 && parts[3] == "subscriptions" && parts[5] == "verified" {
        return Some(match request.method.as_str() {
            "POST" => verify(state, parts[4], stream),
            _ => method_not_allowed(stream, "POST"),
        });
    }
    None
}

fn register(
    state: &Arc<crate::channel::ChannelState>,
    request: &crate::channel::http::Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let input = match parse_register(request) {
        Ok(input) => input,
        Err(problem) => {
            respond_problem(stream, 400, problem);
            return Ok(());
        }
    };
    let push = {
        let supervisor = supervisor(state)?;
        supervisor.push()
    };
    match push.register_relay_subscription(&input.device_id, &input.public_key, &input.auth_secret)
    {
        Ok(subscription) => respond(stream, 201, &subscription.to_json()),
        Err(error) => respond_relay_error(stream, error),
    }
    Ok(())
}

fn verify(
    state: &Arc<crate::channel::ChannelState>,
    subscription_id: &str,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let push = {
        let supervisor = supervisor(state)?;
        supervisor.push()
    };
    match push.verify_relay_subscription(subscription_id) {
        Ok(Some(subscription)) => respond(stream, 200, &subscription.to_json()),
        Ok(None) => respond_problem(
            stream,
            404,
            Problem::new("relay_subscription_not_found", "no such relay subscription"),
        ),
        Err(error) => respond_relay_error(stream, error),
    }
    Ok(())
}

struct RegisterInput {
    device_id: String,
    public_key: String,
    auth_secret: String,
}

fn parse_register(request: &crate::channel::http::Request) -> Result<RegisterInput, Problem> {
    let body = request
        .json()
        .map_err(|error| Problem::new("invalid_json", error.to_string()))?;
    let object = body
        .as_object()
        .ok_or_else(|| Problem::new("invalid_body", "the body must be an object"))?;
    for (key, _) in object {
        if !matches!(
            key.as_str(),
            "device_id" | "device_public_key" | "auth_secret"
        ) {
            return Err(Problem::new(
                "unknown_field",
                format!("unknown field {key}"),
            ));
        }
    }
    let field = |name: &str| {
        body.get(name)
            .and_then(Json::as_str)
            .map(str::to_string)
            .ok_or_else(|| {
                Problem::new("invalid_relay_subscription", format!("{name} is required"))
            })
    };
    let device_id = field("device_id")?;
    let public_key = field("device_public_key")?;
    let auth_secret = field("auth_secret")?;
    Ok(RegisterInput {
        device_id,
        public_key,
        auth_secret,
    })
}

fn respond_relay_error(stream: &mut TcpStream, error: RelayRegisterError) {
    let code = error.code();
    let status = error.status();
    respond_problem(stream, status, Problem::new(code, error.to_string()));
}
