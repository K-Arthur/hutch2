//! A one-shot fake daemon for tests: answers each request with the next canned
//! reply and returns what it was asked, so a test can check the exact request.
//! Declared once in `main.rs` under `cfg(test)`; tests use it as `crate::daemon_mock`.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::thread::JoinHandle;
use std::time::Duration;

use crate::channel::DaemonClient;

/// (request line, body) for each request served, in order.
pub type Seen = Vec<(String, String)>;

pub fn serve(replies: Vec<(u16, String)>) -> (DaemonClient, JoinHandle<Seen>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("listener");
    let port = listener.local_addr().expect("addr").port();
    let handle = std::thread::spawn(move || {
        let mut seen = Vec::new();
        for (status, body) in replies {
            let (mut stream, _) = listener.accept().expect("accept");
            seen.push(read_request(&mut stream));
            let reply = format!(
                "HTTP/1.1 {status} Reply\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(reply.as_bytes());
        }
        seen
    });
    let client = DaemonClient::new(format!("http://127.0.0.1:{port}"), "token");
    (client, handle)
}

/// Like `serve`, but answers by request path instead of by order, for code
/// that makes several reads whose order is not part of what is being tested.
/// A route is a path, or `"METHOD /path"` to answer only that method.
/// Serves exactly `requests` requests; an unknown path gets a 404 problem.
pub fn serve_by_path(
    routes: Vec<(&'static str, u16, String)>,
    requests: usize,
) -> (DaemonClient, JoinHandle<Seen>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("listener");
    let port = listener.local_addr().expect("addr").port();
    let handle = std::thread::spawn(move || {
        let mut seen = Vec::new();
        for _ in 0..requests {
            let (mut stream, _) = listener.accept().expect("accept");
            let request = read_request(&mut stream);
            let mut parts = request.0.split_whitespace();
            let method = parts.next().unwrap_or("");
            let path = parts.next().unwrap_or("").to_string();
            let with_method = format!("{method} {path}");
            let (status, body) = routes
                .iter()
                .find(|(route, _, _)| *route == with_method || *route == path)
                .map(|(_, status, body)| (*status, body.clone()))
                .unwrap_or((
                    404,
                    r#"{"code":"not_found","message":"no such route"}"#.to_string(),
                ));
            seen.push(request);
            let reply = format!(
                "HTTP/1.1 {status} Reply\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(reply.as_bytes());
        }
        seen
    });
    let client = DaemonClient::new(format!("http://127.0.0.1:{port}"), "token");
    (client, handle)
}

fn read_request(stream: &mut TcpStream) -> (String, String) {
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .expect("timeout");
    let mut raw = Vec::new();
    let mut chunk = [0u8; 2048];
    loop {
        let read = stream.read(&mut chunk).unwrap_or(0);
        raw.extend_from_slice(&chunk[..read]);
        let text = String::from_utf8_lossy(&raw).to_string();
        if let Some((head, body)) = text.split_once("\r\n\r\n") {
            let wanted = head
                .lines()
                .find_map(|l| {
                    l.to_ascii_lowercase()
                        .strip_prefix("content-length:")
                        .map(str::to_string)
                })
                .and_then(|n| n.trim().parse::<usize>().ok())
                .unwrap_or(0);
            if body.len() >= wanted || read == 0 {
                let line = head.lines().next().unwrap_or("").to_string();
                return (line, body.to_string());
            }
        } else if read == 0 {
            return (String::new(), text);
        }
    }
}

/// A daemon `FeedInstructions` body; `versions` newest first.
pub fn snapshot(content: &str, versions: &[&str]) -> String {
    let listed: Vec<serde_json::Value> = versions
        .iter()
        .map(|id| serde_json::json!({"id": id, "label": "Saved", "saved_at": "2026-12-23T07:00:00Z"}))
        .collect();
    serde_json::json!({
        "exists": true, "content": content,
        "updated_at": "2026-12-23T07:00:00Z", "versions": listed,
    })
    .to_string()
}

pub fn empty() -> String {
    r#"{"exists":false,"content":"","updated_at":null,"versions":[]}"#.to_string()
}

pub fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("hutch-test-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("scratch dir");
    dir
}
