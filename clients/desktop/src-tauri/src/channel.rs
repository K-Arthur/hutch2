use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(2);
const READ_CACHE_TTL: Duration = Duration::from_secs(2);
static REQUEST_COUNTER: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug)]
pub struct Problem {
    pub status: u16,
    pub code: String,
    pub message: String,
    pub retryable: bool,
    pub details: Option<Value>,
}

impl Problem {
    pub(crate) fn new(status: u16, code: &str, message: impl Into<String>) -> Self {
        Self {
            status,
            code: code.to_string(),
            message: message.into(),
            retryable: false,
            details: None,
        }
    }

    pub fn to_json(&self) -> Value {
        json!({
            "status": self.status,
            "code": self.code,
            "message": self.message,
            "retryable": self.retryable,
            "details": self.details,
        })
    }

    pub fn text(&self) -> String {
        format!("{}: {}", self.status, self.message)
    }
}

struct CachedRead {
    value: Value,
    at: Instant,
}

#[derive(Clone)]
pub struct DaemonClient {
    base: String,
    token: String,
    cache: Arc<Mutex<HashMap<String, CachedRead>>>,
    /// Bumped whenever the shared read cache is invalidated, so derived
    /// (computed) caches can follow the same freshness rule as raw reads.
    generation: Arc<AtomicU64>,
}

impl DaemonClient {
    pub fn new(base: impl Into<String>, token: impl Into<String>) -> Self {
        let base = base.into();
        let base = if base.starts_with("http://") {
            base
        } else {
            format!("http://{base}")
        };
        Self {
            base,
            token: token.into(),
            cache: Arc::new(Mutex::new(HashMap::new())),
            generation: Arc::new(AtomicU64::new(0)),
        }
    }

    pub fn cache_generation(&self) -> u64 {
        self.generation.load(Ordering::Relaxed)
    }

    pub fn base_url(&self) -> &str {
        &self.base
    }

    pub fn status(&self) -> Result<Value, String> {
        self.get_cached("/v1/daemon/status", Duration::from_secs(2))
    }

    pub fn get(&self, path: &str, timeout: Duration) -> Result<Value, String> {
        self.request("GET", path, None, timeout)
    }

    /// Returns a recent GET response for the same path when one was fetched
    /// within the read-cache window, so screens sharing one load do not repeat
    /// the same daemon reads. Writes invalidate the whole cache immediately.
    pub fn get_cached(&self, path: &str, timeout: Duration) -> Result<Value, String> {
        if let Ok(cache) = self.cache.lock()
            && let Some(entry) = cache.get(path)
            && entry.at.elapsed() < READ_CACHE_TTL
        {
            return Ok(entry.value.clone());
        }
        let value = self.get(path, timeout)?;
        if let Ok(mut cache) = self.cache.lock() {
            cache.retain(|_, entry| entry.at.elapsed() < READ_CACHE_TTL);
            if cache.len() >= 64 {
                cache.clear();
            }
            cache.insert(
                path.to_string(),
                CachedRead {
                    value: value.clone(),
                    at: Instant::now(),
                },
            );
        }
        Ok(value)
    }

    /// Clears all cached GET responses so the next read sees daemon state
    /// after a write, presence event or idle wakeup.
    pub fn invalidate_cache(&self) {
        self.generation.fetch_add(1, Ordering::Relaxed);
        if let Ok(mut cache) = self.cache.lock() {
            cache.clear();
        }
    }

    pub fn post(
        &self,
        path: &str,
        body: Option<&Value>,
        timeout: Duration,
    ) -> Result<Value, String> {
        self.request("POST", path, body, timeout)
    }

    pub fn request(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
        timeout: Duration,
    ) -> Result<Value, String> {
        self.request_problem(method, path, body, timeout)
            .map_err(|problem| problem.text())
    }

    pub fn request_problem(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
        timeout: Duration,
    ) -> Result<Value, Problem> {
        self.request_keyed(method, path, body, timeout, None)
    }

    /// A request with the caller's Idempotency-Key, so a retry of the same
    /// action replays the daemon's first answer instead of acting twice.
    pub fn request_keyed(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
        timeout: Duration,
        key: Option<&str>,
    ) -> Result<Value, Problem> {
        let (host, port) = self
            .address()
            .map_err(|message| Problem::new(0, "bad_daemon_url", message))?;
        let mut stream = connect(&host, port, timeout)
            .map_err(|message| Problem::new(0, "connect_failed", message))?;
        stream
            .set_read_timeout(Some(timeout))
            .map_err(|error| Problem::new(0, "io_error", error.to_string()))?;
        let body = body.map(|value| value.to_string()).unwrap_or_default();
        let request = format!(
            "{method} {path} HTTP/1.1\r\nHost: {host}:{port}\r\nAuthorization: Bearer {}\r\nIdempotency-Key: {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            self.token,
            key.map(str::to_string).unwrap_or_else(request_key),
            body.len()
        );
        stream
            .write_all(request.as_bytes())
            .map_err(|error| Problem::new(0, "io_error", error.to_string()))?;
        let mut response = String::new();
        let read = stream
            .read_to_string(&mut response)
            .map_err(|error| Problem::new(0, "io_error", error.to_string()));
        if method != "GET" {
            self.invalidate_cache();
        }
        read?;
        parse_response(&response)
    }

