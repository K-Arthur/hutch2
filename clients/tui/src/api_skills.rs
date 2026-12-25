//! Skills daemon client for the TUI. Calls happen only on explicit `/skills`
//! commands; nothing polls.

use std::time::Duration;

use serde_json::{Value, json};

use crate::channel::DaemonClient;
use crate::model::Problem;

const READ_TIMEOUT: Duration = Duration::from_secs(4);
const WRITE_TIMEOUT: Duration = Duration::from_secs(8);

fn segment(value: &str) -> String {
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

pub fn list(client: &DaemonClient) -> Result<Value, Problem> {
    client.request("GET", "/v1/skills", None, READ_TIMEOUT)
}

pub fn get(client: &DaemonClient, id: &str) -> Result<Value, Problem> {
    client.request(
        "GET",
        &format!("/v1/skills/{}", segment(id)),
        None,
        READ_TIMEOUT,
    )
}

pub fn reload(client: &DaemonClient) -> Result<Value, Problem> {
    client.request("POST", "/v1/skills/reload", Some(&json!({})), WRITE_TIMEOUT)
}

pub fn set_enabled(client: &DaemonClient, id: &str, enabled: bool) -> Result<Value, Problem> {
    let action = if enabled { "enable" } else { "disable" };
    client.request(
        "POST",
        &format!("/v1/skills/{}/{action}", segment(id)),
        Some(&json!({})),
        WRITE_TIMEOUT,
    )
}

pub fn activate(client: &DaemonClient, id: &str) -> Result<Value, Problem> {
    client.request(
        "POST",
        &format!("/v1/skills/{}/activate", segment(id)),
        Some(&json!({})),
        WRITE_TIMEOUT,
    )
}

pub fn read_reference(client: &DaemonClient, id: &str, path: &str) -> Result<Value, Problem> {
    client.request(
        "POST",
        &format!("/v1/skills/{}/read", segment(id)),
        Some(&json!({ "path": path })),
        WRITE_TIMEOUT,
    )
}
