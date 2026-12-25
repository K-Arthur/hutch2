//! Raw HTTP POST helper for loopback Streamable HTTP MCP endpoints.

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

use crate::provider::http::{BinaryHttpRequest, HttpTransport, SystemHttp};

const MAX_HTTP_BYTES: usize = 16 * 1024 * 1024;

type RawResponse = Result<(u16, Vec<(String, String)>, String), String>;

pub(super) fn http_post(
    url: &str,
    headers: &[(String, String)],
    body: &[u8],
    timeout: Duration,
) -> RawResponse {
    if url.starts_with("http://") {
        return raw_post(url, headers, body, timeout);
    }
    let mut request_headers: Vec<(String, String)> = headers.to_vec();
    request_headers.push(("Content-Length".to_string(), body.len().to_string()));
    let request = BinaryHttpRequest {
        method: "POST".to_string(),
        url: url.to_string(),
        headers: request_headers,
        body: body.to_vec(),
    };
    let (response, response_headers) = SystemHttp.send_bytes_with_headers(&request)?;
    Ok((response.status, response_headers, response.body))
}

fn raw_post(
    url: &str,
    headers: &[(String, String)],
    body: &[u8],
    timeout: Duration,
) -> RawResponse {
    let rest = url.strip_prefix("http://").expect("http url");
    let (authority, path) = match rest.find('/') {
        Some(index) => (&rest[..index], &rest[index..]),
        None => (rest, "/"),
    };
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) if port.chars().all(|c| c.is_ascii_digit()) => (
            host.to_string(),
            port.parse()
                .map_err(|_| "invalid MCP url port".to_string())?,
        ),
        _ => (authority.to_string(), 80),
    };
    let address = format!("{host}:{port}");
    let socket = address
        .to_socket_addrs()
        .map_err(|error| format!("cannot resolve {address}: {error}"))?
        .next()
        .ok_or_else(|| format!("no address for {address}"))?;
    let mut stream = TcpStream::connect_timeout(&socket, timeout)
        .map_err(|error| format!("cannot connect to {address}: {error}"))?;
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));
    let mut request = format!("POST {path} HTTP/1.1\r\nHost: {authority}\r\nConnection: close\r\n");
    for (name, value) in headers {
        request.push_str(&format!("{name}: {value}\r\n"));
    }
    request.push_str(&format!("Content-Length: {}\r\n\r\n", body.len()));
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
