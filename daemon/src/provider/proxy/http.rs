use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::TcpStream;

use crate::json::{self, Json, JsonError};

const MAX_HEADER_BYTES: usize = 64 * 1024;
const MAX_BODY_BYTES: usize = 16 * 1024 * 1024;

#[derive(Debug)]
pub(super) struct Request {
    pub method: String,
    pub path: String,
    /// The bearer token from `Authorization: Bearer <token>`, if any.
    pub bearer: Option<String>,
    pub body: Vec<u8>,
}

impl Request {
    pub fn json(&self) -> Result<Json, JsonError> {
        let text = std::str::from_utf8(&self.body).map_err(|error| JsonError {
            offset: 0,
            message: error.to_string(),
        })?;
        json::parse(text)
    }
}

#[derive(Debug)]
pub(super) struct Response {
    pub status: u16,
    pub content_type: &'static str,
    pub body: String,
}

impl Response {
    pub fn json(status: u16, value: &Json) -> Self {
        Self {
            status,
            content_type: "application/json; charset=utf-8",
            body: value.to_string(),
        }
    }

    pub fn error(status: u16, message: impl Into<String>) -> Self {
        Self::json(
            status,
            &Json::object(vec![(
                "error",
                Json::object(vec![("message", Json::string(message.into()))]),
            )]),
        )
    }
}

pub(super) fn read_request(reader: &mut BufReader<TcpStream>) -> io::Result<Option<Request>> {
    let mut line = String::new();
    if reader.read_line(&mut line)? == 0 {
        return Ok(None);
    }
    let line = line.trim_end_matches(['\r', '\n']);
    if line.is_empty() {
        return Ok(None);
    }
    let mut parts = line.split_whitespace();
    let method = parts
        .next()
        .ok_or_else(|| invalid("request line has no method"))?
        .to_string();
    let target = parts
        .next()
        .ok_or_else(|| invalid("request line has no target"))?;
    let path = target
        .split_once('?')
        .map(|(path, _)| path)
        .unwrap_or(target)
        .to_string();
    let headers = read_headers(reader)?;
    let body = read_body(reader, &headers)?;
    let bearer = bearer_token(&headers);
    Ok(Some(Request {
        method,
        path,
        bearer,
        body,
    }))
}

fn bearer_token(headers: &[(String, String)]) -> Option<String> {
    let (_, value) = headers
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("authorization"))?;
    let (scheme, token) = value.split_once(' ')?;
    scheme
        .eq_ignore_ascii_case("bearer")
        .then(|| token.trim().to_string())
}

fn read_headers(reader: &mut BufReader<TcpStream>) -> io::Result<Vec<(String, String)>> {
    let mut headers = Vec::new();
    let mut total = 0usize;
    loop {
        let mut line = String::new();
        let read = reader.read_line(&mut line)?;
        if read == 0 {
            return Err(invalid("request headers ended unexpectedly"));
        }
        total += read;
        if total > MAX_HEADER_BYTES {
            return Err(invalid("request headers are too large"));
        }
        let line = line.trim_end_matches(['\r', '\n']);
        if line.is_empty() {
            return Ok(headers);
        }
        let (name, value) = line
            .split_once(':')
            .ok_or_else(|| invalid("malformed header"))?;
        headers.push((name.trim().to_string(), value.trim().to_string()));
    }
}

fn read_body(
    reader: &mut BufReader<TcpStream>,
    headers: &[(String, String)],
) -> io::Result<Vec<u8>> {
    let chunked = headers.iter().any(|(name, value)| {
        name.eq_ignore_ascii_case("transfer-encoding")
            && value.to_ascii_lowercase().contains("chunked")
    });
    if chunked {
        return read_chunked(reader);
    }
    let length = headers
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
        .map(|(_, value)| value.parse::<usize>())
        .transpose()
        .map_err(|_| invalid("content-length is not a number"))?
        .unwrap_or(0);
    if length > MAX_BODY_BYTES {
        return Err(invalid("request body is too large"));
    }
    let mut body = vec![0u8; length];
    reader.read_exact(&mut body)?;
    Ok(body)
}

fn read_chunked(reader: &mut BufReader<TcpStream>) -> io::Result<Vec<u8>> {
    let mut out = Vec::new();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 {
            return Err(invalid("chunked body ended early"));
        }
        let size_text = line.trim_end_matches(['\r', '\n']);
        let size_text = size_text.split(';').next().unwrap_or("").trim();
        let size =
            usize::from_str_radix(size_text, 16).map_err(|_| invalid("invalid chunk size"))?;
        if size == 0 {
            loop {
                let mut trailer = String::new();
                if reader.read_line(&mut trailer)? == 0 {
                    break;
                }
                if trailer.trim_end_matches(['\r', '\n']).is_empty() {
                    break;
                }
            }
            return Ok(out);
        }
        if out.len().saturating_add(size) > MAX_BODY_BYTES {
            return Err(invalid("request body is too large"));
        }
        let mut chunk = vec![0u8; size];
        reader.read_exact(&mut chunk)?;
        out.extend_from_slice(&chunk);
        let mut ending = [0u8; 2];
        reader.read_exact(&mut ending)?;
    }
}

/// Lazily commits a 200 response header on the first streamed body chunk.
pub(super) struct StreamResponder<'a> {
    stream: &'a mut TcpStream,
    started: bool,
}

impl<'a> StreamResponder<'a> {
    pub(super) fn new(stream: &'a mut TcpStream) -> Self {
        Self {
            stream,
            started: false,
        }
    }

    pub(super) fn started(&self) -> bool {
        self.started
    }

    pub(super) fn chunk(&mut self, bytes: &[u8], content_type: &'static str) -> io::Result<()> {
        if !self.started {
            write!(
                self.stream,
                "HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nConnection: close\r\nCache-Control: no-store\r\n\r\n"
            )?;
            self.started = true;
        }
        if !bytes.is_empty() {
            self.stream.write_all(bytes)?;
            self.stream.flush()?;
        }
        Ok(())
    }
}

pub(super) fn respond(stream: &mut TcpStream, response: &Response) -> io::Result<()> {
    write!(
        stream,
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n\r\n",
        response.status,
        status_text(response.status),
        response.content_type,
        response.body.len()
    )?;
    stream.write_all(response.body.as_bytes())?;
    stream.flush()
}

fn status_text(status: u16) -> &'static str {
    match status {
        200 => "OK",
        400 => "Bad Request",
        404 => "Not Found",
        405 => "Method Not Allowed",
        422 => "Unprocessable Entity",
        500 => "Internal Server Error",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        _ => "Unknown",
    }
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_reasons_are_stable() {
        assert_eq!(status_text(200), "OK");
        assert_eq!(status_text(502), "Bad Gateway");
        assert_eq!(status_text(999), "Unknown");
    }
}
