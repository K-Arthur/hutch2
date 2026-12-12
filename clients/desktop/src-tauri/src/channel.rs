use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

use serde_json::Value;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Clone)]
pub struct DaemonClient {
    base: String,
    token: String,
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
        }
    }

    pub fn status(&self) -> Result<Value, String> {
        self.get("/v1/daemon/status", Duration::from_secs(2))
    }

    pub fn get(&self, path: &str, timeout: Duration) -> Result<Value, String> {
        self.request("GET", path, None, timeout)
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
        let (host, port) = self.address()?;
        let mut stream = connect(&host, port, timeout)?;
        stream
            .set_read_timeout(Some(timeout))
            .map_err(|error| error.to_string())?;
        let body = body.map(|value| value.to_string()).unwrap_or_default();
        let request = format!(
            "{method} {path} HTTP/1.1\r\nHost: {host}:{port}\r\nAuthorization: Bearer {}\r\nIdempotency-Key: {}-{}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            self.token,
            std::process::id(),
            now_millis(),
            body.len()
        );
        stream
            .write_all(request.as_bytes())
            .map_err(|error| error.to_string())?;
        let mut response = String::new();
        stream
            .read_to_string(&mut response)
            .map_err(|error| error.to_string())?;
        parse_response(&response)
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

fn parse_response(response: &str) -> Result<Value, String> {
    let (head, body) = response
        .split_once("\r\n\r\n")
        .ok_or_else(|| "the daemon sent no HTTP body".to_string())?;
    let status = head
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .ok_or_else(|| "the daemon sent no HTTP status".to_string())?;
    let value: Value = if body.trim().is_empty() {
        Value::Null
    } else {
        serde_json::from_str(body)
            .map_err(|error| format!("the daemon sent invalid JSON: {error}"))?
    };
    if status >= 400 {
        let message = value
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("the daemon refused the request");
        return Err(format!("{status}: {message}"));
    }
    Ok(value)
}
