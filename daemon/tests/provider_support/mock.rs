use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use hutch_daemon::json::{self, Json};

#[derive(Clone, Debug)]
pub struct MockRequest {
    pub method: String,
    pub path: String,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl MockRequest {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    pub fn json(&self) -> Json {
        json::parse(&self.body).expect("mock request JSON")
    }
}

pub struct MockResponse {
    pub status: u16,
    pub body: String,
}

impl MockResponse {
    pub fn json(body: Json) -> Self {
        Self {
            status: 200,
            body: body.to_string(),
        }
    }

    pub fn status(status: u16, body: Json) -> Self {
        Self {
            status,
            body: body.to_string(),
        }
    }
}

pub type Handler = Arc<dyn Fn(&MockRequest) -> MockResponse + Send + Sync>;

pub struct MockServer {
    url: String,
    requests: Arc<Mutex<Vec<MockRequest>>>,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl MockServer {
    pub fn start(handler: Handler) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock");
        listener.set_nonblocking(true).expect("nonblocking");
        let port = listener.local_addr().expect("addr").port();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let thread_requests = Arc::clone(&requests);
        let thread_stop = Arc::clone(&stop);
        let handle = thread::spawn(move || {
            while !thread_stop.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        if let Some(request) = read_request(&stream) {
                            thread_requests
                                .lock()
                                .expect("requests")
                                .push(request.clone());
                            let response = handler(&request);
                            let _ = write_response(&stream, response);
                        }
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });
        Self {
            url: format!("http://127.0.0.1:{port}"),
            requests,
            stop,
            handle: Some(handle),
        }
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    pub fn requests(&self) -> Vec<MockRequest> {
        self.requests.lock().expect("requests").clone()
    }
}

impl Drop for MockServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(handle) = self.handle.take() {
            let _ = TcpStream::connect(self.url.trim_start_matches("http://"));
            let _ = handle.join();
        }
    }
}

fn read_request(stream: &TcpStream) -> Option<MockRequest> {
    stream.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
    let mut reader = BufReader::new(stream.try_clone().ok()?);
    let mut line = String::new();
    if reader.read_line(&mut line).ok()? == 0 {
        return None;
    }
    let mut parts = line.split_whitespace();
    let method = parts.next()?.to_string();
    let path = parts.next()?.to_string();
    let mut headers = Vec::new();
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
            headers.push((name.trim().to_string(), value.trim().to_string()));
        }
    }
    let length = headers
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
        .and_then(|(_, value)| value.parse::<usize>().ok())
        .unwrap_or(0);
    let mut body = vec![0u8; length];
    if length > 0 {
        reader.read_exact(&mut body).ok()?;
    }
    Some(MockRequest {
        method,
        path,
        headers,
        body: String::from_utf8_lossy(&body).to_string(),
    })
}

fn write_response(stream: &TcpStream, response: MockResponse) -> std::io::Result<()> {
    let mut writer = stream;
    write!(
        writer,
        "HTTP/1.1 {} Mock\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        response.status,
        response.body.len(),
        response.body
    )?;
    writer.flush()
}

pub fn endpoints_body(provider: &str, prompt: f64, completion: f64, cache: f64) -> Json {
    Json::object(vec![(
        "data",
        Json::object(vec![(
            "endpoints",
            Json::Array(vec![Json::object(vec![
                ("provider_name", Json::string(provider)),
                (
                    "pricing",
                    Json::object(vec![
                        ("prompt", Json::from(prompt)),
                        ("completion", Json::from(completion)),
                        ("input_cache_read", Json::from(cache)),
                    ]),
                ),
                ("supports_implicit_caching", Json::from(true)),
            ])]),
        )]),
    )])
}

#[allow(clippy::too_many_arguments)]
pub fn chat_body(
    id: &str,
    model: &str,
    provider: Option<&str>,
    content: &str,
    input: u64,
    output: u64,
    cached: u64,
    cost: Option<f64>,
) -> Json {
    let mut usage = vec![
        ("prompt_tokens".to_string(), Json::from(input)),
        ("completion_tokens".to_string(), Json::from(output)),
        (
            "prompt_tokens_details".to_string(),
            Json::object(vec![("cached_tokens", Json::from(cached))]),
        ),
    ];
    if let Some(cost) = cost {
        usage.push(("cost".to_string(), Json::from(cost)));
    }
    let mut entries = vec![
        ("id".to_string(), Json::string(id)),
        ("model".to_string(), Json::string(model)),
        (
            "choices".to_string(),
            Json::Array(vec![Json::object(vec![(
                "message",
                Json::object(vec![("content", Json::string(content))]),
            )])]),
        ),
        ("usage".to_string(), Json::Object(usage)),
    ];
    if let Some(provider) = provider {
        entries.push(("provider".to_string(), Json::string(provider)));
    }
    Json::Object(entries)
}

pub fn anthropic_body(id: &str, model: &str, content: &str, input: u64, output: u64) -> Json {
    Json::object(vec![
        ("id", Json::string(id)),
        ("model", Json::string(model)),
        (
            "content",
            Json::Array(vec![Json::object(vec![
                ("type", Json::string("text")),
                ("text", Json::string(content)),
            ])]),
        ),
        (
            "usage",
            Json::object(vec![
                ("input_tokens", Json::from(input)),
                ("output_tokens", Json::from(output)),
            ]),
        ),
    ])
}

pub fn error_body(message: &str) -> Json {
    Json::object(vec![(
        "error",
        Json::object(vec![("message", Json::string(message))]),
    )])
}
