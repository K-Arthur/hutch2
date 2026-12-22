//! Outbound HTTP client for the relay's FCM and APNs calls.
//!
//! HTTPS uses the system curl binary (matching the daemon's transport, with no
//! new HTTP dependency); plain HTTP uses std TCP for scripted fake endpoints.
//! Error messages carry status codes only, never provider URLs or tokens.

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::process::{Command, Stdio};
use std::time::Duration;

#[derive(Clone, Debug)]
pub struct HttpRequest {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct HttpResponse {
    pub status: u16,
    pub body: Vec<u8>,
}

pub trait HttpTransport: Send + Sync {
    fn send(&self, request: &HttpRequest) -> Result<HttpResponse, String>;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SystemHttp;

impl HttpTransport for SystemHttp {
    fn send(&self, request: &HttpRequest) -> Result<HttpResponse, String> {
        let url = parse_url(&request.url)?;
        if url.scheme == "https" {
            curl_send(request)
        } else {
            tcp_send(request, &url)
        }
    }
}

struct Url {
    scheme: String,
    host: String,
    port: u16,
    path: String,
}

fn parse_url(value: &str) -> Result<Url, String> {
    let (scheme, rest) = value
        .split_once("://")
        .ok_or_else(|| "the outbound URL is malformed".to_string())?;
    let scheme = scheme.to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return Err("the outbound URL scheme is not supported".to_string());
    }
    let (authority, path) = match rest.find('/') {
        Some(index) => (&rest[..index], &rest[index..]),
        None => (rest, "/"),
    };
    let default_port = if scheme == "https" { 443 } else { 80 };
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port))
            if !host.is_empty() && port.bytes().all(|byte| byte.is_ascii_digit()) =>
        {
            (
                host.to_string(),
                port.parse().map_err(|_| "invalid port".to_string())?,
            )
        }
        _ => (authority.to_string(), default_port),
    };
    if host.is_empty() {
        return Err("the outbound URL has no host".to_string());
    }
    Ok(Url {
        scheme,
        host,
        port,
        path: path.to_string(),
    })
}

fn tcp_send(request: &HttpRequest, url: &Url) -> Result<HttpResponse, String> {
    let address = format!("{}:{}", url.host, url.port);
    let socket = address
        .to_socket_addrs()
        .map_err(|_| "cannot resolve the outbound host".to_string())?
        .next()
        .ok_or_else(|| "no address for the outbound host".to_string())?;
    let mut stream = TcpStream::connect_timeout(&socket, Duration::from_secs(15))
        .map_err(|_| "cannot connect to the outbound host".to_string())?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(30)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(15)));
    let mut head = format!(
        "{} {} HTTP/1.1\r\nHost: {}\r\n",
        request.method, url.path, url.host
    );
    for (name, value) in &request.headers {
        head.push_str(name);
        head.push_str(": ");
        head.push_str(value);
        head.push_str("\r\n");
    }
    head.push_str(&format!(
        "Content-Length: {}\r\nConnection: close\r\n\r\n",
        request.body.len()
    ));
    stream
        .write_all(head.as_bytes())
        .and_then(|_| stream.write_all(&request.body))
        .map_err(|_| "cannot write the outbound request".to_string())?;
    let mut bytes = Vec::new();
    stream
        .read_to_end(&mut bytes)
        .map_err(|_| "cannot read the outbound response".to_string())?;
    parse_response(&bytes)
}

fn parse_response(bytes: &[u8]) -> Result<HttpResponse, String> {
    let split = bytes
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .ok_or_else(|| "the outbound response is malformed".to_string())?;
    let head = String::from_utf8_lossy(&bytes[..split]);
    let status_line = head
        .lines()
        .next()
        .ok_or_else(|| "the outbound response has no status line".to_string())?;
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|value| value.parse().ok())
        .ok_or_else(|| "the outbound response status is invalid".to_string())?;
    Ok(HttpResponse {
        status,
        body: bytes[split + 4..].to_vec(),
    })
}

fn curl_send(request: &HttpRequest) -> Result<HttpResponse, String> {
    let mut command = Command::new("curl");
    command
        .args([
            "-sS",
            "--http2",
            "-X",
            &request.method,
            "-o",
            "-",
            "-w",
            "\n%{http_code}",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    for (name, value) in &request.headers {
        command.arg("-H").arg(format!("{name}: {value}"));
    }
    command.arg("--data-binary").arg("@-").arg(&request.url);
    let mut child = command
        .spawn()
        .map_err(|_| "curl could not start".to_string())?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(&request.body)
            .map_err(|_| "curl could not read the request body".to_string())?;
    }
    let output = child
        .wait_with_output()
        .map_err(|_| "curl did not finish".to_string())?;
    if !output.status.success() {
        return Err("the outbound HTTPS request failed".to_string());
    }
    parse_curl_output(&output.stdout)
}

fn parse_curl_output(stdout: &[u8]) -> Result<HttpResponse, String> {
    let split = stdout
        .iter()
        .rposition(|byte| *byte == b'\n')
        .ok_or_else(|| "curl returned no status".to_string())?;
    let status = std::str::from_utf8(&stdout[split + 1..])
        .ok()
        .and_then(|text| text.trim().parse::<u16>().ok())
        .ok_or_else(|| "curl returned an invalid status".to_string())?;
    Ok(HttpResponse {
        status,
        body: stdout[..split].to_vec(),
    })
}
