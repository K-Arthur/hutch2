//! Named `/v1/push` extension routes for the S3.1 Android proof:
//! device registration (`POST /v1/push/devices`), the redacted list
//! (`GET /v1/push/devices`) and the repeatable prove trigger
//! (`POST /v1/push/test`). These routes are not in C1 yet; the slice records
//! them as a contract amendment candidate.

use std::net::TcpStream;
use std::sync::Arc;

use crate::json::Json;

use super::super::problem::Problem;
use super::push_request::{
    method_not_allowed, parse_registration, parse_trigger, respond_device_error,
};
mod relay;

use super::{respond, respond_problem, supervisor};

pub(super) fn route(
    state: &Arc<crate::channel::ChannelState>,
    request: &crate::channel::http::Request,
    stream: &mut TcpStream,
    parts: &[&str],
) -> Option<Result<(), String>> {
    if parts.len() < 2 || parts[0] != "v1" || parts[1] != "push" {
        return None;
    }
    if let Some(result) = relay::route(state, request, stream, parts) {
        return Some(result);
    }
    if parts.len() == 3 && parts[2] == "devices" {
        return Some(match request.method.as_str() {
            "GET" => list_devices(state, stream),
            "POST" => register_device(state, request, stream),
            _ => method_not_allowed(stream, "GET or POST"),
        });
    }
    if parts.len() == 3 && parts[2] == "test" {
        return Some(match request.method.as_str() {
            "POST" => trigger_test(state, request, stream),
            _ => method_not_allowed(stream, "POST"),
        });
    }
    None
}

fn register_device(
    state: &Arc<crate::channel::ChannelState>,
    request: &crate::channel::http::Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let (platform, token) = match parse_registration(request) {
        Ok(value) => value,
        Err(problem) => {
            respond_problem(stream, 400, problem);
            return Ok(());
        }
    };
    let push = {
        let supervisor = supervisor(state)?;
        supervisor.push()
    };
    match push.register_device(&platform, &token) {
        Ok(view) => respond(stream, 200, &view.to_json()),
        Err(error) => respond_device_error(stream, error),
    }
    Ok(())
}

fn list_devices(
    state: &Arc<crate::channel::ChannelState>,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let push = {
        let supervisor = supervisor(state)?;
        supervisor.push()
    };
    match push.devices() {
        Ok(devices) => {
            let values = devices.iter().map(|device| device.to_json()).collect();
            respond(stream, 200, &Json::Array(values));
        }
        Err(error) => respond_device_error(stream, error),
    }
    Ok(())
}

fn trigger_test(
    state: &Arc<crate::channel::ChannelState>,
    request: &crate::channel::http::Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let (key, summary) = match parse_trigger(request) {
        Ok(value) => value,
        Err(problem) => {
            respond_problem(stream, 400, problem);
            return Ok(());
        }
    };
    if let Some(approval_id) = replay(state, &key)? {
        return respond_replay(state, &approval_id, stream);
    }
    let approval = {
        let supervisor = supervisor(state)?;
        supervisor.park_proof_approval(&summary)
    };
    match approval {
        Ok(approval) => {
            state
                .push_keys
                .lock()
                .map_err(|error| error.to_string())?
                .insert(key, approval.id.clone());
            respond(stream, 201, &approval.to_json());
            Ok(())
        }
        Err(message) => {
            respond_problem(
                stream,
                502,
                Problem::new("proof_park_failed", message).retryable(true),
            );
            Ok(())
        }
    }
}

fn replay(state: &Arc<crate::channel::ChannelState>, key: &str) -> Result<Option<String>, String> {
    Ok(state
        .push_keys
        .lock()
        .map_err(|error| error.to_string())?
        .get(key)
        .cloned())
}

fn respond_replay(
    state: &Arc<crate::channel::ChannelState>,
    approval_id: &str,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let approval = {
        let supervisor = supervisor(state)?;
        supervisor
            .approval(approval_id)
            .map_err(|error| error.to_string())?
    };
    match approval {
        Some(approval) => respond(stream, 200, &approval.to_json()),
        None => respond_problem(
            stream,
            409,
            Problem::new(
                "idempotency_key_reused",
                "this Idempotency-Key names a missing proof approval",
            ),
        ),
    }
    Ok(())
}
