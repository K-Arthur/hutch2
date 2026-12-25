//! Creator Studio daemon client for the TUI. Only invoked when the user
//! opens the Creator Studio screen or runs a Creator slash command (0 req/s
//! idle polling).

use std::net::TcpStream;
use std::time::Duration;

use serde_json::{Value, json};

use crate::channel::DaemonClient;
use crate::model::Problem;

const READ_TIMEOUT: Duration = Duration::from_secs(4);
const WRITE_TIMEOUT: Duration = Duration::from_secs(8);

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

pub fn fetch_jobs(client: &DaemonClient) -> Result<Value, Problem> {
    client.request("GET", "/v1/media/jobs", None, READ_TIMEOUT)
}

pub fn fetch_projects(client: &DaemonClient) -> Result<Value, Problem> {
    client.request("GET", "/v1/media/projects", None, READ_TIMEOUT)
}

pub fn cancel_job(client: &DaemonClient, job_id: &str) -> Result<Value, Problem> {
    let path = format!("/v1/media/jobs/{}/cancel", encode_segment(job_id));
    client.request("POST", &path, Some(&json!({})), WRITE_TIMEOUT)
}

pub fn open_media_stream(
    client: &DaemonClient,
    after: u64,
    timeout: Duration,
) -> Result<TcpStream, Problem> {
    client.connect_stream(&format!("/v1/media/events?after={after}"), timeout)
}

pub fn fetch_studio_overview(client: &DaemonClient) -> Result<Value, Problem> {
    client.request("GET", "/v1/studio/overview", None, READ_TIMEOUT)
}

/// One state-machine action on a post (`submit`, `schedule`, `approve`, ...).
pub fn item_action(
    client: &DaemonClient,
    plan_id: &str,
    item_id: &str,
    action: &str,
    body: &Value,
) -> Result<Value, Problem> {
    let path = format!(
        "/v1/studio/plans/{}/items/{}/{}",
        encode_segment(plan_id),
        encode_segment(item_id),
        encode_segment(action)
    );
    client.request("POST", &path, Some(body), WRITE_TIMEOUT)
}

pub fn preflight(client: &DaemonClient, plan_id: &str, item_id: &str) -> Result<Value, Problem> {
    let path = format!(
        "/v1/studio/plans/{}/items/{}/preflight",
        encode_segment(plan_id),
        encode_segment(item_id)
    );
    client.request("GET", &path, None, READ_TIMEOUT)
}

pub fn delete_item(client: &DaemonClient, plan_id: &str, item_id: &str) -> Result<Value, Problem> {
    let path = format!(
        "/v1/studio/plans/{}/items/{}",
        encode_segment(plan_id),
        encode_segment(item_id)
    );
    client.request("DELETE", &path, None, WRITE_TIMEOUT)
}

pub fn export_item(client: &DaemonClient, plan_id: &str, item_id: &str) -> Result<Value, Problem> {
    let path = format!(
        "/v1/studio/plans/{}/items/{}/export",
        encode_segment(plan_id),
        encode_segment(item_id)
    );
    client.request("POST", &path, Some(&json!({})), WRITE_TIMEOUT)
}

pub fn run_workflow(
    client: &DaemonClient,
    template: &str,
    campaign: &str,
    start: &str,
) -> Result<Value, Problem> {
    let body = json!({
        "template": template,
        "campaign": { "name": campaign },
        "base_copy": { "title": campaign, "description": "" },
        "platforms": ["x_post", "linkedin_post", "bluesky_post"],
        "schedule": { "start": start, "interval_seconds": 300, "timezone": "UTC" }
    });
    client.request(
        "POST",
        "/v1/studio/workflows/run",
        Some(&body),
        WRITE_TIMEOUT,
    )
}
