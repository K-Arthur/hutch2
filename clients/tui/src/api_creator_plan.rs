//! Daemon calls for the Creator plan, delivery-check and style panes. They run
//! only when the person opens one of those panes or presses a key in it; there
//! is no background polling (0 req/s idle).

use std::time::Duration;

use serde_json::{Value, json};

use crate::channel::DaemonClient;
use crate::model::Problem;

const READ_TIMEOUT: Duration = Duration::from_secs(4);
const WRITE_TIMEOUT: Duration = Duration::from_secs(12);
const LONG_TIMEOUT: Duration = Duration::from_secs(120);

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

fn plan_path(plan_id: &str, tail: &str) -> String {
    format!("/v1/media/edit-plans/{}{tail}", segment(plan_id))
}

pub fn list_plans(client: &DaemonClient) -> Result<Value, Problem> {
    client.request("GET", "/v1/media/edit-plans", None, READ_TIMEOUT)
}

pub fn get_project(client: &DaemonClient, project_id: &str) -> Result<Value, Problem> {
    let path = format!("/v1/media/projects/{}", segment(project_id));
    client.request("GET", &path, None, READ_TIMEOUT)
}

/// The person's decision. `decided_by` is always `tui`: the daemon records who
/// approved, and an agent is never offered this call.
pub fn approve(client: &DaemonClient, plan_id: &str, approved: bool) -> Result<Value, Problem> {
    let body = json!({ "approved": approved, "decided_by": "tui" });
    client.request(
        "POST",
        &plan_path(plan_id, "/approve"),
        Some(&body),
        WRITE_TIMEOUT,
    )
}

pub fn revise(
    client: &DaemonClient,
    plan_id: &str,
    base_plan_hash: &str,
    change: &Value,
) -> Result<Value, Problem> {
    let body = json!({
        "base_plan_hash": base_plan_hash,
        "changes": [change],
        "approve_diff": false,
        "decided_by": "tui"
    });
    client.request(
        "POST",
        &plan_path(plan_id, "/revise"),
        Some(&body),
        WRITE_TIMEOUT,
    )
}

pub fn cut_and_render(
    client: &DaemonClient,
    plan_id: &str,
    output: &str,
    options: &Value,
) -> Result<Value, Problem> {
    let body = json!({ "output": output, "options": options });
    client.request(
        "POST",
        &plan_path(plan_id, "/cut-and-render"),
        Some(&body),
        WRITE_TIMEOUT,
    )
}

pub fn delivery_check(client: &DaemonClient, path: &str) -> Result<Value, Problem> {
    let body = json!({ "path": path });
    client.request(
        "POST",
        "/v1/media/delivery-check",
        Some(&body),
        LONG_TIMEOUT,
    )
}

pub fn get_qc(client: &DaemonClient, qc_id: &str) -> Result<Value, Problem> {
    let path = format!("/v1/media/qc/{}", segment(qc_id));
    client.request("GET", &path, None, READ_TIMEOUT)
}

pub fn resolve_finding(
    client: &DaemonClient,
    qc_id: &str,
    finding_id: &str,
    resolution: &str,
) -> Result<Value, Problem> {
    let path = format!("/v1/media/qc/{}/resolve", segment(qc_id));
    let body = json!({ "finding_id": finding_id, "resolution": resolution });
    client.request("POST", &path, Some(&body), WRITE_TIMEOUT)
}

pub fn export_nle(client: &DaemonClient, project_id: &str, body: &Value) -> Result<Value, Problem> {
    let path = format!("/v1/media/projects/{}/export-nle", segment(project_id));
    client.request("POST", &path, Some(body), LONG_TIMEOUT)
}

pub fn list_styles(client: &DaemonClient) -> Result<Value, Problem> {
    client.request("GET", "/v1/media/style-profiles", None, READ_TIMEOUT)
}

/// Replaces the profile when it exists, creates it when it does not.
pub fn save_style(
    client: &DaemonClient,
    existing_id: Option<&str>,
    profile: &Value,
) -> Result<Value, Problem> {
    match existing_id {
        Some(id) => {
            let path = format!("/v1/media/style-profiles/{}", segment(id));
            client.request("PUT", &path, Some(profile), WRITE_TIMEOUT)
        }
        None => client.request(
            "POST",
            "/v1/media/style-profiles",
            Some(profile),
            WRITE_TIMEOUT,
        ),
    }
}

pub fn confirm_style(client: &DaemonClient, profile_id: &str) -> Result<Value, Problem> {
    let path = format!("/v1/media/style-profiles/{}/confirm", segment(profile_id));
    client.request("POST", &path, Some(&json!({})), WRITE_TIMEOUT)
}

pub fn create_studio_plan(client: &DaemonClient, name: &str) -> Result<Value, Problem> {
    let body = json!({ "campaign": { "name": name } });
    client.request("POST", "/v1/studio/plans", Some(&body), WRITE_TIMEOUT)
}

pub fn add_studio_item(
    client: &DaemonClient,
    plan_id: &str,
    item: &Value,
) -> Result<Value, Problem> {
    let path = format!("/v1/studio/plans/{}/items", segment(plan_id));
    client.request("POST", &path, Some(item), WRITE_TIMEOUT)
}
