//! `/v1/voice/*` extension routes (bearer-gated by the channel server) and the
//! bridge that starts/cancels normal Hutch runs for final voice transcripts.

use std::io::{self, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::sync::mpsc::RecvTimeoutError;
use std::time::Duration;

use crate::json::Json;
use crate::voice::devices::DeviceSelection;
use crate::voice::events::{EventLog, EventSubscription, VoiceEvent};
use crate::voice::{RouteError, StartVoiceRequest};

use super::problem::Problem;
use super::{ChannelState, http, routes};

pub(super) fn route(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    parts: &[&str],
) -> Option<Result<(), String>> {
    if parts.len() < 2 || parts[0] != "v1" || parts[1] != "voice" {
        return None;
    }
    Some(dispatch(state, request, stream, &parts[2..]))
}

fn dispatch(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    rest: &[&str],
) -> Result<(), String> {
    match (request.method.as_str(), rest) {
        ("GET", ["status"]) => {
            respond(stream, 200, state.voice.status());
            Ok(())
        }
        ("GET", ["models"]) => {
            respond(stream, 200, state.voice.models_json());
            Ok(())
        }
        ("GET", ["events"]) => global_events(state, request, stream),
        ("POST", ["models", id, "install"]) => install_model(state, request, stream, id),
        ("DELETE", ["models", id]) => delete_model(state, stream, id),
        ("GET", ["devices"]) => respond_result(stream, state.voice.list_devices()),
        ("POST", ["devices"]) => select_devices(state, request, stream),
        ("POST", ["sessions"]) => start_session(state, request, stream),
        ("GET", ["sessions", id]) => respond_result(stream, state.voice.snapshot(id)),
        ("DELETE", ["sessions", id]) => stop_session(state, stream, id),
        ("GET", ["sessions", id, "events"]) => session_events(state, request, stream, id),
        ("POST", ["sessions", id, "interrupt"]) => {
            respond_status(stream, 202, state.voice.interrupt(id))
        }
        ("POST", ["sessions", id, "mute"]) => mutate_session(state, request, stream, id, "mute"),
        ("POST", ["sessions", id, "mode"]) => mutate_session(state, request, stream, id, "mode"),
        ("POST", ["sessions", id, "talk"]) => mutate_session(state, request, stream, id, "talk"),
        (_, _) => method_or_not_found(stream, request, rest),
    }
}

fn method_or_not_found(
    stream: &mut TcpStream,
    request: &http::Request,
    rest: &[&str],
) -> Result<(), String> {
    let known = matches!(
        rest,
        ["status"]
            | ["models"]
            | ["events"]
            | ["devices"]
            | ["sessions"]
            | ["sessions", _]
            | ["sessions", _, "events"]
            | ["sessions", _, "interrupt"]
            | ["sessions", _, "mute"]
            | ["sessions", _, "mode"]
            | ["sessions", _, "talk"]
            | ["models", _, "install"]
    );
    let code = if known {
        "method_not_allowed"
    } else {
        "not_found"
    };
    let status = if known { 405 } else { 404 };
    routes::respond_problem(
        stream,
        status,
        Problem::new(
            code,
            format!("no voice route for {} {}", request.method, request.path),
        ),
    );
    Ok(())
}

fn parse_body(request: &http::Request) -> Result<Json, RouteError> {
    if request.body.is_empty() {
        return Ok(Json::Object(Vec::new()));
    }
    request
        .json()
        .map_err(|error| (400, "invalid_json".to_string(), error.to_string()))
}

fn body_entries(body: &Json) -> Result<&[(String, Json)], RouteError> {
    match body {
        Json::Object(entries) => Ok(entries),
        _ => Err((
            400,
            "invalid_json".to_string(),
            "request body must be a JSON object".to_string(),
        )),
    }
}

fn optional_string(body: &Json, key: &str) -> Result<Option<String>, RouteError> {
    match body.get(key) {
        None | Some(Json::Null) => Ok(None),
        Some(Json::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err((
            400,
            "invalid_field".to_string(),
            format!("{key} must be a string"),
        )),
    }
}

fn optional_bool(body: &Json, key: &str, default: bool) -> Result<bool, RouteError> {
    match body.get(key) {
        None | Some(Json::Null) => Ok(default),
        Some(Json::Bool(value)) => Ok(*value),
        Some(_) => Err((
            400,
            "invalid_field".to_string(),
            format!("{key} must be a boolean"),
        )),
    }
}

fn install_model(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    id: &str,
) -> Result<(), String> {
    let body = match parse_body(request) {
        Ok(body) => body,
        Err(error) => return respond_status(stream, 202, Err(error)).map(|_| ()),
    };
    let source = match optional_string(&body, "source") {
        Ok(value) => value.map(std::path::PathBuf::from),
        Err(error) => return respond_status(stream, 202, Err(error)).map(|_| ()),
    };
    match state.voice.start_install(id, source) {
        Ok((status, job)) => {
            respond(stream, status, job);
            Ok(())
        }
        Err(error) => respond_status(stream, 202, Err(error)).map(|_| ()),
    }
}

fn delete_model(state: &Arc<ChannelState>, stream: &mut TcpStream, id: &str) -> Result<(), String> {
    match state.voice.delete_model(id) {
        Ok(()) => {
            if http::respond(stream, 204, "application/json", b"").is_err() {
                return Ok(());
            }
            Ok(())
        }
        Err(error) => {
            routes::respond_problem(stream, error.0, Problem::new(error.1, error.2));
            Ok(())
        }
    }
}

fn select_devices(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let body = match parse_body(request) {
        Ok(body) => body,
        Err(error) => return respond_status(stream, 200, Err(error)).map(|_| ()),
    };
    let selection = match DeviceSelection::parse(&body) {
        Ok(selection) => selection,
        Err(message) => {
            routes::respond_problem(
                stream,
                400,
                Problem::new("invalid_device_selection", message),
            );
            return Ok(());
        }
    };
    respond_result(stream, state.voice.select_devices(selection))
}

fn start_session(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let request_voice = match parse_start_request(request) {
        Ok(parsed) => parsed,
        Err(error) => {
            routes::respond_problem(stream, error.0, Problem::new(error.1, error.2));
            return Ok(());
        }
    };
    let (voice_request, key) = request_voice;
    respond_status(stream, 201, state.voice.start_session(voice_request, key))
}

fn parse_start_request(
    request: &http::Request,
) -> Result<(StartVoiceRequest, Option<String>), RouteError> {
    let body = parse_body(request)?;
    body_entries(&body)?;
    let header_key = request
        .header("idempotency-key")
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    let body_key = optional_string(&body, "idempotency_key")?;
    let request = StartVoiceRequest {
        mode: optional_string(&body, "mode")?.unwrap_or_else(|| "local".to_string()),
        session_mode: optional_string(&body, "session_mode")?,
        bot_id: optional_string(&body, "bot_id")?.unwrap_or_else(|| "default".to_string()),
        private: optional_bool(&body, "private", false)?,
        voice: optional_string(&body, "voice")?,
        asr_model: optional_string(&body, "asr_model")?,
        tts_model: optional_string(&body, "tts_model")?,
        device_in: optional_string(&body, "device_in")?,
        device_out: optional_string(&body, "device_out")?,
        provider: optional_string(&body, "provider")?,
        model: optional_string(&body, "model")?,
        barge_in: optional_bool(&body, "barge_in", true)?,
    };
    Ok((request, header_key.or(body_key)))
}

fn stop_session(state: &Arc<ChannelState>, stream: &mut TcpStream, id: &str) -> Result<(), String> {
    respond_status(stream, 202, state.voice.stop_session(id))
}

fn mutate_session(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    id: &str,
    action: &str,
) -> Result<(), String> {
    let body = match parse_body(request) {
        Ok(body) => body,
        Err(error) => return respond_status(stream, 200, Err(error)).map(|_| ()),
    };
    let result = match action {
        "mute" => match optional_bool(&body, "muted", false) {
            Ok(muted) => state.voice.set_muted(id, muted),
            Err(error) => Err(error),
        },
        "mode" => match optional_string(&body, "mode") {
            Ok(Some(mode)) => state.voice.set_mode(id, &mode),
            Ok(None) => Err((
                400,
                "invalid_field".to_string(),
                "mode is required".to_string(),
            )),
            Err(error) => Err(error),
        },
        "talk" => match optional_bool(&body, "held", false) {
            Ok(held) => state.voice.push_to_talk(id, held),
            Err(error) => Err(error),
        },
        _ => Err((404, "not_found".to_string(), "no voice action".to_string())),
    };
    respond_result(stream, result)
}

fn session_events(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    id: &str,
) -> Result<(), String> {
    let log = match state.voice.session_events(id) {
        Ok(log) => log,
        Err(error) => {
            routes::respond_problem(stream, error.0, Problem::new(error.1, error.2));
            return Ok(());
        }
    };
    let after = event_cursor(request);
    stream_log(stream, &log, after)
}

fn global_events(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let log = state.voice.global_events();
    let after = event_cursor(request);
    stream_log(stream, &log, after)
}

fn event_cursor(request: &http::Request) -> u64 {
    request
        .query_value("after")
        .or_else(|| request.header("last-event-id"))
        .and_then(|value| value.trim().parse().ok())
        .unwrap_or(0)
}

fn stream_log(stream: &mut TcpStream, log: &Arc<EventLog>, after: u64) -> Result<(), String> {
    let (replay, subscription) = log.subscribe(after);
    if super::sse::write_headers(stream).is_err() {
        return Ok(());
    }
    for event in &replay {
        if write_event(stream, event).is_err() {
            return Ok(());
        }
    }
    drain_events(stream, subscription);
    Ok(())
}

fn drain_events(stream: &mut TcpStream, subscription: EventSubscription) {
    loop {
        match subscription.recv_timeout(Duration::from_secs(15)) {
            Ok(event) => {
                if write_event(stream, &event).is_err() {
                    return;
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                if super::sse::keep_alive(stream).is_err() {
                    return;
                }
            }
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

fn write_event(stream: &mut TcpStream, event: &VoiceEvent) -> io::Result<()> {
    write!(
        stream,
        "id: {}\nevent: {}\ndata: {}\n\n",
        event.seq, event.name, event.payload
    )?;
    stream.flush()
}

mod http_util;
mod runs;
pub(crate) use runs::{ChannelVoiceRuns, extract_run_failure};

use http_util::{respond, respond_result, respond_status};
