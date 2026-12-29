#[path = "support/mod.rs"]
mod harness_support;
#[path = "provider_support/mod.rs"]
mod provider_support;

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use hutch_daemon::json::Json;
use hutch_daemon::provider::http::{HttpRequest, HttpTransport};
use hutch_daemon::provider::proxy::{ProxyAttribution, ProxyServer};
use hutch_daemon::provider::{ProviderKind, SystemHttp, Tier};
use hutch_daemon::store::{RunStart, Store};
use hutch_daemon::supervisor::paths;

use harness_support::TestDir;
use provider_support::*;

struct Gate {
    released: Mutex<bool>,
    changed: Condvar,
    timed_out: AtomicBool,
}

impl Gate {
    fn new() -> Self {
        Self {
            released: Mutex::new(false),
            changed: Condvar::new(),
            timed_out: AtomicBool::new(false),
        }
    }

    fn release(&self) {
        *self.released.lock().expect("gate") = true;
        self.changed.notify_all();
    }

    fn wait(&self, timeout: Duration) {
        let guard = self.released.lock().expect("gate");
        let (guard, result) = self
            .changed
            .wait_timeout_while(guard, timeout, |released| !*released)
            .expect("wait");
        if result.timed_out() && !*guard {
            self.timed_out.store(true, Ordering::SeqCst);
        }
    }
}

fn content_length(head: &str) -> usize {
    head.lines()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.eq_ignore_ascii_case("content-length")
                .then(|| value.trim().parse::<usize>().ok())
                .flatten()
        })
        .unwrap_or(0)
}

fn read_upstream_request(stream: &mut TcpStream) {
    let mut data = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        let read = stream.read(&mut chunk).expect("read upstream request");
        if read == 0 {
            return;
        }
        data.extend_from_slice(&chunk[..read]);
        let Some(position) = data.windows(4).position(|window| window == b"\r\n\r\n") else {
            continue;
        };
        let length = content_length(&String::from_utf8_lossy(&data[..position]));
        if data.len() >= position + 4 + length {
            return;
        }
    }
}

fn streaming_upstream(gate: Arc<Gate>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind upstream");
    let port = listener.local_addr().expect("addr").port();
    std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("accept");
        read_upstream_request(&mut stream);
        let head =
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n";
        stream.write_all(head.as_bytes()).expect("head");
        let first = "data: {\"id\":\"gen-1\",\"model\":\"cloud-model\",\"choices\":[{\"delta\":{\"content\":\"FIRST\"}}]}\n\n";
        stream.write_all(first.as_bytes()).expect("first");
        stream.flush().expect("flush first");
        gate.wait(Duration::from_secs(2));
        let second = "data: {\"id\":\"gen-1\",\"model\":\"cloud-model\",\"choices\":[{\"delta\":{\"content\":\"SECOND\"}}],\"usage\":{\"prompt_tokens\":10,\"completion_tokens\":5}}\n\ndata: [DONE]\n\n";
        stream.write_all(second.as_bytes()).expect("second");
        stream.flush().expect("flush second");
    });
    format!("http://127.0.0.1:{port}")
}

fn seed_run(app_data: &std::path::Path) -> Arc<Store> {
    let store = Arc::new(Store::open(paths::transcript_path(app_data)).expect("store"));
    store
        .start_run(RunStart {
            run_id: "run-stream".to_string(),
            session_id: Some("sess-1".to_string()),
            prompt: "stream".to_string(),
            bot_id: "default".to_string(),
            backend: "zeroclaw".to_string(),
            provider: "test".to_string(),
            model: "cloud-model".to_string(),
            routing_chain: vec!["test/cloud-model".to_string()],
            routing_index: 0,
            turn: 1,
            occurred_at: "2026-12-22T00:00:00Z".to_string(),
        })
        .expect("run start");
    store
}

fn stream_request(proxy: &ProxyServer, token: &str) -> HttpRequest {
    let body = Json::object(vec![
        ("model", Json::string("cloud-model")),
        ("stream", Json::from(true)),
        (
            "messages",
            Json::Array(vec![Json::object(vec![
                ("role", Json::string("user")),
                ("content", Json::string("hi")),
            ])]),
        ),
    ]);
    HttpRequest {
        method: "POST".to_string(),
        url: format!("{}/chat/completions", proxy.base_url()),
        headers: vec![
            ("Content-Type".to_string(), "application/json".to_string()),
            ("Authorization".to_string(), format!("Bearer {token}")),
        ],
        body: Some(body.to_string()),
    }
}

fn proxy_fixture(name: &str, upstream: &str) -> (TestDir, Arc<Store>, ProxyServer, String) {
    let dir = TestDir::new(name);
    let app_data = dir.app_data();
    let provider = provider_record(
        "test",
        ProviderKind::OpenAi,
        &format!("{upstream}/v1"),
        "env:STREAM_KEY",
        vec![model(
            "cloud-model",
            Tier::Balanced,
            100_000,
            0.000001,
            0.000002,
            &[],
            &["none"],
        )],
    );
    setup(
        &app_data,
        vec![provider],
        router_config(&["test"], default_rules(), BTreeMap::new()),
    );
    let store = seed_run(&app_data);
    let credentials = Arc::new(MemoryCredentials::new().with("env:STREAM_KEY", "stream-secret"));
    let attribution = Arc::new(ProxyAttribution::new());
    attribution.set("run-stream", "default");
    let token = attribution
        .mint(hutch_daemon::provider::proxy::Principal::Agent(
            "default".to_string(),
        ))
        .expect("proxy token");
    let proxy = ProxyServer::start(
        app_data,
        Arc::clone(&store),
        Arc::new(SystemHttp),
        credentials,
        attribution,
        None,
    )
    .expect("proxy");
    (dir, store, proxy, token)
}

#[test]
fn streamed_provider_tokens_reach_the_proxy_caller_before_completion() {
    let gate = Arc::new(Gate::new());
    let upstream = streaming_upstream(Arc::clone(&gate));
    let (_dir, _store, proxy, token) = proxy_fixture("proxy-stream", &upstream);
    let request = stream_request(&proxy, &token);
    let started = Instant::now();
    let seen = Arc::new(Mutex::new(Vec::<String>::new()));
    let callback_seen = Arc::clone(&seen);
    let gate_callback = Arc::clone(&gate);
    let mut on_event = |status: Option<u16>, bytes: &[u8]| {
        if status.is_none() && !bytes.is_empty() {
            let text = String::from_utf8_lossy(bytes).into_owned();
            if text.contains("FIRST") {
                gate_callback.release();
            }
            callback_seen.lock().expect("seen").push(text);
        }
    };
    let response = SystemHttp
        .send_stream(&request, &mut on_event)
        .expect("proxy stream");
    let elapsed = started.elapsed();
    assert_eq!(response.status, 200);
    assert!(
        !gate.timed_out.load(Ordering::SeqCst),
        "first token was buffered until upstream completion"
    );
    assert!(elapsed < Duration::from_secs(2), "{elapsed:?}");
    assert!(response.body.contains("FIRST") && response.body.contains("SECOND"));
    assert!(!seen.lock().expect("seen").is_empty());
}
