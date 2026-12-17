//! `/v1/pairing` extension routes for QR phone pairing and unpairing (S3.2).
//!
//! These routes are not in C1 yet; they sit next to the S3.1 `/v1/push`
//! routes and are recorded as a contract amendment candidate. Every route is
//! behind the loopback bearer token; the pairing session id, short code and
//! TTL stop guessing, expiry and reuse.

use std::net::TcpStream;
use std::sync::Arc;

use crate::json::Json;
use crate::push::{
    PAIRING_TTL_SECONDS, PairingError, qr_payload, qr_svg, record_device_removed, record_paired,
    record_session_created,
};

use super::super::problem::Problem;
use super::{respond, respond_problem, supervisor};

pub(super) fn route(
    state: &Arc<crate::channel::ChannelState>,
    request: &crate::channel::http::Request,
    stream: &mut TcpStream,
    parts: &[&str],
) -> Option<Result<(), String>> {
    if parts.len() < 2 || parts[0] != "v1" || parts[1] != "pairing" {
        return None;
    }
    if parts.len() == 3 && parts[2] == "sessions" {
        return Some(match request.method.as_str() {
            "POST" => create_session(state, stream),
            _ => super::push_request::method_not_allowed(stream, "POST"),
        });
    }
    if parts.len() == 3 && parts[2] == "complete" {
        return Some(match request.method.as_str() {
            "POST" => complete_pairing(state, request, stream),
            _ => super::push_request::method_not_allowed(stream, "POST"),
        });
    }
    if parts.len() == 3 && parts[2] == "devices" {
        return Some(match request.method.as_str() {
            "GET" => list_paired(state, stream),
            _ => super::push_request::method_not_allowed(stream, "GET"),
        });
    }
    if parts.len() == 4 && parts[2] == "devices" {
        let device_id = parts[3];
        return Some(match request.method.as_str() {
            "DELETE" => remove_paired(state, device_id, stream),
            _ => super::push_request::method_not_allowed(stream, "DELETE"),
        });
    }
    None
}

fn create_session(
    state: &Arc<crate::channel::ChannelState>,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let view = match state.pairing.create(PAIRING_TTL_SECONDS) {
        Ok(view) => view,
        Err(error) => return respond_pairing_error(stream, error),
    };
    if let Err(problem) = record_pairing(state, |store| {
        record_session_created(store, &view.session_id, &view.expires_at)
    }) {
        respond_problem(stream, 503, problem);
        return Ok(());
    }
    let base_url = format!("http://127.0.0.1:{}", state.port);
    let qr = qr_payload(&base_url, &view);
    let svg = qr_svg(&qr);
    respond(stream, 201, &view.to_json(&qr, svg.as_deref()));
    Ok(())
}

fn record_pairing(
    state: &Arc<crate::channel::ChannelState>,
    write: impl FnOnce(&crate::store::Store) -> Result<(), crate::store::StoreError>,
) -> Result<(), Problem> {
    let store = {
        let supervisor =
            supervisor(state).map_err(|message| Problem::new("transcript_unavailable", message))?;
        supervisor.store()
    };
    write(&store).map_err(|error| {
        Problem::new(
            "transcript_unavailable",
            format!("cannot record pairing event: {error}"),
        )
    })
}

struct PairingRequest {
    session_id: String,
    code: String,
    platform: String,
    token: String,
    public_key: String,
    device_name: String,
}

fn complete_pairing(
    state: &Arc<crate::channel::ChannelState>,
    request: &crate::channel::http::Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let parsed = match parse_complete(request) {
        Ok(parsed) => parsed,
        Err(problem) => {
            respond_problem(stream, 400, problem);
            return Ok(());
        }
    };
    if let Err(error) = state.pairing.consume(&parsed.session_id, &parsed.code) {
        return respond_pairing_error(stream, error);
    }
    let push = {
        let supervisor = supervisor(state)?;
        supervisor.push()
    };
    let view = match push.pair_device(
        &parsed.platform,
        &parsed.token,
        &parsed.public_key,
        &parsed.device_name,
    ) {
        Ok(view) => view,
        Err(error) => {
            super::push_request::respond_device_error(stream, error);
            return Ok(());
        }
    };
    let paired_at = view
        .paired_at
        .clone()
        .unwrap_or_else(crate::time::now_rfc3339);
    let device_name = view.device_name.as_deref().unwrap_or(&parsed.device_name);
    if let Err(problem) = record_pairing(state, |store| {
        record_paired(store, &view.id, &view.platform, device_name, &paired_at)
    }) {
        respond_problem(stream, 503, problem);
        return Ok(());
    }
    respond(stream, 200, &view.to_json());
    Ok(())
}

fn list_paired(
    state: &Arc<crate::channel::ChannelState>,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let push = {
        let supervisor = supervisor(state)?;
        supervisor.push()
    };
    match push.paired_devices() {
        Ok(devices) => {
            let values = devices.iter().map(|device| device.to_json()).collect();
            respond(stream, 200, &Json::Array(values));
        }
        Err(error) => super::push_request::respond_device_error(stream, error),
    }
    Ok(())
}

fn remove_paired(
    state: &Arc<crate::channel::ChannelState>,
    device_id: &str,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let push = {
        let supervisor = supervisor(state)?;
        supervisor.push()
    };
    match push.remove_device(device_id) {
        Ok(true) => {
            if let Err(problem) =
                record_pairing(state, |store| record_device_removed(store, device_id))
            {
                respond_problem(stream, 503, problem);
                return Ok(());
            }
            respond(
                stream,
                200,
                &Json::object(vec![
                    ("id", Json::string(device_id)),
                    ("removed", Json::from(true)),
                ]),
            );
        }
        Ok(false) => respond_problem(
            stream,
            404,
            Problem::new("device_not_found", "no such paired device"),
        ),
        Err(message) => respond_problem(
            stream,
            503,
            Problem::new("push_registry_unavailable", message),
        ),
    }
    Ok(())
}

fn parse_complete(request: &crate::channel::http::Request) -> Result<PairingRequest, Problem> {
    let body = request
        .json()
        .map_err(|error| Problem::new("invalid_json", error.to_string()))?;
    let object = body
        .as_object()
        .ok_or_else(|| Problem::new("invalid_body", "the body must be an object"))?;
    for (key, _) in object {
        if !matches!(
            key.as_str(),
            "session_id" | "code" | "platform" | "token" | "public_key" | "device_name"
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
            .ok_or_else(|| Problem::new("invalid_pairing", format!("{name} is required")))
    };
    Ok(PairingRequest {
        session_id: field("session_id")?,
        code: field("code")?,
        platform: field("platform")?,
        token: field("token")?,
        public_key: field("public_key")?,
        device_name: field("device_name")?,
    })
}

fn respond_pairing_error(stream: &mut TcpStream, error: PairingError) -> Result<(), String> {
    respond_problem(
        stream,
        error.status(),
        Problem::new(error.code(), error.message()),
    );
    Ok(())
}
