use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use hutch_daemon::json::{self, Json};

const PNG_1X1: &str =
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAusB9Y9Zk9sAAAAASUVORK5CYII=";

pub struct Captured {
    pub method: String,
    pub path: String,
    pub headers: Vec<(String, String)>,
    pub body: String,
}
pub struct MockHttp {
    addr: SocketAddr,
    stop: Arc<AtomicBool>,
    requests: Arc<Mutex<Vec<Captured>>>,
    sse_streams: Arc<Mutex<Vec<TcpStream>>>,
    thread: Option<JoinHandle<()>>,
}
impl MockHttp {
    pub fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        listener.set_nonblocking(true).expect("nonblocking");
        let addr = listener.local_addr().expect("addr");
        let stop = Arc::new(AtomicBool::new(false));
        let requests = Arc::new(Mutex::new(Vec::new()));
        let sse_streams = Arc::new(Mutex::new(Vec::new()));
        let thread = {
            let stop = Arc::clone(&stop);
            let requests = Arc::clone(&requests);
            let sse_streams = Arc::clone(&sse_streams);
            std::thread::spawn(move || accept_loop(listener, stop, requests, sse_streams))
        };
        Self {
            addr,
            stop,
            requests,
            sse_streams,
            thread: Some(thread),
        }
    }
    pub fn url(&self, path: &str) -> String {
        format!("http://{}{path}", self.addr)
    }
    pub fn requests(&self) -> Vec<Captured> {
        self.requests
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .iter()
            .map(|item| Captured {
                method: item.method.clone(),
                path: item.path.clone(),
                headers: item.headers.clone(),
                body: item.body.clone(),
            })
            .collect()
    }
}
impl Drop for MockHttp {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        self.sse_streams
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clear();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
fn accept_loop(
    listener: TcpListener,
    stop: Arc<AtomicBool>,
    requests: Arc<Mutex<Vec<Captured>>>,
    sse_streams: Arc<Mutex<Vec<TcpStream>>>,
) {
    while !stop.load(Ordering::SeqCst) {
        match listener.accept() {
            Ok((stream, _)) => {
                let requests = Arc::clone(&requests);
                let sse_streams = Arc::clone(&sse_streams);
                std::thread::spawn(move || handle(stream, requests, sse_streams));
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(_) => break,
        }
    }
}
struct ParsedRequest {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: String,
}
fn read_request(stream: &mut TcpStream) -> Option<ParsedRequest> {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let mut reader = BufReader::new(stream.try_clone().ok()?);
    let mut line = String::new();
    if reader.read_line(&mut line).ok()? == 0 {
        return None;
    }
    let mut parts = line.split_whitespace();
    let method = parts.next()?.to_string();
    let path = parts.next()?.to_string();
    let mut headers = Vec::new();
    let mut length = 0usize;
    loop {
        let mut header = String::new();
        if reader.read_line(&mut header).ok()? == 0 {
            break;
        }
        let header = header.trim_end_matches(['\r', '\n']);
        if header.is_empty() {
            break;
        }
        if let Some((name, value)) = header.split_once(':') {
            let value = value.trim().to_string();
            if name.eq_ignore_ascii_case("content-length") {
                length = value.parse().unwrap_or(0);
            }
            headers.push((name.trim().to_string(), value));
        }
    }
    let mut body = vec![0u8; length];
    if length > 0 {
        reader.read_exact(&mut body).ok()?;
    }
    Some(ParsedRequest {
        method,
        path,
        headers,
        body: String::from_utf8_lossy(&body).to_string(),
    })
}
fn handle(
    mut stream: TcpStream,
    requests: Arc<Mutex<Vec<Captured>>>,
    sse_streams: Arc<Mutex<Vec<TcpStream>>>,
) {
    let Some(request) = read_request(&mut stream) else {
        return;
    };
    requests
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .push(Captured {
            method: request.method.clone(),
            path: request.path.clone(),
            headers: request.headers.clone(),
            body: request.body.clone(),
        });
    if request.method == "GET" && request.path.starts_with("/sse") {
        handle_sse_get(stream, sse_streams, &request.path);
        return;
    }
    let parsed = json::parse(request.body.trim()).ok();
    let response = parsed.as_ref().and_then(rpc_response);
    if request.path.starts_with("/messages") {
        if let Some(response) = response {
            let event = format!("data: {}\r\n\r\n", response);
            for stream in sse_streams
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .iter_mut()
            {
                let _ = stream.write_all(event.as_bytes());
                let _ = stream.flush();
            }
        }
        let ack = "HTTP/1.1 202 Accepted\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        let _ = stream.write_all(ack.as_bytes());
        return;
    }
    let body = response.map(|value| value.to_string()).unwrap_or_default();
    let extra = if body.contains("serverInfo") {
        "Mcp-Session-Id: session-1\r\n"
    } else {
        ""
    };
    let response = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(response.as_bytes());
    let _ = stream.flush();
}

/// `GET /sse?endpoint=<value>` announces `<value>` as the message endpoint, so
/// a test can make the server point the client somewhere else.
fn handle_sse_get(mut stream: TcpStream, sse_streams: Arc<Mutex<Vec<TcpStream>>>, path: &str) {
    let endpoint = path
        .split_once("?endpoint=")
        .map(|(_, value)| value.to_string())
        .unwrap_or_else(|| "/messages".to_string());
    let head =
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: keep-alive\r\n\r\n";
    let _ = stream.write_all(head.as_bytes());
    let writer = stream.try_clone();
    sse_streams
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .push(stream);
    if let Ok(mut writer) = writer {
        let event = format!("event: endpoint\ndata: {endpoint}\r\n\r\n");
        let _ = writer.write_all(event.as_bytes());
        let _ = writer.flush();
    }
}

fn rpc_response(message: &Json) -> Option<Json> {
    let id = message.get("id").cloned()?;
    let method = message.get("method").and_then(Json::as_str).unwrap_or("");
    let result = match method {
        "initialize" => Json::object(vec![
            ("protocolVersion", Json::string("2024-11-05")),
            (
                "capabilities",
                Json::object(vec![("tools", Json::object(vec![]))]),
            ),
            (
                "serverInfo",
                Json::object(vec![
                    ("name", Json::string("mock-http")),
                    ("version", Json::string("1.0")),
                ]),
            ),
        ]),
        "tools/list" => Json::object(vec![(
            "tools",
            Json::Array(vec![
                Json::object(vec![
                    ("name", Json::string("echo")),
                    ("description", Json::string("Echo a key")),
                    (
                        "inputSchema",
                        Json::object(vec![("type", Json::string("object"))]),
                    ),
                ]),
                Json::object(vec![
                    ("name", Json::string("snapshot_http")),
                    ("description", Json::string("Image over HTTP")),
                    (
                        "inputSchema",
                        Json::object(vec![("type", Json::string("object"))]),
                    ),
                ]),
            ]),
        )]),
        "tools/call" => tool_result(message),
        other => {
            return Some(Json::object(vec![
                ("jsonrpc", Json::string("2.0")),
                ("id", id),
                (
                    "error",
                    Json::object(vec![
                        ("code", Json::from(-32601)),
                        ("message", Json::string(format!("unknown {other}"))),
                    ]),
                ),
            ]));
        }
    };
    Some(Json::object(vec![
        ("jsonrpc", Json::string("2.0")),
        ("id", id),
        ("result", result),
    ]))
}
fn tool_result(message: &Json) -> Json {
    let params = message.get("params").cloned().unwrap_or(Json::Null);
    let name = params.get("name").and_then(Json::as_str).unwrap_or("");
    let key = params
        .get("arguments")
        .and_then(|args| args.get("key"))
        .and_then(Json::as_str)
        .unwrap_or("");
    if name == "snapshot_http" {
        return Json::object(vec![
            (
                "content",
                Json::Array(vec![
                    Json::object(vec![
                        ("type", Json::string("text")),
                        ("text", Json::string("http frame")),
                    ]),
                    Json::object(vec![
                        ("type", Json::string("image")),
                        ("mimeType", Json::string("image/png")),
                        ("data", Json::string(PNG_1X1)),
                    ]),
                ]),
            ),
            ("isError", Json::from(false)),
        ]);
    }
    Json::object(vec![
        (
            "content",
            Json::Array(vec![Json::object(vec![
                ("type", Json::string("text")),
                ("text", Json::string(format!("echo:{key}"))),
            ])]),
        ),
        ("isError", Json::from(false)),
    ])
}
