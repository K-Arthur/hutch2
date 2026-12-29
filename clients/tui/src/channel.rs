use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::Value;

use crate::model::Problem;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(2);
const MAX_HEADER_BYTES: usize = 64 * 1024;
static REQUEST_COUNTER: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug)]
pub struct DaemonClient {
    host: String,
    port: u16,
    token: String,
}

impl DaemonClient {
    pub fn from_url(url: &str, token: impl Into<String>) -> Result<Self, Problem> {
        let trimmed = url.trim();
        let rest = trimmed.strip_prefix("http://").ok_or_else(|| {
            Problem::new(
                0,
                "bad_daemon_url",
                "the daemon URL must be http:// on loopback",
            )
        })?;
        let rest = rest.trim_end_matches('/');
        let (host, port) = match rest.rsplit_once(':') {
            Some((host, port)) => (
                host.to_string(),
                port.parse::<u16>().map_err(|_| {
                    Problem::new(0, "bad_daemon_url", format!("invalid daemon port: {port}"))
                })?,
            ),
            None => (rest.to_string(), 8787),
        };
        if host.is_empty() {
            return Err(Problem::new(
                0,
                "bad_daemon_url",
                "the daemon URL has no host",
            ));
        }
        Ok(Self {
            host,
            port,
            token: token.into(),
        })
    }

    pub fn new(host: impl Into<String>, port: u16, token: impl Into<String>) -> Self {
        Self {
            host: host.into(),
            port,
            token: token.into(),
        }
    }

    pub fn get(&self, path: &str, timeout: Duration) -> Result<Value, Problem> {
        self.request("GET", path, None, timeout)
    }

    pub fn post(
        &self,
        path: &str,
        body: Option<&Value>,
        timeout: Duration,
    ) -> Result<Value, Problem> {
        self.request("POST", path, body, timeout)
    }

    pub fn patch(
        &self,
        path: &str,
        body: Option<&Value>,
        timeout: Duration,
    ) -> Result<Value, Problem> {
        self.request("PATCH", path, body, timeout)
    }

    pub fn put(
        &self,
        path: &str,
        body: Option<&Value>,
        timeout: Duration,
    ) -> Result<Value, Problem> {
        self.request("PUT", path, body, timeout)
    }

    pub fn post_keyed(
        &self,
        path: &str,
        body: Option<&Value>,
        timeout: Duration,
        key: &str,
    ) -> Result<Value, Problem> {
        self.request_with_key("POST", path, body, timeout, Some(key))
    }

    pub fn patch_keyed(
        &self,
        path: &str,
        body: Option<&Value>,
        timeout: Duration,
        key: &str,
    ) -> Result<Value, Problem> {
        self.request_with_key("PATCH", path, body, timeout, Some(key))
    }

    pub fn put_keyed(
        &self,
        path: &str,
        body: Option<&Value>,
        timeout: Duration,
        key: &str,
    ) -> Result<Value, Problem> {
        self.request_with_key("PUT", path, body, timeout, Some(key))
    }

    pub fn request(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
        timeout: Duration,
    ) -> Result<Value, Problem> {
        self.request_with_key(method, path, body, timeout, None)
    }

    pub fn request_with_key(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
        timeout: Duration,
        key: Option<&str>,
    ) -> Result<Value, Problem> {
        let mut stream = self.connect(timeout)?;
        stream
            .set_read_timeout(Some(timeout))
            .map_err(|error| Problem::new(0, "io_error", error.to_string()))?;
        let body_text = body.map(Value::to_string).unwrap_or_default();
        let key = key.map(str::to_string).unwrap_or_else(request_key);
        let request = format!(
            "{method} {path} HTTP/1.1\r\nHost: {}:{}\r\nAuthorization: Bearer {}\r\nIdempotency-Key: {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body_text}",
            self.host,
            self.port,
            self.token,
            key,
            body_text.len()
        );
        stream
            .write_all(request.as_bytes())
            .map_err(|error| Problem::new(0, "io_error", error.to_string()))?;
        let mut response = Vec::new();
        stream
            .read_to_end(&mut response)
            .map_err(|error| Problem::new(0, "io_error", error.to_string()))?;
        parse_http_response(&response)
    }

    /// Raw GET for a binary route such as a computer approval picture.
    pub fn get_bytes(&self, path: &str, timeout: Duration) -> Result<(String, Vec<u8>), Problem> {
        if !path.starts_with('/') || path.contains('\r') || path.contains('\n') {
            return Err(Problem::new(0, "bad_request", "daemon path is malformed"));
        }
        let mut stream = self.connect(timeout)?;
        stream
            .set_read_timeout(Some(timeout))
            .map_err(|error| Problem::new(0, "io_error", error.to_string()))?;
        let request = format!(
            "GET {path} HTTP/1.1\r\nHost: {}:{}\r\nAuthorization: Bearer {}\r\nConnection: close\r\n\r\n",
            self.host, self.port, self.token
        );
        stream
            .write_all(request.as_bytes())
            .map_err(|error| Problem::new(0, "io_error", error.to_string()))?;
        let mut response = Vec::new();
        stream
            .read_to_end(&mut response)
            .map_err(|error| Problem::new(0, "io_error", error.to_string()))?;
        parse_bytes_response(&response)
    }

