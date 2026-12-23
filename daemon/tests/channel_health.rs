#[path = "support/mod.rs"]
mod support;

use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

use hutch_daemon::channel::{Channel, ChannelConfig};
use hutch_daemon::json::{self, Json};
use hutch_daemon::supervisor::Supervisor;

use support::{STREAM_ACP, TestDir, config, pin_for, write_fake};

const TOKEN: &str = "test-token-0123456789";

fn call(port: u16, path: &str) -> (u16, String) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .expect("timeout");
    let request = format!(
        "GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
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

#[test]
fn health_endpoint_is_public_and_reports_liveness() {
    let dir = TestDir::new("channel-health");
    support::write_policy(&dir.app_data(), &dir.path().join("workspace"), 60);
    let fake = write_fake(dir.path(), "acp", STREAM_ACP);
    let pin = pin_for(&fake, "0.9.0", "channel-health");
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
    let (status, body) = call(port, "/healthz");
    assert_eq!(status, 200, "{body}");
    let view = json::parse(&body).expect("json");
    assert_eq!(view.get("status").and_then(Json::as_str), Some("ok"));
    assert_eq!(
        view.get("service").and_then(Json::as_str),
        Some("hutch-daemon")
    );
    assert_eq!(
        view.get("version").and_then(Json::as_str),
        Some(env!("CARGO_PKG_VERSION"))
    );
    let mut health_latencies = Vec::new();
    for _ in 0..5 {
        let started = Instant::now();
        let (status, _) = call(port, "/healthz");
        health_latencies.push(started.elapsed());
        assert_eq!(status, 200);
    }
    health_latencies.sort();
    assert!(
        health_latencies[2] < Duration::from_millis(15),
        "healthz median {:?} should not sit on an accept-poll interval",
        health_latencies[2]
    );
    let (status, _) = call(port, "/v1/daemon/status");
    assert_eq!(status, 401);
    channel.shutdown();
    channel.wait();
}
