use std::io::{Read, Write};
use std::net::TcpStream;

use super::mime::{CSP, PERMISSIONS_POLICY};

const MAX_HEAD_BYTES: usize = 8192;

pub(super) struct Request {
    pub method: String,
    pub target: String,
}

/// Read and parse one HTTP/1.x request head. Only the method and target are
/// kept; headers and bodies have no effect on preview responses.
pub(super) fn read_request(stream: &mut TcpStream) -> Result<Request, u16> {
    let mut buffer = Vec::with_capacity(1024);
    let mut chunk = [0u8; 1024];
    loop {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(count) => {
                buffer.extend_from_slice(&chunk[..count]);
                if buffer.windows(4).any(|window| window == b"\r\n\r\n") {
                    break;
                }
                if buffer.len() > MAX_HEAD_BYTES {
                    return Err(400);
                }
            }
            Err(_) => return Err(400),
        }
    }
    if buffer.is_empty() {
        return Err(400);
    }
    let text = String::from_utf8_lossy(&buffer);
    let first = text
        .split("\r\n\r\n")
        .next()
        .unwrap_or("")
        .lines()
        .next()
        .unwrap_or("");
    let mut parts = first.split_whitespace();
    let method = parts.next().ok_or(400u16)?;
    let target = parts.next().ok_or(400u16)?;
    let version = parts.next().ok_or(400u16)?;
    if !version.starts_with("HTTP/") || target.is_empty() {
        return Err(400);
    }
    Ok(Request {
        method: method.to_string(),
        target: target.to_string(),
    })
}

/// Write a complete response with the full preview security header set.
/// HEAD responses carry the same headers and Content-Length with no body.
pub(super) fn respond(
    stream: &mut TcpStream,
    method: &str,
    status: u16,
    content_type: &str,
    body: &[u8],
) {
    let reason = reason_phrase(status);
    let mut head = String::with_capacity(640);
    head.push_str(&format!("HTTP/1.1 {status} {reason}\r\n"));
    head.push_str(&format!("Content-Type: {content_type}\r\n"));
    head.push_str(&format!("Content-Length: {}\r\n", body.len()));
    head.push_str("Cache-Control: no-store\r\n");
    head.push_str("X-Content-Type-Options: nosniff\r\n");
    head.push_str("Referrer-Policy: no-referrer\r\n");
    head.push_str("Cross-Origin-Resource-Policy: same-origin\r\n");
    head.push_str("Cross-Origin-Opener-Policy: same-origin\r\n");
    head.push_str(&format!("Permissions-Policy: {PERMISSIONS_POLICY}\r\n"));
    head.push_str(&format!("Content-Security-Policy: {CSP}\r\n"));
    if status == 405 {
        head.push_str("Allow: GET, HEAD\r\n");
    }
    head.push_str("Connection: close\r\n\r\n");
    let _ = stream.write_all(head.as_bytes());
    if method != "HEAD" {
        let _ = stream.write_all(body);
    }
    let _ = stream.flush();
}

pub(super) fn respond_error(stream: &mut TcpStream, method: &str, status: u16) {
    let body = match status {
        400 => "Bad request\n",
        403 => "Forbidden\n",
        405 => "Method not allowed\n",
        413 => "File is too large\n",
        _ => "Not found\n",
    };
    respond(
        stream,
        method,
        status,
        "text/plain; charset=utf-8",
        body.as_bytes(),
    );
}

fn reason_phrase(status: u16) -> &'static str {
    match status {
        200 => "OK",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        413 => "Payload Too Large",
        _ => "Internal Server Error",
    }
}
