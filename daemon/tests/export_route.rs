#[path = "support/mod.rs"]
mod support;

use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

use hutch_daemon::channel::{Channel, ChannelConfig};
use hutch_daemon::json::{self, Json};
use hutch_daemon::store::payload;
use hutch_daemon::store::{CostInput, EventType, Reconciliation, RecordDraft, Source, Store};
use hutch_daemon::supervisor::{Supervisor, paths};

use support::{STREAM_ACP, TestDir, config, pin_for, write_fake};

const TOKEN: &str = "export-test-token-0123456789";

struct Harness {
    dir: TestDir,
    channel: Channel,
    port: u16,
}

impl Harness {
    fn new(name: &str) -> Self {
        let dir = TestDir::new(name);
        support::write_policy(&dir.app_data(), &dir.path().join("workspace"), 60);
        let fake = write_fake(dir.path(), "acp", STREAM_ACP);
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
        Self { dir, channel, port }
    }

    fn app_data(&self) -> std::path::PathBuf {
        self.dir.app_data()
    }

    fn close(self) {
        self.channel.shutdown();
        self.channel.wait();
    }
}

fn call(port: u16, method: &str, path: &str, token: Option<&str>, body: &str) -> (u16, String) {
    call_headers(port, method, path, token, &[], body)
}

fn call_headers(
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

fn post_export(port: u16, body: &str) -> (u16, Json) {
    let (status, response) = call(port, "POST", "/v1/exports/transcript", Some(TOKEN), body);
    (status, json::parse(&response).expect("json response"))
}

fn create_run(port: u16) -> String {
    let body = r#"{"prompt":"Export my chat","bot_id":"default"}"#;
    let (status, response) = call_headers(
        port,
        "POST",
        "/v1/runs",
        Some(TOKEN),
        &[("Idempotency-Key", "export-route-run-0001")],
        body,
    );
    assert_eq!(status, 201, "{response}");
    let run = json::parse(&response).expect("run json");
    run.get("id")
        .and_then(Json::as_str)
        .expect("run id")
        .to_string()
}

fn wait_terminal(port: u16, run_id: &str) -> Json {
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        let (status, body) = call(
            port,
            "GET",
            &format!("/v1/runs/{run_id}/detail"),
            Some(TOKEN),
            "",
        );
        assert_eq!(status, 200, "{body}");
        let detail = json::parse(&body).expect("detail json");
        let terminal = detail
            .get("run")
            .and_then(|run| run.get("terminal"))
            .and_then(Json::as_bool)
            .unwrap_or(false);
        if terminal {
            return detail;
        }
        assert!(Instant::now() < deadline, "run never ended");
        std::thread::sleep(Duration::from_millis(25));
    }
}

fn export_body(format: &str, run_id: &str, title: &str) -> String {
    Json::object(vec![
        ("format", Json::string(format)),
        ("run_ids", Json::array(vec![Json::string(run_id)])),
        (
            "session",
            Json::object(vec![
                ("id", Json::string("local-export")),
                ("title", Json::string(title)),
                ("kind", Json::string("chat")),
                ("assistant_id", Json::string("default")),
                ("assistant_name", Json::string("Hutch")),
            ]),
        ),
    ])
    .to_string()
}

#[test]
fn post_export_returns_json_and_markdown_for_a_completed_run() {
    let harness = Harness::new("export-post");
    let run_id = create_run(harness.port);
    wait_terminal(harness.port, &run_id);
    let (status, json_response) =
        post_export(harness.port, &export_body("json", &run_id, "Standing desk"));
    assert_eq!(status, 200, "{json_response}");
    assert_eq!(
        json_response.get("export_schema").and_then(Json::as_str),
        Some("hutch.transcript.export")
    );
    assert_eq!(
        json_response.get("format").and_then(Json::as_str),
        Some("json")
    );
    assert_eq!(
        json_response.get("content_type").and_then(Json::as_str),
        Some("application/json; charset=utf-8")
    );
    let filename = json_response
        .get("filename")
        .and_then(Json::as_str)
        .expect("filename");
    assert!(
        filename.starts_with("hutch-session-standing-desk-"),
        "{filename}"
    );
    assert!(filename.ends_with(".json"), "{filename}");
    let content = json_response
        .get("content")
        .and_then(Json::as_str)
        .expect("content");
    let exported = json::parse(content).expect("export document");
    let runs = exported.get("runs").and_then(Json::as_array).expect("runs");
    assert_eq!(runs.len(), 1);
    assert_eq!(
        runs[0]
            .get("run")
            .and_then(|run| run.get("id"))
            .and_then(Json::as_str),
        Some(run_id.as_str())
    );
    let record_count = json_response
        .get("record_count")
        .and_then(Json::as_u64)
        .expect("record_count");
    assert!(record_count >= 3, "expected start, tool, end records");
    assert!(content.contains("Export my chat"));
    let totals = exported
        .get("totals")
        .and_then(|value| value.get("records"));
    assert_eq!(totals.and_then(Json::as_u64), Some(record_count));
    harness.close();
}

