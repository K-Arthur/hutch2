use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::net::TcpStream;

use super::mime::{CSP, PERMISSIONS_POLICY};

const MAX_HEAD_BYTES: usize = 8192;
const STREAM_CHUNK_BYTES: usize = 64 * 1024;

pub(super) struct Request {
    pub method: String,
    pub target: String,
    pub range: Option<String>,
}

/// Read and parse one HTTP/1.x request head. Only the method, target and
/// optional single `Range` header are kept.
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
    let head = text.split("\r\n\r\n").next().unwrap_or("");
    let mut lines = head.lines();
    let first = lines.next().unwrap_or("");
    let mut parts = first.split_whitespace();
    let method = parts.next().ok_or(400u16)?;
    let target = parts.next().ok_or(400u16)?;
    let version = parts.next().ok_or(400u16)?;
    if !version.starts_with("HTTP/") || target.is_empty() {
        return Err(400);
    }
    let range = lines.find_map(|line| {
        let (name, value) = line.split_once(':')?;
        name.trim()
            .eq_ignore_ascii_case("range")
            .then(|| value.trim().to_string())
    });
    Ok(Request {
        method: method.to_string(),
        target: target.to_string(),
        range,
    })
}

/// Parse a single HTTP `bytes=` range against `total` bytes.
pub(super) fn parse_byte_range(header: &str, total: u64) -> Result<(u64, u64), ()> {
    if total == 0 {
        return Err(());
    }
    let spec = header.trim().strip_prefix("bytes=").ok_or(())?.trim();
    if spec.contains(',') || spec.is_empty() {
        return Err(());
    }
    let (start_s, end_s) = spec.split_once('-').ok_or(())?;
    if start_s.is_empty() {
        let suffix: u64 = end_s.parse().map_err(|_| ())?;
        if suffix == 0 {
            return Err(());
        }
        let start = total.saturating_sub(suffix);
        return Ok((start, total - 1));
    }
    let start: u64 = start_s.parse().map_err(|_| ())?;
    if start >= total {
        return Err(());
    }
    let end = if end_s.is_empty() {
        total - 1
    } else {
        let parsed: u64 = end_s.parse().map_err(|_| ())?;
        if parsed < start {
            return Err(());
        }
        parsed.min(total - 1)
    };
    Ok((start, end))
}

fn security_headers(status: u16, content_type: &str, content_len: u64) -> String {
    let reason = reason_phrase(status);
    let mut head = String::with_capacity(720);
    head.push_str(&format!("HTTP/1.1 {status} {reason}\r\n"));
    head.push_str(&format!("Content-Type: {content_type}\r\n"));
    head.push_str(&format!("Content-Length: {content_len}\r\n"));
    head.push_str("Accept-Ranges: bytes\r\n");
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
    head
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
    let mut head = security_headers(status, content_type, body.len() as u64);
    head.push_str("Connection: close\r\n\r\n");
    let _ = stream.write_all(head.as_bytes());
    if method != "HEAD" {
        let _ = stream.write_all(body);
    }
    let _ = stream.flush();
}

/// Stream a file (or byte range) from disk in fixed chunks so large media
/// previews never buffer the whole file into memory.
pub(super) fn respond_file_stream(
    stream: &mut TcpStream,
    method: &str,
    mut file: File,
    total: u64,
    content_type: &str,
    range_header: Option<&str>,
) {
    let (status, start, end) = match range_header {
        Some(raw) => match parse_byte_range(raw, total) {
            Ok((start, end)) => (206, start, end),
            Err(()) => {
                let mut head = security_headers(416, "text/plain; charset=utf-8", 0);
                head.push_str(&format!("Content-Range: bytes */{total}\r\n"));
                head.push_str("Connection: close\r\n\r\n");
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.flush();
                return;
            }
        },
        None => (200, 0, total.saturating_sub(1)),
    };
    let length = if total == 0 { 0 } else { end - start + 1 };
    let mut head = security_headers(status, content_type, length);
    if status == 206 {
        head.push_str(&format!("Content-Range: bytes {start}-{end}/{total}\r\n"));
    }
    head.push_str("Connection: close\r\n\r\n");
    if stream.write_all(head.as_bytes()).is_err() {
        return;
    }
    if method != "HEAD" && length > 0 && file.seek(SeekFrom::Start(start)).is_ok() {
        stream_range(stream, &mut file, length);
    }
    let _ = stream.flush();
}

fn stream_range(stream: &mut TcpStream, file: &mut File, mut remaining: u64) {
    let mut buffer = [0u8; STREAM_CHUNK_BYTES];
    while remaining > 0 {
        let want = remaining.min(buffer.len() as u64) as usize;
        let Ok(read) = file.read(&mut buffer[..want]) else {
            break;
        };
        if read == 0 || stream.write_all(&buffer[..read]).is_err() {
            break;
        }
        remaining -= read as u64;
    }
}

pub(super) fn respond_error(stream: &mut TcpStream, method: &str, status: u16) {
    let body = match status {
        400 => "Bad request\n",
        403 => "Forbidden\n",
        405 => "Method not allowed\n",
        413 => "File is too large\n",
        416 => "Range not satisfiable\n",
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
        206 => "Partial Content",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        413 => "Payload Too Large",
        416 => "Range Not Satisfiable",
        _ => "Internal Server Error",
    }
}
