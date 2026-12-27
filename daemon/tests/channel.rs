#[path = "support/mod.rs"]
mod support;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

use hutch_daemon::channel::{Channel, ChannelConfig};
use hutch_daemon::json::{self, Json};
use hutch_daemon::supervisor::Supervisor;

use support::{CANCEL_ACP, PERMISSION_ACP, STREAM_ACP, TestDir, config, pin_for, write_fake};

const TOKEN: &str = "test-token-0123456789";

struct Harness {
    _dir: TestDir,
    channel: Channel,
    port: u16,
}

impl Harness {
    fn new(name: &str, script: &str) -> Self {
        let dir = TestDir::new(name);
        support::write_policy(&dir.app_data(), &dir.path().join("workspace"), 60);
        let fake = write_fake(dir.path(), "acp", script);
        let pin = pin_for(&fake, "0.9.0", name);
        let settings = config(dir.app_data(), Some(fake), pin, Duration::from_secs(2));
        let mut supervisor = Supervisor::new(settings).expect("supervisor");
        supervisor.start().expect("start");
        let channel = Channel::start(
            supervisor,
            ChannelConfig {
                port: 0,
                token: TOKEN.to_string(),
                provider: "test".to_string(),
                model: "fake".to_string(),
            },
        )
        .expect("channel");
        let port = channel.port();
        Self {
            _dir: dir,
            channel,
            port,
        }
    }
    fn close(self) {
        self.channel.shutdown();
        self.channel.wait();
    }
}

fn call(
    port: u16,
    method: &str,
    path: &str,
    token: Option<&str>,
    extra: &[(&str, &str)],
    body: &str,
) -> (u16, String) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .expect("timeout");
    let auth = token
        .map(|token| format!("Authorization: Bearer {token}\r\n"))
        .unwrap_or_default();
    let extra = extra
        .iter()
        .map(|(name, value)| format!("{name}: {value}\r\n"))
        .collect::<String>();
    let request = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\n{auth}{extra}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(request.as_bytes()).expect("write");
    let mut response = String::new();
    stream.read_to_string(&mut response).expect("read");
    let status = response
        .split_whitespace()
        .nth(1)
        .and_then(|value| value.parse().ok())
        .expect("status");
    let body = response
        .split_once("\r\n\r\n")
        .map(|(_, body)| body.to_string())
        .unwrap_or_default();
    (status, body)
}

fn get(port: u16, path: &str) -> Json {
    let (status, body) = call(port, "GET", path, Some(TOKEN), &[], "");
    assert_eq!(status, 200, "{path}: {body}");
    json::parse(&body).expect("json")
}

fn create(port: u16, prompt: &str, key: &str) -> Json {
    let (status, body) = call(
        port,
        "POST",
        "/v1/runs",
        Some(TOKEN),
        &[("Idempotency-Key", key)],
        &format!(
            "{{\"prompt\":{},\"bot_id\":\"default\"}}",
            json::Json::string(prompt)
        ),
    );
    assert_eq!(status, 201, "{body}");
    json::parse(&body).expect("json")
}

fn detail(port: u16, run_id: &str) -> Json {
    get(port, &format!("/v1/runs/{run_id}/detail"))
}

fn wait_for<F>(port: u16, run_id: &str, mut check: F) -> Json
where
    F: FnMut(&Json) -> bool,
{
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        let value = detail(port, run_id);
        if check(&value) {
            return value;
        }
        if Instant::now() >= deadline {
            panic!("run {run_id} never reached the expected state: {value}");
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

fn run_state(value: &Json) -> &str {
    value
        .get("run")
        .and_then(|run| run.get("state"))
        .and_then(Json::as_str)
        .unwrap_or("")
}

fn events(value: &Json) -> Vec<Json> {
    value
        .get("events")
        .and_then(Json::as_array)
        .map(<[Json]>::to_vec)
        .unwrap_or_default()
}

fn event_of<'a>(events: &'a [Json], kind: &str) -> Option<&'a Json> {
    events
        .iter()
        .find(|event| event.get("type").and_then(Json::as_str) == Some(kind))
}