#[test]
fn markdown_export_and_single_run_route_share_the_response_shape() {
    let harness = Harness::new("export-markdown");
    let run_id = create_run(harness.port);
    wait_terminal(harness.port, &run_id);
    let (status, markdown_response) = post_export(
        harness.port,
        &export_body("markdown", &run_id, "Desk notes"),
    );
    assert_eq!(status, 200, "{markdown_response}");
    assert_eq!(
        markdown_response.get("content_type").and_then(Json::as_str),
        Some("text/markdown; charset=utf-8")
    );
    let md = markdown_response
        .get("content")
        .and_then(Json::as_str)
        .expect("content");
    assert!(md.contains("# Desk notes"));
    assert!(md.contains(&format!("## Run 1 — {run_id}")));
    assert!(md.contains("### You"));
    assert!(md.contains("Export my chat"));
    assert!(md.contains("Hello world"));
    assert!(md.contains("Tool: shell"));
    assert!(md.contains("hutch_export_version: \"1.0.0\""));
    let markdown_file = markdown_response
        .get("filename")
        .and_then(Json::as_str)
        .expect("filename");
    assert!(markdown_file.ends_with(".md"), "{markdown_file}");
    let (status, body) = call(
        harness.port,
        "GET",
        &format!("/v1/runs/{run_id}/export?format=json"),
        Some(TOKEN),
        "",
    );
    assert_eq!(status, 200, "{body}");
    let single = json::parse(&body).expect("json");
    assert_eq!(single.get("format").and_then(Json::as_str), Some("json"));
    assert_eq!(
        single
            .get("run_ids")
            .and_then(Json::as_array)
            .map(<[Json]>::len),
        Some(1)
    );
    assert_eq!(
        single.get("schema_version").and_then(Json::as_str),
        Some("1.0.0")
    );
    harness.close();
}

#[test]
fn export_request_errors_are_structured() {
    let harness = Harness::new("export-errors");
    let (status, body) = post_export(harness.port, "not json");
    assert_eq!(status, 400, "{body}");
    assert_eq!(
        body.get("code").and_then(Json::as_str),
        Some("invalid_json")
    );
    let (status, body) = post_export(harness.port, &export_body("pdf", "run-1", "x"));
    assert_eq!(status, 400);
    assert_eq!(
        body.get("code").and_then(Json::as_str),
        Some("invalid_format")
    );
    let (status, body) = post_export(harness.port, r#"{"format":"json","run_ids":[]}"#);
    assert_eq!(status, 400);
    assert_eq!(
        body.get("code").and_then(Json::as_str),
        Some("run_ids_required")
    );
    let (status, body) = post_export(harness.port, &export_body("json", "run-missing", "x"));
    assert_eq!(status, 404, "{body}");
    assert_eq!(
        body.get("code").and_then(Json::as_str),
        Some("run_not_found")
    );
    assert_eq!(
        body.get("details")
            .and_then(|details| details.get("run_id"))
            .and_then(Json::as_str),
        Some("run-missing")
    );
    let (status, body) = post_export(
        harness.port,
        r#"{"format":"json","run_ids":["run-1"],"nope":1}"#,
    );
    assert_eq!(status, 400);
    assert_eq!(
        body.get("code").and_then(Json::as_str),
        Some("invalid_request")
    );
    harness.close();
}

#[test]
fn export_route_method_auth_and_single_run_get_errors() {
    let harness = Harness::new("export-method");
    let (status, body) = call(
        harness.port,
        "GET",
        "/v1/exports/transcript",
        Some(TOKEN),
        "",
    );
    assert_eq!(status, 405, "{body}");
    let (status, _) = call(harness.port, "POST", "/v1/exports/transcript", None, "{}");
    assert_eq!(status, 401);
    let (status, body) = call(
        harness.port,
        "GET",
        "/v1/runs/run-missing/export",
        Some(TOKEN),
        "",
    );
    assert_eq!(status, 404, "{body}");
    let parsed = json::parse(&body).expect("problem json");
    assert_eq!(
        parsed
            .get("details")
            .and_then(|details| details.get("run_id"))
            .and_then(Json::as_str),
        Some("run-missing")
    );
    harness.close();
}

#[test]
fn tick_only_private_run_route_is_refused() {
    let harness = Harness::new("export-tick");
    let store = Store::open(paths::transcript_path(&harness.app_data())).expect("store");
    let cost = CostInput {
        cost_id: "cost-route-private".to_string(),
        generation_id: None,
        serving_endpoint: None,
        model: "fake".to_string(),
        provider: "test".to_string(),
        input_tokens: 1,
        output_tokens: 0,
        cached_input_tokens: 0,
        cache_write_input_tokens: 0,
        cache_write_rate_per_token: None,
        total_tokens: 1,
        unit_prices: None,
        provider_cost_usd: None,
        reconciliation: Reconciliation::Unavailable,
    };
    let (tick, _) = payload::budget_tick(&cost, None, None);
    let draft = RecordDraft::new(
        EventType::BudgetTick,
        "private-route-only",
        "2026-12-24T00:00:00Z",
        Source::hutch("test"),
        tick,
    );
    store.append(draft).expect("tick");
    drop(store);
    let (status, body) = post_export(
        harness.port,
        &export_body("markdown", "private-route-only", "private"),
    );
    assert_eq!(status, 403, "{body}");
    assert_eq!(
        body.get("code").and_then(Json::as_str),
        Some("private_run_not_exportable")
    );
    let (status, body) = call(
        harness.port,
        "GET",
        "/v1/runs/private-route-only/export",
        Some(TOKEN),
        "",
    );
    assert_eq!(status, 403, "{body}");
    harness.close();
}
