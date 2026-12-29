#![allow(dead_code)]

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use hutch_accounts::http::{Request, Response, ServerHandle};
use hutch_accounts::server::{AccountService, Config};

pub struct RawResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub set_cookies: Vec<String>,
    pub body: String,
}

impl RawResponse {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

pub fn temp_dir(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "hutch-auth-{name}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0)
    ));
    std::fs::create_dir_all(&path).expect("temp dir");
    path
}

pub struct TestServer {
    pub handle: ServerHandle,
    pub port: u16,
    pub dir: PathBuf,
    pub data_file: PathBuf,
    pub mail_file: PathBuf,
    pub clock_file: PathBuf,
}

impl TestServer {
    pub const START_CLOCK: u64 = 1_800_000_000;

    pub fn start(name: &str, configure: impl FnOnce(&mut Config, &PathBuf)) -> Self {
        let dir = temp_dir(name);
        let data_file = dir.join("accounts.json");
        let mail_file = dir.join("mail.txt");
        let clock_file = dir.join("clock");
        std::fs::write(&clock_file, Self::START_CLOCK.to_string()).expect("clock");
        let mut config = Config {
            listen: "127.0.0.1:0".to_string(),
            data_file: data_file.clone(),
            clock_file: Some(clock_file.clone()),
            mail_command: Some(vec![
                "tee".to_string(),
                "-a".to_string(),
                mail_file.display().to_string(),
            ]),
            ..Config::default()
        };
        configure(&mut config, &dir);
        let (handle, _service) = hutch_accounts::serve(config).expect("accounts serve");
        let port = handle.addr().port();
        Self {
            handle,
            port,
            dir,
            data_file,
            mail_file,
            clock_file,
        }
    }

    pub fn now(&self) -> u64 {
        std::fs::read_to_string(&self.clock_file)
            .ok()
            .and_then(|text| text.trim().parse::<u64>().ok())
            .unwrap_or(Self::START_CLOCK)
    }

    pub fn set_clock(&self, value: u64) {
        std::fs::write(&self.clock_file, value.to_string()).expect("clock");
    }

    pub fn advance(&self, seconds: u64) -> u64 {
        let next = self.now().saturating_add(seconds);
        self.set_clock(next);
        next
    }

    pub fn call(
        &self,
        method: &str,
        path: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> RawResponse {
        let host = format!("127.0.0.1:{}", self.port);
        self.call_with_host(&host, method, path, headers, body)
    }

    pub fn call_with_host(
        &self,
        host: &str,
        method: &str,
        path: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> RawResponse {
        call_at(self.port, host, method, path, headers, body)
    }

    pub fn json(
        &self,
        method: &str,
        path: &str,
        headers: &[(String, String)],
        body: Option<&serde_json::Value>,
    ) -> (RawResponse, serde_json::Value) {
        let body = body.map(|value| value.to_string()).unwrap_or_default();
        let response = self.call(method, path, headers, &body);
        let value = serde_json::from_str(&response.body)
            .unwrap_or_else(|_| serde_json::json!({"raw": response.body}));
        (response, value)
    }

    pub fn mail_text(&self) -> String {
        std::fs::read_to_string(&self.mail_file).unwrap_or_default()
    }

    pub fn mail_tokens(&self, path_prefix: &str) -> Vec<String> {
        let text = self.mail_text();
        let marker = format!("{path_prefix}token=");
        let mut tokens = Vec::new();
        let mut rest = text.as_str();
        while let Some(index) = rest.find(&marker) {
            let start = index + marker.len();
            let token: String = rest[start..]
                .chars()
                .take_while(|ch| ch.is_ascii_alphanumeric() || *ch == '-' || *ch == '_')
                .collect();
            if !token.is_empty() {
                tokens.push(token);
            }
            rest = &rest[start..];
        }
        tokens
    }

    pub fn mail_token(&self, path_prefix: &str) -> String {
        self.mail_tokens(path_prefix)
            .pop()
            .expect("mail link token")
    }
}

pub fn parse_response(raw: &[u8]) -> RawResponse {
    let split = raw
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .expect("response head");
    let head = String::from_utf8_lossy(&raw[..split]);
    let body = String::from_utf8_lossy(&raw[split + 4..]).to_string();
    let mut lines = head.split("\r\n");
    let status = lines
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|value| value.parse::<u16>().ok())
        .expect("status");
    let mut headers = Vec::new();
    let mut set_cookies = Vec::new();
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            let name = name.trim().to_string();
            let value = value.trim().to_string();
            if name.eq_ignore_ascii_case("set-cookie") {
                set_cookies.push(value.clone());
            }
            headers.push((name, value));
        }
    }
    RawResponse {
        status,
        headers,
        set_cookies,
        body,
    }
}