fn sse(port: u16, path: &str) -> String {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    stream
        .set_read_timeout(Some(Duration::from_millis(700)))
        .expect("timeout");
    let request = format!(
        "GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {TOKEN}\r\nAccept: text/event-stream\r\n\r\n"
    );
    stream.write_all(request.as_bytes()).expect("write");
    let mut out = Vec::new();
    let mut buffer = [0u8; 4096];
    loop {
        match stream.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => out.extend_from_slice(&buffer[..read]),
            Err(_) => break,
        }
    }
    String::from_utf8_lossy(&out).to_string()
}

#[test]
fn status_requires_a_token_and_reports_running() {
    let harness = Harness::new("channel-status", STREAM_ACP);
    let (status, _) = call(harness.port, "GET", "/v1/daemon/status", None, &[], "");
    assert_eq!(status, 401);
    let view = get(harness.port, "/v1/daemon/status");
    assert_eq!(view.get("state").and_then(Json::as_str), Some("running"));
    harness.close();
}

#[test]
fn streams_a_completed_run_into_the_store() {
    let harness = Harness::new("channel-stream", STREAM_ACP);
    let run = create(harness.port, "hello", "idem-stream-1");
    let run_id = run
        .get("id")
        .and_then(Json::as_str)
        .expect("run id")
        .to_string();
    let again = create(harness.port, "hello", "idem-stream-1");
    assert_eq!(
        again.get("id").and_then(Json::as_str),
        Some(run_id.as_str()),
        "the idempotency key returned a second run"
    );
    let value = wait_for(harness.port, &run_id, |detail| {
        run_state(detail) == "completed"
    });
    assert_completed_run(&value);
    let stream = sse(harness.port, &format!("/v1/runs/{run_id}/events?after=0"));
    assert!(stream.contains("event: record"), "{stream}");
    assert!(stream.contains("\"type\":\"run.started\""), "{stream}");
    assert!(stream.contains("\"type\":\"run.ended\""), "{stream}");
    assert!(!stream.contains("approval.requested"), "{stream}");
    harness.close();
}

fn assert_completed_run(value: &Json) {
    assert_eq!(run_state(value), "completed");
    let events = events(value);
    assert!(event_of(&events, "run.started").is_some());
    assert!(event_of(&events, "tool.executed").is_some());
    let proposed = event_of(&events, "tool.proposed").expect("tool proposal");
    let input = proposed
        .get("payload")
        .and_then(|payload| payload.get("raw_input"))
        .expect("raw input");
    assert_eq!(
        input.get("command").and_then(Json::as_str),
        Some("echo hi"),
        "the split tool arguments were not merged"
    );
    let ended = event_of(&events, "run.ended").expect("run ended");
    let payload = ended.get("payload").expect("payload");
    assert_eq!(
        payload.get("content").and_then(Json::as_str),
        Some("Hello world")
    );
    assert_eq!(
        payload.get("content_matches").and_then(Json::as_bool),
        Some(true)
    );
    let calls = value
        .get("tool_calls")
        .and_then(Json::as_array)
        .expect("tool calls");
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].get("tool_name").and_then(Json::as_str),
        Some("shell")
    );
}

#[test]
fn cancel_ack_is_not_completion() {
    let harness = Harness::new("channel-cancel", CANCEL_ACP);
    let run = create(harness.port, "write a story", "idem-cancel-1");
    let run_id = run
        .get("id")
        .and_then(Json::as_str)
        .expect("run id")
        .to_string();
    wait_for(harness.port, &run_id, |detail| {
        run_state(detail) == "running"
    });
    let (status, body) = call(
        harness.port,
        "POST",
        &format!("/v1/runs/{run_id}/cancel"),
        Some(TOKEN),
        &[],
        "",
    );
    assert_eq!(status, 202, "{body}");
    let cancelled = json::parse(&body).expect("json");
    assert_eq!(
        cancelled.get("state").and_then(Json::as_str),
        Some("cancelling"),
        "the cancel acknowledgement was reported as a finished state"
    );
    assert_eq!(
        cancelled.get("terminal").and_then(Json::as_bool),
        Some(false)
    );
    let value = wait_for(harness.port, &run_id, |detail| {
        detail
            .get("run")
            .and_then(|run| run.get("terminal"))
            .and_then(Json::as_bool)
            == Some(true)
    });
    assert_cancelled(&value);
    harness.close();
}

