//! Loopback HTTP client for the C1 channel over the adb reverse transport.
//!
//! The proof app never reaches a remote host: only `http://127.0.0.1:<port>`
//! or `http://localhost:<port>` is accepted, and no token is logged.

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

const TIMEOUT: Duration = Duration::from_secs(15);
const STREAM_READ_TIMEOUT: Duration = Duration::from_millis(300);
const MAX_RESPONSE_BYTES: u64 = 8 * 1024 * 1024;
static KEY_COUNTER: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DaemonAddress {
    host: String,
    port: u16,
}

impl DaemonAddress {
    pub fn parse(base_url: &str) -> Result<Self, String> {
        let rest = base_url.trim().strip_prefix("http://").ok_or_else(|| {
            "use http://127.0.0.1:<port> (adb reverse is plain loopback)".to_string()
        })?;
        let rest = rest.trim_end_matches('/');
        let (host, port) = rest
            .rsplit_once(':')
            .ok_or_else(|| "the daemon address needs a port".to_string())?;
        if !matches!(host, "127.0.0.1" | "localhost") {
            return Err(
                "the proof transport is loopback only: use 127.0.0.1 or localhost".to_string(),
            );
        }
        let port = port
            .parse::<u16>()
            .map_err(|_| "the daemon port is not a number".to_string())?;
        if port == 0 {
            return Err("the daemon port must be non-zero".to_string());
        }
        Ok(Self {
            host: host.to_string(),
            port,
        })
    }

    fn authority(&self) -> String {
        format!("{}:{}", self.host, self.port)
    }
}

pub struct Response {
    pub status: u16,
    pub body: Value,
}

pub fn request(
    base_url: &str,
    method: &str,
    path: &str,
    bearer: &str,
    headers: &[(&str, &str)],
    body: Option<&Value>,
) -> Result<Response, String> {
    let address = DaemonAddress::parse(base_url)?;
    validate_header_value(bearer)?;
    for (name, value) in headers {
        validate_header_name(name)?;
        validate_header_value(value)?;
    }
    if !path.starts_with('/') {
        return Err("daemon path must start with /".to_string());
    }
    let text = body.map(Value::to_string).unwrap_or_default();
    let mut stream = connect(&address)?;
    write_request(&mut stream, &address, method, path, bearer, headers, &text)?;
    read_response(&mut stream)
}

/// Open the C1 server-sent event stream for one run. The caller owns the
/// socket and reads it incrementally; the bearer token never appears in a URL.
pub fn stream_request(base_url: &str, path: &str, bearer: &str) -> Result<TcpStream, String> {
    let address = DaemonAddress::parse(base_url)?;
    validate_header_value(bearer)?;
    if !path.starts_with('/') || path.contains('\r') || path.contains('\n') {
        return Err("daemon stream path is malformed".to_string());
    }
    let mut stream = connect(&address)?;
    stream
        .set_read_timeout(Some(STREAM_READ_TIMEOUT))
        .map_err(|error| format!("cannot set stream timeout: {error}"))?;
    let text = format!(
        "GET {path} HTTP/1.1\r\nHost: {}\r\nAuthorization: Bearer {bearer}\r\nAccept: text/event-stream\r\nConnection: close\r\n\r\n",
        address.authority()
    );
    stream
        .write_all(text.as_bytes())
        .map_err(|error| format!("cannot open the daemon stream: {error}"))?;
    Ok(stream)
}

/// Parse the pairing payload the desktop shows as a QR code:
/// `hutch-pairing-v1|<loopback base URL>|<session id>|<code>`. The bearer
/// token comes from the transport field and is never part of the payload.
pub fn parse_pairing_payload(payload: &str) -> Result<(String, String, String), String> {
    let parts: Vec<&str> = payload.trim().split('|').collect();
    if parts.len() != 4 || parts[0] != "hutch-pairing-v1" {
        return Err("paste the hutch-pairing-v1 payload from the desktop QR code".to_string());
    }
    let valid = |value: &str| {
        !value.is_empty()
            && value.len() <= 4096
            && !value.chars().any(char::is_control)
            && !value.contains(' ')
    };
    if !parts.iter().skip(1).all(|part| valid(part)) {
        return Err("the pairing payload has an invalid field".to_string());
    }
    DaemonAddress::parse(parts[1])?;
    Ok((
        parts[1].to_string(),
        parts[2].to_string(),
        parts[3].to_string(),
    ))
}

pub fn new_idempotency_key(prefix: &str) -> String {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or(0);
    let counter = KEY_COUNTER.fetch_add(1, Ordering::SeqCst);
    format!("{prefix}-{millis}-{}-{counter}", std::process::id())
}

fn connect(address: &DaemonAddress) -> Result<TcpStream, String> {
    let target = address.authority();
    let socket = target
        .to_socket_addrs()
        .map_err(|error| format!("cannot resolve {target}: {error}"))?
        .next()
        .ok_or_else(|| format!("no address for {target}"))?;
    let stream = TcpStream::connect_timeout(&socket, TIMEOUT)
        .map_err(|error| format!("cannot connect to {target}: {error}"))?;
    stream
        .set_read_timeout(Some(TIMEOUT))
        .map_err(|error| format!("cannot set read timeout: {error}"))?;
    stream
        .set_write_timeout(Some(TIMEOUT))
        .map_err(|error| format!("cannot set write timeout: {error}"))?;
    Ok(stream)
}

