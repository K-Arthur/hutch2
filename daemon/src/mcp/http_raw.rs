//! HTTP requests for MCP endpoints and their OAuth servers: a raw socket for loopback `http://`, curl
//! through `http_tls` for `https://`. Both use the address `net_guard` pinned.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

use super::http_tls;
use super::net_guard::Admitted;

const MAX_HTTP_BYTES: usize = 16 * 1024 * 1024;

type RawResponse = Result<(u16, Vec<(String, String)>, String), String>;

pub(super) fn http_post(
    pin: &Admitted,
    headers: &[(String, String)],
    body: &[u8],
    timeout: Duration,
) -> RawResponse {
    http_request(pin, "POST", headers, Some(body), timeout)
}

/// One request to an admitted target; `body` is sent with a length when given.
pub(super) fn http_request(
    pin: &Admitted,
    method: &str,
    headers: &[(String, String)],
    body: Option<&[u8]>,
    timeout: Duration,
) -> RawResponse {
    if pin.target.origin.scheme == "https" {
        let body = match body {
            Some(bytes) => {
                Some(std::str::from_utf8(bytes).map_err(|_| "MCP body is not UTF-8".to_string())?)
            }
            None => None,
        };
        return http_tls::request(pin, method, headers, body, timeout);
    }
    raw_request(pin, method, headers, body, timeout)
}

/// Plain HTTP, admitted only for loopback. Connects to the pinned address, so
/// the host name is not looked up a second time.
fn raw_request(
    pin: &Admitted,
    method: &str,
    headers: &[(String, String)],
    body: Option<&[u8]>,
    timeout: Duration,
) -> RawResponse {
    let authority = pin.target.origin.authority();
    let path = &pin.target.path;
    let mut stream = TcpStream::connect_timeout(&pin.address, timeout)
        .map_err(|error| format!("cannot connect to {authority}: {error}"))?;
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));
    let mut request =
        format!("{method} {path} HTTP/1.1\r\nHost: {authority}\r\nConnection: close\r\n");
    for (name, value) in headers {
        request.push_str(&format!("{name}: {value}\r\n"));
    }
    let body = body.unwrap_or_default();
    if method != "GET" || !body.is_empty() {
        request.push_str(&format!("Content-Length: {}\r\n", body.len()));
    }
    request.push_str("\r\n");
    stream
        .write_all(request.as_bytes())
        .and_then(|_| stream.write_all(body))
        .map_err(|error| format!("cannot send MCP HTTP request: {error}"))?;
    let mut bytes = Vec::new();
    stream
        .read_to_end(&mut bytes)
        .map_err(|error| format!("cannot read MCP HTTP response: {error}"))?;
    parse_raw_response(&bytes)
}

fn parse_raw_response(bytes: &[u8]) -> RawResponse {
    if bytes.len() > MAX_HTTP_BYTES {
        return Err("MCP HTTP response exceeds size limit".to_string());
    }
    let split = bytes
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .ok_or_else(|| "MCP HTTP response has no header terminator".to_string())?;
    let head = String::from_utf8_lossy(&bytes[..split]);
    let mut lines = head.lines();
    let status_line = lines
        .next()
        .ok_or_else(|| "MCP HTTP response has no status line".to_string())?;
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|value| value.parse().ok())
        .ok_or_else(|| format!("invalid HTTP status line {status_line}"))?;
    let mut headers = Vec::new();
    let mut chunked = false;
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            let value = value.trim().to_string();
            if name.eq_ignore_ascii_case("transfer-encoding")
                && value.to_ascii_lowercase().contains("chunked")
            {
                chunked = true;
            }
            headers.push((name.trim().to_string(), value));
        }
    }
    let body = &bytes[split + 4..];
    let body = if chunked {
        decode_chunked(body)?
    } else {
        body.to_vec()
    };
    Ok((status, headers, String::from_utf8_lossy(&body).to_string()))
}

fn decode_chunked(mut body: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    loop {
        let end = body
            .windows(2)
            .position(|window| window == b"\r\n")
            .ok_or_else(|| "chunked body has no size line".to_string())?;
        let size_text = String::from_utf8_lossy(&body[..end]);
        let size_text = size_text.split(';').next().unwrap_or("").trim();
        let size = usize::from_str_radix(size_text, 16)
            .map_err(|_| format!("invalid chunk size {size_text}"))?;
        body = &body[end + 2..];
        if size == 0 {
            return Ok(out);
        }
        if body.len() < size {
            return Err("chunked body ended early".to_string());
        }
        out.extend_from_slice(&body[..size]);
        body = &body[size..];
        if body.starts_with(b"\r\n") {
            body = &body[2..];
        }
        if out.len() > MAX_HTTP_BYTES {
            return Err("MCP HTTP response exceeds size limit".to_string());
        }
    }
}