    pub fn connect_stream(&self, path: &str, timeout: Duration) -> Result<TcpStream, Problem> {
        let mut stream = self.connect(timeout)?;
        stream
            .set_read_timeout(Some(timeout))
            .map_err(|error| Problem::new(0, "io_error", error.to_string()))?;
        let request = format!(
            "GET {path} HTTP/1.1\r\nHost: {}:{}\r\nAuthorization: Bearer {}\r\nAccept: text/event-stream\r\nConnection: close\r\n\r\n",
            self.host, self.port, self.token
        );
        stream
            .write_all(request.as_bytes())
            .map_err(|error| Problem::new(0, "io_error", error.to_string()))?;
        let mut head = Vec::new();
        let mut byte = [0u8; 1];
        while !head.ends_with(b"\r\n\r\n") {
            let read = stream
                .read(&mut byte)
                .map_err(|error| Problem::new(0, "io_error", error.to_string()))?;
            if read == 0 {
                return Err(Problem::new(
                    0,
                    "bad_response",
                    "the daemon closed the stream handshake",
                ));
            }
            head.push(byte[0]);
            if head.len() > MAX_HEADER_BYTES {
                return Err(Problem::new(
                    0,
                    "bad_response",
                    "the daemon sent oversized headers",
                ));
            }
        }
        let head_text = String::from_utf8_lossy(&head);
        let status = parse_status(&head_text)?;
        if status != 200 {
            return Err(Problem::new(
                status,
                "http_error",
                format!("the stream answered {status}"),
            ));
        }
        stream
            .set_read_timeout(Some(Duration::from_millis(250)))
            .map_err(|error| Problem::new(0, "io_error", error.to_string()))?;
        Ok(stream)
    }

    fn connect(&self, timeout: Duration) -> Result<TcpStream, Problem> {
        let mut addresses = (self.host.as_str(), self.port)
            .to_socket_addrs()
            .map_err(|error| {
                Problem::new(
                    0,
                    "connect_failed",
                    format!("cannot resolve {}:{}: {error}", self.host, self.port),
                )
            })?;
        let address = addresses.next().ok_or_else(|| {
            Problem::new(
                0,
                "connect_failed",
                format!("no address for {}:{}", self.host, self.port),
            )
        })?;
        TcpStream::connect_timeout(&address, timeout.min(CONNECT_TIMEOUT)).map_err(|error| {
            Problem::new(
                0,
                "connect_failed",
                format!("cannot connect to {}:{}: {error}", self.host, self.port),
            )
        })
    }
}

fn request_key() -> String {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or(0);
    let counter = REQUEST_COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("tui-{}-{millis}-{counter}", std::process::id())
}

fn parse_bytes_response(raw: &[u8]) -> Result<(String, Vec<u8>), Problem> {
    let split = raw
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .ok_or_else(|| Problem::new(0, "bad_response", "the daemon sent no HTTP headers"))?;
    let head = String::from_utf8_lossy(&raw[..split]);
    let status = parse_status(&head)?;
    let body = &raw[split + 4..];
    if status >= 400 {
        let value = serde_json::from_slice::<Value>(body).unwrap_or(Value::Null);
        return Err(problem_from_body(status, &value));
    }
    let content_type = head
        .lines()
        .skip(1)
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.trim()
                .eq_ignore_ascii_case("content-type")
                .then(|| value.trim().to_string())
        })
        .unwrap_or_default();
    Ok((content_type, body.to_vec()))
}

fn parse_http_response(raw: &[u8]) -> Result<Value, Problem> {
    let split = raw
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .ok_or_else(|| Problem::new(0, "bad_response", "the daemon sent no HTTP headers"))?;
    let head = String::from_utf8_lossy(&raw[..split]);
    let status = parse_status(&head)?;
    let body = &raw[split + 4..];
    let value = if body.iter().all(u8::is_ascii_whitespace) {
        Value::Null
    } else {
        serde_json::from_slice::<Value>(body).map_err(|error| {
            Problem::new(
                status,
                "invalid_json",
                format!("the daemon sent invalid JSON: {error}"),
            )
        })?
    };
    if status >= 400 {
        return Err(problem_from_body(status, &value));
    }
    Ok(value)
}

fn parse_status(head: &str) -> Result<u16, Problem> {
    head.lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .ok_or_else(|| Problem::new(0, "bad_response", "the daemon sent no HTTP status"))
}

fn problem_from_body(status: u16, value: &Value) -> Problem {
    Problem {
        status,
        code: value
            .get("code")
            .and_then(Value::as_str)
            .unwrap_or("http_error")
            .to_string(),
        message: value
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("the daemon refused the request")
            .to_string(),
        retryable: value
            .get("retryable")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_success_and_problem_responses() {
        let ok = b"HTTP/1.1 200 OK\r\nContent-Length: 11\r\n\r\n{\"ok\":true}";
        let value = parse_http_response(ok).expect("value");
        assert_eq!(value.get("ok").and_then(Value::as_bool), Some(true));
        let problem = b"HTTP/1.1 409 Conflict\r\nContent-Length: 40\r\n\r\n{\"code\":\"run_active\",\"message\":\"busy\",\"retryable\":false}";
        let error = parse_http_response(problem).expect_err("problem");
        assert_eq!(error.status, 409);
        assert_eq!(error.code, "run_active");
    }

    #[test]
    fn parses_the_daemon_url_and_token_presence() {
        let client = DaemonClient::from_url("http://127.0.0.1:8787/", "secret").expect("client");
        assert_eq!(client.port, 8787);
        assert_eq!(client.host, "127.0.0.1");
        assert_eq!(client.token, "secret");
        assert!(DaemonClient::from_url("https://example.com", "").is_err());
    }
}
