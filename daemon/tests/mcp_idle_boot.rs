#[path = "support/mod.rs"]
mod support;

#[allow(dead_code)]
#[path = "approvals/harness.rs"]
mod harness;

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use hutch_daemon::json::{self, Json};

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mcp_media_server.py")
}

fn write_idle_server(app_data: &std::path::Path, log: &std::path::Path) {
    let path = hutch_daemon::mcp::server_path(app_data, "media");
    std::fs::create_dir_all(path.parent().expect("parent")).expect("mcp dir");
    let config = format!(
        r#"{{
          "schema_version":"1.0.0","name":"media","transport":"stdio",
          "command":"python3","args":["{}"],
          "env":{{"FIXTURE_LOG":"{}"}},
          "allowlist":["snapshot"],"tool_classes":{{"snapshot":"read"}},
          "tool_tiers":{{"snapshot":"auto_allow_read"}},
          "idle_timeout_s":120.0
        }}"#,
        fixture().display(),
        log.display()
    );
    std::fs::write(path, config).expect("write config");
}

fn healthz(port: u16) -> (u16, String, f64) {
    let started = Instant::now();
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    stream
        .set_read_timeout(Some(Duration::from_secs(2)))
        .expect("timeout");
    stream
        .write_all(b"GET /healthz HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n")
        .expect("write");
    let mut response = String::new();
    stream.read_to_string(&mut response).expect("read");
    let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
    let status = response
        .split_whitespace()
        .nth(1)
        .and_then(|value| value.parse().ok())
        .expect("status");
    let body = response
        .split_once("\r\n\r\n")
        .map(|(_, body)| body.to_string())
        .unwrap_or_default();
    (status, body, elapsed_ms)
}

fn measure_healthz(port: u16) -> (f64, f64, f64) {
    let mut samples = Vec::new();
    for _ in 0..30 {
        let (status, body, elapsed) = healthz(port);
        assert_eq!(status, 200);
        let value = json::parse(&body).expect("healthz json");
        assert_eq!(value.get("status").and_then(Json::as_str), Some("ok"));
        samples.push(elapsed);
    }
    let min = samples.iter().cloned().fold(f64::INFINITY, f64::min);
    let max = samples.iter().cloned().fold(0.0_f64, f64::max);
    let avg = samples.iter().sum::<f64>() / samples.len() as f64;
    (min, avg, max)
}

fn assert_idle_status(port: u16) {
    let (status, body) = harness::call(port, "GET", "/v1/mcp/servers", None, "");
    assert_eq!(status, 200, "{body}");
    let servers = json::parse(&body).expect("servers");
    let media = servers
        .as_array()
        .expect("array")
        .iter()
        .find(|item| item.get("name").and_then(Json::as_str) == Some("media"))
        .cloned()
        .expect("media status");
    assert_eq!(media.get("running").and_then(Json::as_bool), Some(false));
    assert_eq!(media.get("spawns").and_then(Json::as_u64), Some(0));
}

fn assert_lazy_spawn_and_shutdown(h: harness::Harness, log: &std::path::Path) {
    let (status, body) = harness::call(h.port, "GET", "/v1/mcp/servers/media/tools", None, "");
    assert_eq!(status, 200, "{body}");
    let tools = json::parse(&body).expect("tools");
    assert_eq!(tools.as_array().expect("array").len(), 1);
    let text = std::fs::read_to_string(log).expect("fixture spawned lazily on tools request");
    let pid = text
        .lines()
        .find_map(|line| line.strip_prefix("started "))
        .and_then(|value| value.trim().parse::<u32>().ok())
        .expect("started pid");
    drop(h);
    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline && PathBuf::from(format!("/proc/{pid}")).exists() {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(
        !PathBuf::from(format!("/proc/{pid}")).exists(),
        "daemon shutdown must terminate lazy MCP process {pid}"
    );
}

#[test]
fn configured_idle_mcps_keep_fast_healthz_and_zero_spawn_until_used() {
    let mut h = harness::Harness::new(
        "mcp-idle-boot",
        "shell",
        &Json::object(vec![]),
        "echo hi",
        60,
    );
    let app_data = h.app_data().to_path_buf();
    let log = app_data
        .parent()
        .expect("parent")
        .join("idle-mcp-fixture.log");
    write_idle_server(&app_data, &log);
    let restart_started = Instant::now();
    h.restart();
    let restart_ms = restart_started.elapsed().as_secs_f64() * 1000.0;
    assert!(
        !log.exists(),
        "configured MCP server must not spawn at daemon boot"
    );
    let (min, avg, max) = measure_healthz(h.port);
    println!("idle_boot_ms={restart_ms:.2} healthz_ms min={min:.3} avg={avg:.3} max={max:.3}");
    assert!(avg < 20.0, "healthz avg {avg:.3} ms regressed");
    assert!(max < 200.0, "healthz max {max:.3} ms regressed");
    assert!(!log.exists(), "healthz never wakes configured idle MCPs");
    assert_idle_status(h.port);
    assert!(!log.exists(), "status listing never spawns idle MCPs");
    assert_lazy_spawn_and_shutdown(h, &log);
}
