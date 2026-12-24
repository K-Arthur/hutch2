//! `/v1/voice/*` calls for the TUI. Nothing here runs unless the user starts
//! voice mode or sends a voice control, preserving the idle event loop.

use std::net::TcpStream;
use std::time::Duration;

use serde_json::{Value, json};

use crate::channel::DaemonClient;
use crate::model::Problem;

const START_TIMEOUT: Duration = Duration::from_secs(35);
const CONTROL_TIMEOUT: Duration = Duration::from_secs(10);
const STREAM_TIMEOUT: Duration = Duration::from_secs(2);

fn encode_segment(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn session_path(session_id: &str, suffix: &str) -> String {
    format!("/v1/voice/sessions/{}{suffix}", encode_segment(session_id))
}

pub fn start_session(client: &DaemonClient, session_mode: &str) -> Result<Value, Problem> {
    let body = json!({
        "mode": "local",
        "session_mode": session_mode,
        "bot_id": "default",
    });
    client.post("/v1/voice/sessions", Some(&body), START_TIMEOUT)
}

pub fn stop_session(client: &DaemonClient, session_id: &str) -> Result<Value, Problem> {
    client.request(
        "DELETE",
        &session_path(session_id, ""),
        None,
        CONTROL_TIMEOUT,
    )
}

pub fn talk(client: &DaemonClient, session_id: &str, held: bool) -> Result<Value, Problem> {
    client.post(
        &session_path(session_id, "/talk"),
        Some(&json!({ "held": held })),
        CONTROL_TIMEOUT,
    )
}

pub fn mute(client: &DaemonClient, session_id: &str, muted: bool) -> Result<Value, Problem> {
    client.post(
        &session_path(session_id, "/mute"),
        Some(&json!({ "muted": muted })),
        CONTROL_TIMEOUT,
    )
}

pub fn set_mode(client: &DaemonClient, session_id: &str, mode: &str) -> Result<Value, Problem> {
    client.post(
        &session_path(session_id, "/mode"),
        Some(&json!({ "mode": mode })),
        CONTROL_TIMEOUT,
    )
}

pub fn interrupt(client: &DaemonClient, session_id: &str) -> Result<Value, Problem> {
    client.post(
        &session_path(session_id, "/interrupt"),
        Some(&json!({})),
        CONTROL_TIMEOUT,
    )
}

pub fn open_session_stream(
    client: &DaemonClient,
    session_id: &str,
    after: u64,
) -> Result<TcpStream, Problem> {
    let path = format!("{}?after={after}", session_path(session_id, "/events"));
    client.connect_stream(&path, STREAM_TIMEOUT)
}