fn write_request(
    stream: &mut TcpStream,
    address: &DaemonAddress,
    method: &str,
    path: &str,
    bearer: &str,
    headers: &[(&str, &str)],
    body: &str,
) -> Result<(), String> {
    let mut text = format!(
        "{method} {path} HTTP/1.1\r\nHost: {}\r\nAuthorization: Bearer {bearer}\r\n",
        address.authority()
    );
    for (name, value) in headers {
        text.push_str(name);
        text.push_str(": ");
        text.push_str(value);
        text.push_str("\r\n");
    }
    text.push_str("Content-Type: application/json\r\nContent-Length: ");
    text.push_str(&body.len().to_string());
    text.push_str("\r\nConnection: close\r\n\r\n");
    text.push_str(body);
    stream
        .write_all(text.as_bytes())
        .map_err(|error| format!("cannot send the daemon request: {error}"))
}

fn read_response(stream: &mut TcpStream) -> Result<Response, String> {
    let mut bytes = Vec::new();
    stream
        .take(MAX_RESPONSE_BYTES)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("cannot read the daemon response: {error}"))?;
    let split = bytes
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .ok_or_else(|| "the daemon response has no header terminator".to_string())?;
    let head = String::from_utf8_lossy(&bytes[..split]);
    let status = head
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|value| value.parse::<u16>().ok())
        .ok_or_else(|| "the daemon response has no status".to_string())?;
    let body_bytes = &bytes[split + 4..];
    let body = if body_bytes.is_empty() {
        json!({})
    } else {
        serde_json::from_slice(body_bytes)
            .map_err(|_| "the daemon response is not JSON".to_string())?
    };
    Ok(Response { status, body })
}

fn validate_header_name(name: &str) -> Result<(), String> {
    if name.is_empty()
        || !name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    {
        return Err("header name contains invalid characters".to_string());
    }
    Ok(())
}

fn validate_header_value(value: &str) -> Result<(), String> {
    if value
        .bytes()
        .any(|byte| byte == b'\r' || byte == b'\n' || byte == 0)
    {
        return Err("header value contains a line break".to_string());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::thread;

    #[test]
    fn only_loopback_http_addresses_parse() {
        assert!(DaemonAddress::parse("http://127.0.0.1:8787").is_ok());
        assert!(DaemonAddress::parse("http://localhost:8787/").is_ok());
        assert!(DaemonAddress::parse("https://127.0.0.1:8787").is_err());
        assert!(DaemonAddress::parse("http://192.168.1.5:8787").is_err());
        assert!(DaemonAddress::parse("http://127.0.0.1").is_err());
        assert!(DaemonAddress::parse("http://127.0.0.1:0").is_err());
    }

    #[test]
    fn pairing_payload_is_strict_and_loopback_only() {
        let parsed = parse_pairing_payload(
            "hutch-pairing-v1|http://127.0.0.1:8787|0123456789abcdef|CODE123456",
        )
        .expect("payload");
        assert_eq!(parsed.0, "http://127.0.0.1:8787");
        assert_eq!(parsed.1, "0123456789abcdef");
        assert_eq!(parsed.2, "CODE123456");
        assert!(parse_pairing_payload("wrong|a|b|c").is_err());
        assert!(parse_pairing_payload("hutch-pairing-v1|http://10.0.0.2:8787|a|b").is_err());
        assert!(parse_pairing_payload("hutch-pairing-v1|http://127.0.0.1:8787|a|").is_err());
        assert!(parse_pairing_payload("hutch-pairing-v1|http://127.0.0.1:8787|a|b|c").is_err());
    }

    #[test]
    fn header_line_breaks_are_rejected() {
        assert!(validate_header_value("Bearer\r\nX-Evil: 1").is_err());
        assert!(validate_header_value("phone-token").is_ok());
        assert!(validate_header_name("X-Hutch-Client").is_ok());
        assert!(validate_header_name("Bad Name").is_err());
    }

    #[test]
    fn request_sends_the_bearer_client_header_and_reads_json() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).expect("listener");
        let port = listener.local_addr().expect("addr").port();
        let server = thread::spawn(move || {
            let (mut socket, _) = listener.accept().expect("accept");
            let mut buffer = [0u8; 2048];
            let read = socket.read(&mut buffer).expect("read");
            let request = String::from_utf8_lossy(&buffer[..read]).to_string();
            let reply = "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 11\r\nConnection: close\r\n\r\n{\"ok\":true}";
            socket.write_all(reply.as_bytes()).expect("write");
            request
        });
        let base = format!("http://127.0.0.1:{port}");
        let response = request(
            &base,
            "POST",
            "/v1/push/test",
            "channel-token",
            &[("X-Hutch-Client", "android")],
            Some(&json!({"summary": "Proof #1"})),
        )
        .expect("response");
        assert_eq!(response.status, 200);
        assert_eq!(response.body, json!({"ok": true}));
        let request = server.join().expect("server");
        assert!(request.starts_with("POST /v1/push/test HTTP/1.1\r\n"));
        assert!(request.contains("Authorization: Bearer channel-token\r\n"));
        assert!(request.contains("X-Hutch-Client: android\r\n"));
        assert!(request.ends_with("{\"summary\":\"Proof #1\"}"));
    }
}