    /// Raw GET returning the content type and body bytes, for binary routes
    /// like a computer approval picture. Non-2xx answers keep their problem.
    pub fn get_bytes(&self, path: &str, timeout: Duration) -> Result<(String, Vec<u8>), Problem> {
        let (host, port) = self
            .address()
            .map_err(|message| Problem::new(0, "bad_daemon_url", message))?;
        let mut stream = connect(&host, port, timeout)
            .map_err(|message| Problem::new(0, "connect_failed", message))?;
        stream
            .set_read_timeout(Some(timeout))
            .map_err(|error| Problem::new(0, "io_error", error.to_string()))?;
        let request = format!(
            "GET {path} HTTP/1.1\r\nHost: {host}:{port}\r\nAuthorization: Bearer {}\r\nConnection: close\r\n\r\n",
            self.token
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

    pub fn connect_stream(&self, path: &str) -> Result<TcpStream, String> {
        let (host, port) = self.address()?;
        let mut stream = connect(&host, port, CONNECT_TIMEOUT)?;
        stream
            .set_read_timeout(Some(Duration::from_secs(1)))
            .map_err(|error| error.to_string())?;
        let request = format!(
            "GET {path} HTTP/1.1\r\nHost: {host}:{port}\r\nAuthorization: Bearer {}\r\nAccept: text/event-stream\r\nConnection: close\r\n\r\n",
            self.token
        );
        stream
            .write_all(request.as_bytes())
            .map_err(|error| error.to_string())?;
        Ok(stream)
    }

    fn address(&self) -> Result<(String, u16), String> {
        let rest = self
            .base
            .strip_prefix("http://")
            .ok_or_else(|| "the daemon URL must be http:// on loopback".to_string())?;
        let (host, port) = match rest.rsplit_once(':') {
            Some((host, port)) => (
                host.to_string(),
                port.parse::<u16>()
                    .map_err(|_| format!("invalid daemon port: {port}"))?,
            ),
            None => (rest.to_string(), 8787),
        };
        if host.is_empty() {
            return Err("the daemon URL has no host".to_string());
        }
        Ok((host, port))
    }
}

fn request_key() -> String {
    format!(
        "{}-{}-{}",
        std::process::id(),
        now_millis(),
        REQUEST_COUNTER.fetch_add(1, Ordering::Relaxed)
    )
}

fn now_millis() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or(0)
}

fn connect(host: &str, port: u16, timeout: Duration) -> Result<TcpStream, String> {
    let mut addresses = (host, port)
        .to_socket_addrs()
        .map_err(|error| format!("cannot resolve {host}:{port}: {error}"))?;
    let address = addresses
        .next()
        .ok_or_else(|| format!("no address for {host}:{port}"))?;
    TcpStream::connect_timeout(&address, timeout)
        .map_err(|error| format!("cannot connect to {host}:{port}: {error}"))
}

fn parse_response(response: &str) -> Result<Value, Problem> {
    let (head, body) = response
        .split_once("\r\n\r\n")
        .ok_or_else(|| Problem::new(0, "bad_response", "the daemon sent no HTTP body"))?;
    let status = head
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .ok_or_else(|| Problem::new(0, "bad_response", "the daemon sent no HTTP status"))?;
    let value: Value = if body.trim().is_empty() {
        Value::Null
    } else {
        serde_json::from_str(body).map_err(|error| {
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

fn parse_bytes_response(response: &[u8]) -> Result<(String, Vec<u8>), Problem> {
    super::channel_bytes::parse_response(response)
}

pub(crate) fn problem_from_body(status: u16, value: &Value) -> Problem {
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
        details: value.get("details").cloned().filter(|item| !item.is_null()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn cached_reads_reuse_a_response_until_a_write_invalidates_the_cache() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("listener");
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let mut served = 0;
            while served < 2 {
                let (mut stream, _) = listener.accept().expect("accept");
                let mut buffer = [0u8; 1024];
                let _ = stream.read(&mut buffer);
                let body = format!("{{\"served\":{}}}", served + 1);
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = stream.write_all(response.as_bytes());
                served += 1;
            }
            served
        });
        let client = DaemonClient::new(format!("http://127.0.0.1:{port}"), "token");
        let first = client
            .get_cached("/v1/bots", Duration::from_secs(2))
            .expect("first");
        let second = client
            .get_cached("/v1/bots", Duration::from_secs(2))
            .expect("cached");
        assert_eq!(first["served"], 1);
        assert_eq!(second["served"], 1);
        client.invalidate_cache();
        let third = client
            .get_cached("/v1/bots", Duration::from_secs(2))
            .expect("after write");
        assert_eq!(third["served"], 2);
        assert_eq!(server.join().expect("server"), 2);
    }
}
