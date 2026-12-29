//! Take over and hand back on the real pinned ZeroClaw, agent-browser and
//! Chrome, through the real daemon routes (run with --ignored). Needs
//! HUTCH_ZEROCLAW_BIN, HUTCH_AGENT_BROWSER_BIN and HUTCH_CHROME_BIN.
#[path = "page_server_support/mod.rs"]
mod page_server_support;
#[path = "provider_support/mod.rs"]
mod provider_support;
#[path = "support/mod.rs"]
mod support;
#[path = "zeroclaw_real_support/mod.rs"]
mod zeroclaw_real_support;

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use hutch_daemon::json::Json;
use zeroclaw_real_support::{RealHarness, TOKEN};

const BROWSER_RUN: Duration = Duration::from_secs(240);
const TOOLS: &[&str] = &[
    "file_read",
    "hutch.computer_open",
    "hutch.computer_snapshot",
];
const PAGE: &str = r#"<html><head><title>Takeover</title></head><body style="margin:0">
<input id=n aria-label="Name" style="position:absolute;left:10px;top:10px;width:300px;height:40px">
<button id=b style="position:absolute;left:10px;top:60px;width:120px;height:40px" onclick="this.textContent='Applied: '+document.getElementById('n').value">Apply</button></body></html>"#;

fn env_path(name: &str) -> PathBuf {
    PathBuf::from(std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set")))
}

fn harness(name: &str) -> (RealHarness, PathBuf) {
    let h = RealHarness::with_bridge(name);
    let workspace = h.create_agent_with_tools("shopper", TOOLS);
    let (status, added) = h.call(
        "POST",
        "/v1/agents/shopper/computer/sites",
        Some("takeover-site-0001"),
        r#"{"value":"127.0.0.1","include_subdomains":false}"#,
    );
    assert_eq!(status, 200, "add shopper's site: {added}");
    hutch_daemon::computer::backend::install(
        &h.app_data,
        &env_path("HUTCH_AGENT_BROWSER_BIN"),
        &env_path("HUTCH_CHROME_BIN"),
    )
    .expect("install the browser backend");
    allow_host(&h, &workspace, "127.0.0.1");
    (h, workspace)
}

fn allow_host(h: &RealHarness, workspace: &Path, host: &str) {
    let dir = h.app_data.join("policy");
    std::fs::create_dir_all(&dir).expect("policy dir");
    let document = format!(
        r#"{{"policy_version":"1.1.0","workspace":"{}","park_ttl_seconds":60,"barred_classes":["sign"],"allowlists":{{"paths":[],"commands":[],"domains":[{{"id":"shop","value":"{host}","private":true,"include_subdomains":false,"auto_allow":true}}]}},"caps":{{}},"profile_by_bot":{{}}}}"#,
        workspace.display()
    );
    std::fs::write(dir.join("policy.json"), document).expect("policy");
}

fn wait_session(h: &RealHarness) -> Json {
    let deadline = Instant::now() + BROWSER_RUN;
    loop {
        let (_, sessions) = h.call("GET", "/v1/computer/sessions", None, "");
        if let Some(found) = sessions.as_array().and_then(|items| {
            items
                .iter()
                .find(|item| item.get("bot_id").and_then(Json::as_str) == Some("shopper"))
        }) {
            return found.clone();
        }
        assert!(
            Instant::now() < deadline,
            "no browser session opened: {sessions}"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn post_state(h: &RealHarness, path: &str, wanted: &str) -> Json {
    let (status, body) = h.call("POST", path, None, "{}");
    assert_eq!(status, 200, "{path}: {body}");
    assert_eq!(
        body.get("state").and_then(Json::as_str),
        Some(wanted),
        "{path}: {body}"
    );
    body
}

fn send_input(h: &RealHarness, body: &str) {
    let (status, reply) = h.call("POST", "/v1/computer/sessions/shopper/input", None, body);
    assert_eq!(status, 200, "input {body}: {reply}");
}

fn mouse(event: &str, x: i64, y: i64) -> String {
    format!(
        r#"{{"type":"input_mouse","eventType":"{event}","x":{x},"y":{y},"button":"left","clickCount":1}}"#
    )
}

struct LiveView {
    reader: BufReader<TcpStream>,
}

fn open_live(port: u16) -> LiveView {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect live view");
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .expect("timeout");
    let request = format!(
        "GET /v1/computer/sessions/shopper/live HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {TOKEN}\r\nAccept: text/event-stream\r\n\r\n"
    );
    stream.write_all(request.as_bytes()).expect("write");
    let mut reader = BufReader::new(stream);
    let mut status = String::new();
    reader.read_line(&mut status).expect("live status");
    let mut body = String::new();
    if !status.starts_with("HTTP/1.1 200") {
        let _ = reader.read_to_string(&mut body);
        panic!("live view refused: {} {body}", status.trim());
    }
    loop {
        let mut header = String::new();
        reader.read_line(&mut header).expect("live header");
        if header.trim().is_empty() {
            break;
        }
    }
    LiveView { reader }
}

fn next_frame(live: &mut LiveView) -> Option<Json> {
    let mut event = String::new();
    loop {
        let mut line = String::new();
        match live.reader.read_line(&mut line) {
            Ok(0) | Err(_) => return None,
            Ok(_) => {
                let text = line.trim_end();
                if let Some(name) = text.strip_prefix("event: ") {
                    event = name.to_string();
                } else if let Some(data) = text.strip_prefix("data: ")
                    && event == "frame"
                {
                    return hutch_daemon::json::parse(data).ok();
                }
            }
        }
    }
}

fn screen_sentences(h: &RealHarness, run: &str) -> Vec<String> {
    let (_, screen) = h.call("GET", &format!("/v1/runs/{run}/screen"), None, "");
    screen
        .get("rows")
        .and_then(Json::as_array)
        .map(|rows| {
            rows.iter()
                .filter_map(|row| {
                    row.get("sentence")
                        .and_then(Json::as_str)
                        .map(str::to_string)
                })
                .collect()
        })
        .unwrap_or_default()
}

fn person_changes_page(h: &RealHarness) {
    for event in ["mouseMoved", "mousePressed", "mouseReleased"] {
        send_input(h, &mouse(event, 50, 30));
    }
    send_input(h, r#"{"type":"input_insert_text","text":"changed"}"#);
    for event in ["mouseMoved", "mousePressed", "mouseReleased"] {
        send_input(h, &mouse(event, 50, 80));
    }
}

fn assert_agent_saw_change(h: &RealHarness, run: &str) {
    let text = h.agent_text(run);
    assert!(text.contains("Applied: changed"), "{text}");
    assert!(text.contains("untrusted-page"), "{text}");
    let sentences = screen_sentences(h, run);
    assert!(
        sentences
            .iter()
            .any(|sentence| sentence == "You took over the browser"),
        "{sentences:?}"
    );
    assert!(
        sentences
            .iter()
            .any(|sentence| sentence.contains("You handed the browser back")),
        "{sentences:?}"
    );
    let (_, sessions) = h.call("GET", "/v1/computer/sessions", None, "");
    assert!(
        sessions
            .to_string()
            .contains("\"state\":\"agent_controlled\""),
        "{sessions}"
    );
}

#[test]
#[ignore = "needs HUTCH_ZEROCLAW_BIN, HUTCH_AGENT_BROWSER_BIN and HUTCH_CHROME_BIN"]
fn a_run_waits_during_takeover_and_sees_the_page_the_person_left() {
    let server = page_server_support::PageServer::start(PAGE);
    let (h, _) = harness("zc-computer-takeover");
    let run = h.start_run(
        "shopper",
        &format!("BROWSE_TAKEOVER {}", server.url()),
        "computer-takeover",
    );
    let session = wait_session(&h);
    assert_eq!(
        session.get("state").and_then(Json::as_str),
        Some("agent_controlled"),
        "{session}"
    );
    post_state(&h, "/v1/computer/sessions/shopper/takeover", "take_over");
    std::thread::sleep(Duration::from_millis(600));
    let (_, still) = h.call("GET", &format!("/v1/runs/{run}"), None, "");
    assert_eq!(
        still.get("state").and_then(Json::as_str),
        Some("running"),
        "the run did not wait: {still}"
    );
    let mut live = open_live(h.port);
    let frame = next_frame(&mut live).expect("a live frame");
    assert_eq!(frame.get("type").and_then(Json::as_str), Some("frame"));
    assert!(
        frame
            .get("data")
            .and_then(Json::as_str)
            .is_some_and(|data| data.len() > 100),
        "the frame was empty: {frame}"
    );
    person_changes_page(&h);
    post_state(
        &h,
        "/v1/computer/sessions/shopper/handback",
        "agent_controlled",
    );
    drop(live);
    assert_eq!(h.wait_terminal_within(&run, BROWSER_RUN), "completed");
    assert_agent_saw_change(&h, &run);
}