fn assert_cancelled(value: &Json) {
    assert_eq!(run_state(value), "cancelled");
    let events = events(value);
    let ended = event_of(&events, "run.ended").expect("run ended");
    let payload = ended.get("payload").expect("payload");
    assert_eq!(
        payload.get("stop_reason").and_then(Json::as_str),
        Some("cancelled")
    );
    assert_eq!(
        payload.get("content_matches").and_then(Json::as_bool),
        Some(false),
        "the cancellation marker should be a visible mismatch"
    );
    let unmapped = value
        .get("unmapped")
        .and_then(Json::as_array)
        .expect("unmapped");
    assert!(
        unmapped.iter().any(|record| {
            record
                .get("raw")
                .and_then(|raw| raw.get("params"))
                .and_then(|params| params.get("update"))
                .and_then(|update| update.get("name"))
                .and_then(Json::as_str)
                == Some("turn-cancelled")
        }),
        "turn-cancelled was not preserved as a system record"
    );
    let calls = value
        .get("tool_calls")
        .and_then(Json::as_array)
        .expect("calls");
    assert!(calls.is_empty(), "turn-cancelled became a tool card");
}

#[test]
fn parked_approval_waits_and_stays_off_the_stream() {
    let harness = Harness::new("channel-permission", PERMISSION_ACP);
    let run = create(harness.port, "run a command", "idem-permission-1");
    let run_id = run
        .get("id")
        .and_then(Json::as_str)
        .expect("run id")
        .to_string();
    let value = wait_for(harness.port, &run_id, |detail| {
        run_state(detail) == "waiting_approval"
    });
    let pending = value
        .get("run")
        .and_then(|run| run.get("pending_approval_id"))
        .and_then(Json::as_str);
    assert!(pending.is_some(), "the parked approval is not named");
    let events = events(&value);
    assert!(event_of(&events, "approval.requested").is_some());
    let stream = sse(harness.port, &format!("/v1/runs/{run_id}/events?after=0"));
    assert!(stream.contains("event: state"), "{stream}");
    assert!(stream.contains("waiting_approval"), "{stream}");
    assert!(
        !stream.contains("approval.requested"),
        "an approval travelled on the event stream"
    );
    let (status, _) = call(
        harness.port,
        "POST",
        &format!("/v1/runs/{run_id}/cancel"),
        Some(TOKEN),
        &[],
        "",
    );
    assert_eq!(status, 202);
    wait_for(harness.port, &run_id, |detail| {
        detail
            .get("run")
            .and_then(|run| run.get("terminal"))
            .and_then(Json::as_bool)
            == Some(true)
    });
    harness.close();
}

#[test]
fn engine_controls_go_through_the_channel() {
    let harness = Harness::new("channel-control", STREAM_ACP);
    let (status, body) = call(
        harness.port,
        "POST",
        "/v1/daemon/stop",
        Some(TOKEN),
        &[],
        "",
    );
    assert_eq!(status, 200, "{body}");
    let stopped = json::parse(&body).expect("json");
    assert_eq!(stopped.get("state").and_then(Json::as_str), Some("stopped"));
    let (status, body) = call(
        harness.port,
        "POST",
        "/v1/daemon/start",
        Some(TOKEN),
        &[],
        "",
    );
    assert_eq!(status, 200, "{body}");
    let started = json::parse(&body).expect("json");
    assert_eq!(started.get("state").and_then(Json::as_str), Some("running"));
    harness.close();
}
