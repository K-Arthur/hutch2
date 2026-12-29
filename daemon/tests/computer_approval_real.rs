//! Computer approvals on the real pinned ZeroClaw, agent-browser and Chrome
//! (run with --ignored). Needs HUTCH_ZEROCLAW_BIN, HUTCH_AGENT_BROWSER_BIN
//! and HUTCH_CHROME_BIN.
#[path = "page_server_support/mod.rs"]
mod page_server_support;
#[path = "provider_support/mod.rs"]
mod provider_support;
#[path = "support/mod.rs"]
mod support;
#[path = "zeroclaw_real_support/mod.rs"]
mod zeroclaw_real_support;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use hutch_daemon::json::Json;
use zeroclaw_real_support::{RealHarness, TOKEN};

const BROWSER_RUN: Duration = Duration::from_secs(240);
const TOOLS: &[&str] = &[
    "file_read",
    "hutch.computer_open",
    "hutch.computer_snapshot",
    "hutch.computer_click",
];
const PAGE: &str = r#"<html><head><title>Order</title></head><body>
<h1>Order form</h1>
<button type="button">Send</button>
<button type="button">Add to cart</button>
</body></html>"#;

fn env_path(name: &str) -> PathBuf {
    PathBuf::from(std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set")))
}

fn allow_host(h: &RealHarness, workspace: &Path, auto_allow: bool) {
    let dir = h.app_data.join("policy");
    std::fs::create_dir_all(&dir).expect("policy dir");
    let document = format!(
        r#"{{"policy_version":"1.1.0","workspace":"{}","park_ttl_seconds":60,"barred_classes":["sign"],"allowlists":{{"paths":[],"commands":[],"domains":[{{"id":"shop","value":"127.0.0.1","private":true,"include_subdomains":false,"auto_allow":{auto_allow}}}]}},"caps":{{}},"profile_by_bot":{{}}}}"#,
        workspace.display()
    );
    std::fs::write(dir.join("policy.json"), document).expect("policy");
}

fn browser_harness(name: &str) -> (RealHarness, PathBuf) {
    let h = RealHarness::with_bridge(name);
    let workspace = h.create_agent_with_tools("shopper", TOOLS);
    let (status, added) = h.call(
        "POST",
        "/v1/agents/shopper/computer/sites",
        Some("approval-site-0001"),
        r#"{"value":"127.0.0.1","include_subdomains":false}"#,
    );
    assert_eq!(status, 200, "add shopper's site: {added}");
    hutch_daemon::computer::backend::install(
        &h.app_data,
        &env_path("HUTCH_AGENT_BROWSER_BIN"),
        &env_path("HUTCH_CHROME_BIN"),
    )
    .expect("install the browser backend");
    allow_host(&h, &workspace, true);
    (h, workspace)
}

fn approval_id(approval: &Json) -> &str {
    approval
        .get("id")
        .and_then(Json::as_str)
        .expect("approval id")
}

fn wait_approval(h: &RealHarness, run: &str) -> Json {
    let deadline = Instant::now() + BROWSER_RUN;
    loop {
        let (_, body) = h.call("GET", "/v1/approvals?state=pending", None, "");
        if let Some(found) = body.as_array().and_then(|items| {
            items
                .iter()
                .find(|item| item.get("run_id").and_then(Json::as_str) == Some(run))
                .cloned()
        }) {
            return found;
        }
        let (_, view) = h.call("GET", &format!("/v1/runs/{run}"), None, "");
        let state = view.get("state").and_then(Json::as_str).unwrap_or("");
        if matches!(state, "completed" | "failed" | "cancelled" | "interrupted") {
            panic!("run {run} ended as {state} without parking: approvals={body}");
        }
        assert!(Instant::now() < deadline, "run {run} did not park: {body}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn raw_get(h: &RealHarness, path: &str) -> (u16, String, Vec<u8>) {
    use std::io::{Read, Write};
    let mut stream = std::net::TcpStream::connect(("127.0.0.1", h.port)).expect("connect");
    let request = format!(
        "GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {TOKEN}\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(request.as_bytes()).expect("write");
    let mut response = Vec::new();
    stream.read_to_end(&mut response).expect("read");
    let split = response
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .expect("headers");
    let head = String::from_utf8_lossy(&response[..split]);
    let status = head
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|v| v.parse().ok())
        .expect("status");
    let content_type = head
        .lines()
        .skip(1)
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.trim()
                .eq_ignore_ascii_case("content-type")
                .then(|| value.trim().to_string())
        })
        .unwrap_or_default();
    (status, content_type, response[split + 4..].to_vec())
}

fn executed(h: &RealHarness, run: &str) -> Vec<String> {
    let (_, detail) = h.call("GET", &format!("/v1/runs/{run}/transcript"), None, "");
    detail
        .get("events")
        .and_then(Json::as_array)
        .unwrap_or(&[])
        .iter()
        .filter(|event| event.get("type").and_then(Json::as_str) == Some("tool.executed"))
        .map(|event| {
            event
                .get("payload")
                .map(Json::to_string)
                .unwrap_or_default()
        })
        .collect()
}

fn assert_picture_served(h: &RealHarness, approval: &Json) -> Vec<u8> {
    let computer = approval.get("computer").expect("computer payload");
    assert_eq!(
        computer
            .get("target")
            .and_then(|t| t.get("name"))
            .and_then(Json::as_str),
        Some("Send")
    );
    assert_eq!(
        computer.get("actor").and_then(Json::as_str),
        Some("shopper")
    );
    let shot = computer.get("screenshot").expect("screenshot metadata");
    assert_eq!(shot.get("redacted").and_then(Json::as_bool), Some(true));
    let artifact = shot
        .get("artifact_id")
        .and_then(Json::as_str)
        .expect("artifact");
    let path = h
        .app_data
        .join("computer/screenshots")
        .join(format!("{artifact}.png"));
    let bytes = std::fs::read(&path).expect("screenshot file");
    assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
    let id = approval_id(approval);
    let (status, content_type, served) = raw_get(h, &format!("/v1/approvals/{id}/screenshot"));
    assert_eq!(status, 200, "{content_type}");
    assert!(content_type.starts_with("image/png"));
    assert_eq!(served, bytes);
    bytes
}

fn assert_send_options(approval: &Json) {
    let labels: Vec<&str> = approval
        .get("options")
        .and_then(Json::as_array)
        .expect("options")
        .iter()
        .filter_map(|o| o.get("label").and_then(Json::as_str))
        .collect();
    assert!(labels.contains(&"Send once"), "{labels:?}");
    assert!(
        !labels.contains(&"Allow on this site for this run"),
        "{labels:?}"
    );
}

fn check_send_picture(h: &RealHarness, url: &str) {
    let run = h.start_run("shopper", &format!("BROWSE {url} Send"), "computer-send");
    let approval = wait_approval(h, &run);
    assert_eq!(
        approval.get("kind").and_then(Json::as_str),
        Some("computer")
    );
    assert_picture_served(h, &approval);
    assert_send_options(&approval);
    let id = approval_id(&approval);
    let (status, decided) = h.call(
        "POST",
        &format!("/v1/approvals/{id}/decision"),
        Some("approval-send-0001"),
        r#"{"decision":"approve_once"}"#,
    );
    assert_eq!(status, 200, "{decided}");
    assert_eq!(h.wait_terminal_within(&run, BROWSER_RUN), "completed");
    assert!(
        executed(h, &run)
            .iter()
            .any(|text| text.contains("clicked"))
    );
}
fn check_allow_run_ends_with_run(h: &RealHarness, url: &str, workspace: &Path) {
    allow_host(h, workspace, false);
    let run = h.start_run(
        "shopper",
        &format!("BROWSE {url} Add to cart"),
        "computer-run",
    );
    let approval = wait_approval(h, &run);
    assert_eq!(
        approval.get("kind").and_then(Json::as_str),
        Some("computer")
    );
    assert!(
        approval
            .get("computer")
            .and_then(|c| c.get("screenshot"))
            .is_some_and(|s| matches!(s, Json::Null))
    );
    let options = approval
        .get("options")
        .and_then(Json::as_array)
        .expect("options");
    assert!(
        options.iter().any(|o| {
            o.get("decision").and_then(Json::as_str) == Some("allow_run")
                && o.get("label").and_then(Json::as_str) == Some("Allow on this site for this run")
        }),
        "{approval}"
    );
    let (status, decided) = h.call(
        "POST",
        &format!("/v1/approvals/{}/decision", approval_id(&approval)),
        Some("approval-run-0001"),
        r#"{"decision":"allow_run"}"#,
    );
    assert_eq!(status, 200, "{decided}");
    assert_eq!(h.wait_terminal_within(&run, BROWSER_RUN), "completed");
    assert!(
        executed(h, &run)
            .iter()
            .any(|text| text.contains("clicked"))
    );
    let (_, grants) = h.call("GET", "/v1/computer/grants", None, "");
    assert_eq!(
        grants,
        Json::Array(Vec::new()),
        "the grant ends with the run"
    );
    let (status, ended) = h.call(
        "POST",
        &format!("/v1/computer/grants/{run}/end"),
        None,
        "{}",
    );
    assert_eq!(status, 200, "{ended}");
    assert_eq!(ended.get("ended").and_then(Json::as_bool), Some(false));
}

#[test]
#[ignore = "needs HUTCH_ZEROCLAW_BIN, HUTCH_AGENT_BROWSER_BIN and HUTCH_CHROME_BIN"]
fn a_parked_browser_step_carries_its_picture_and_allow_run_ends_with_the_run() {
    let server = page_server_support::PageServer::start(PAGE);
    let (h, workspace) = browser_harness("zcap");
    let url = server.url();
    check_send_picture(&h, &url);
    check_allow_run_ends_with_run(&h, &url, &workspace);
}