pub fn call_at(
    port: u16,
    host: &str,
    method: &str,
    path: &str,
    headers: &[(String, String)],
    body: &str,
) -> RawResponse {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    let _ = stream.set_read_timeout(Some(Duration::from_secs(30)));
    let mut request = format!("{method} {path} HTTP/1.1\r\nHost: {host}\r\n");
    for (name, value) in headers {
        request.push_str(&format!("{name}: {value}\r\n"));
    }
    request.push_str(&format!(
        "Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    ));
    stream.write_all(request.as_bytes()).expect("write");
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).expect("read");
    parse_response(&raw)
}

pub fn cookie_jar(response: &RawResponse, jar: &mut HashMap<String, String>) {
    for cookie in &response.set_cookies {
        let Some((pair, _)) = cookie.split_once(';') else {
            continue;
        };
        let Some((name, value)) = pair.split_once('=') else {
            continue;
        };
        if value.is_empty() || cookie.contains("Max-Age=0") {
            jar.remove(name.trim());
        } else {
            jar.insert(name.trim().to_string(), value.trim().to_string());
        }
    }
}

pub fn cookie_header(jar: &HashMap<String, String>) -> Option<String> {
    if jar.is_empty() {
        return None;
    }
    Some(
        jar.iter()
            .map(|(name, value)| format!("{name}={value}"))
            .collect::<Vec<_>>()
            .join("; "),
    )
}

pub fn form(fields: &[(&str, &str)]) -> String {
    fields
        .iter()
        .map(|(key, value)| format!("{key}={value}"))
        .collect::<Vec<_>>()
        .join("&")
}

pub fn url_encode(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'@' => {
                out.push(byte as char)
            }
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

/// Encode a form where values may contain reserved characters such as `@`.
pub fn safe_form(fields: &[(&str, &str)]) -> String {
    fields
        .iter()
        .map(|(key, value)| format!("{key}={}", url_encode(value)))
        .collect::<Vec<_>>()
        .join("&")
}

pub fn headers_with_cookie(
    jar: &HashMap<String, String>,
    extra: &[(&str, &str)],
) -> Vec<(String, String)> {
    let mut headers: Vec<(String, String)> = extra
        .iter()
        .map(|(name, value)| ((*name).to_string(), value.to_string()))
        .collect();
    headers.push((
        "Content-Type".to_string(),
        "application/x-www-form-urlencoded".to_string(),
    ));
    if let Some(cookie) = cookie_header(jar) {
        headers.push(("Cookie".to_string(), cookie));
    }
    headers
}

pub fn json_headers(
    jar: &HashMap<String, String>,
    extra: &[(&str, &str)],
) -> Vec<(String, String)> {
    let mut headers: Vec<(String, String)> =
        vec![("Content-Type".to_string(), "application/json".to_string())];
    for (name, value) in extra {
        headers.push(((*name).to_string(), value.to_string()));
    }
    if let Some(cookie) = cookie_header(jar) {
        headers.push(("Cookie".to_string(), cookie));
    }
    headers
}

pub fn start_with_service(
    name: &str,
    configure: impl FnOnce(&mut Config, &PathBuf),
) -> (ServerHandle, Arc<AccountService>, u16) {
    let dir = temp_dir(name);
    let mut config = Config {
        listen: "127.0.0.1:0".to_string(),
        data_file: dir.join("accounts.json"),
        ..Config::default()
    };
    configure(&mut config, &dir);
    let service_handler = Arc::new(AccountService::open(&config).expect("service"));
    let handler_service = Arc::clone(&service_handler);
    let handler: hutch_accounts::http::Handler =
        Arc::new(move |request: &Request| handler_service.handle(request));
    let handle = hutch_accounts::http::serve("127.0.0.1:0", handler).expect("serve");
    let port = handle.addr().port();
    (handle, service_handler, port)
}

#[allow(dead_code)]
fn _keep_response_type(_: Response) {}
