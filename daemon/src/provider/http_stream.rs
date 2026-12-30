//! Streaming HTTP response helpers for the plain-HTTP transport.

use std::io::Read;
use std::net::TcpStream;
use std::time::Duration;

use super::http::HttpRequest;
use super::http_url::Url;

const MAX_HEADER_BYTES: usize = 64 * 1024;
const READ_BUFFER: usize = 16 * 1024;

pub(super) struct Head {
    pub(super) status: u16,
    chunked: bool,
    pub(super) leftover: Vec<u8>,
}

pub(super) fn stdio_stream(
    request: &HttpRequest,
    url: &Url,
    on_event: &mut dyn FnMut(Option<u16>, &[u8]),
) -> Result<super::http::HttpResponse, String> {
    let address = format!("{}:{}", url.host, url.port);
    let socket = super::network::resolve_request_endpoint(
        &request.url,
        super::network::EndpointPolicy::LoopbackOnly,
    )?
    .1
    .into_iter()
    .next()
    .ok_or_else(|| format!("no address for {address}"))?;
    let mut stream = TcpStream::connect_timeout(&socket, Duration::from_secs(30))
        .map_err(|error| format!("cannot connect to {address}: {error}"))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(120)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(30)));
    let text = super::http::build_stdio_request(request, url);
    use std::io::Write;
    stream
        .write_all(text.as_bytes())
        .map_err(|error| format!("cannot send request to {address}: {error}"))?;
    let head = read_head(&mut stream)?;
    on_event(Some(head.status), &[]);
    let body = stream_body(&mut stream, head.leftover, head.chunked, on_event)?;
    Ok(super::http::HttpResponse {
        status: head.status,
        body,
    })
}

pub(super) fn read_head(reader: &mut impl Read) -> Result<Head, String> {
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 1024];
    loop {
        if let Some(position) = buffer.windows(4).position(|window| window == b"\r\n\r\n") {
            if position > MAX_HEADER_BYTES {
                return Err("response headers are too large".to_string());
            }
            let head = String::from_utf8_lossy(&buffer[..position]);
            let leftover = buffer[position + 4..].to_vec();
            let (status, chunked) = parse_head(&head)?;
            if (100..200).contains(&status) {
                buffer = leftover;
                continue;
            }
            return Ok(Head {
                status,
                chunked,
                leftover,
            });
        }
        if buffer.len() > MAX_HEADER_BYTES {
            return Err("response headers are too large".to_string());
        }
        let read = reader
            .read(&mut chunk)
            .map_err(|error| format!("cannot read response headers: {error}"))?;
        if read == 0 {
            return Err("response headers ended early".to_string());
        }
        buffer.extend_from_slice(&chunk[..read]);
    }
}

fn parse_head(head: &str) -> Result<(u16, bool), String> {
    let mut lines = head.lines();
    let status_line = lines
        .next()
        .ok_or_else(|| "response has no status line".to_string())?;
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|value| value.parse().ok())
        .ok_or_else(|| format!("invalid HTTP status line {status_line}"))?;
    let chunked = lines.any(|line| {
        let Some((name, value)) = line.split_once(':') else {
            return false;
        };
        name.eq_ignore_ascii_case("transfer-encoding")
            && value.to_ascii_lowercase().contains("chunked")
    });
    Ok((status, chunked))
}

pub(super) fn stream_body(
    reader: &mut impl Read,
    leftover: Vec<u8>,
    chunked: bool,
    on_event: &mut dyn FnMut(Option<u16>, &[u8]),
) -> Result<String, String> {
    let mut decoder = if chunked {
        Some(ChunkedDecoder::new())
    } else {
        None
    };
    let mut out = Vec::new();
    emit_body(&leftover, decoder.as_mut(), &mut out, on_event)?;
    let mut chunk = [0u8; READ_BUFFER];
    loop {
        let read = reader
            .read(&mut chunk)
            .map_err(|error| format!("cannot read response body: {error}"))?;
        if read == 0 {
            break;
        }
        emit_body(&chunk[..read], decoder.as_mut(), &mut out, on_event)?;
    }
    if decoder.as_ref().is_some_and(|decoder| !decoder.finished) {
        return Err("chunked response ended before its terminal chunk".to_string());
    }
    Ok(String::from_utf8_lossy(&out).to_string())
}

fn emit_body(
    input: &[u8],
    decoder: Option<&mut ChunkedDecoder>,
    out: &mut Vec<u8>,
    on_event: &mut dyn FnMut(Option<u16>, &[u8]),
) -> Result<(), String> {
    let mut decoded = Vec::new();
    let bytes: &[u8] = match decoder {
        Some(decoder) => {
            decoder.feed(input, &mut decoded)?;
            &decoded
        }
        None => input,
    };
    if bytes.is_empty() {
        return Ok(());
    }
    out.extend_from_slice(bytes);
    on_event(None, bytes);
    Ok(())
}

struct ChunkedDecoder {
    state: State,
    pending: Vec<u8>,
    remaining: usize,
    finished: bool,
}

#[derive(Clone, Copy)]
enum State {
    Size,
    Data,
    Crlf,
    Trailer,
}

impl ChunkedDecoder {
    fn new() -> Self {
        Self {
            state: State::Size,
            pending: Vec::new(),
            remaining: 0,
            finished: false,
        }
    }

    fn feed(&mut self, input: &[u8], out: &mut Vec<u8>) -> Result<(), String> {
        self.pending.extend_from_slice(input);
        loop {
            match self.state {
                State::Size => {
                    let Some(end) = find_crlf(&self.pending) else {
                        return Ok(());
                    };
                    let line = String::from_utf8_lossy(&self.pending[..end]);
                    let size_text = line.split(';').next().unwrap_or("").trim();
                    let size = usize::from_str_radix(size_text, 16)
                        .map_err(|_| format!("invalid chunk size {size_text}"))?;
                    self.pending.drain(..end + 2);
                    self.state = if size == 0 {
                        State::Trailer
                    } else {
                        self.pending.reserve(size);
                        self.remaining = size;
                        State::Data
                    };
                }
                State::Data => {
                    let take = self.remaining.min(self.pending.len());
                    out.extend_from_slice(&self.pending[..take]);
                    self.pending.drain(..take);
                    self.remaining -= take;
                    if self.remaining > 0 {
                        return Ok(());
                    }
                    self.state = State::Crlf;
                }
                State::Crlf => {
                    if self.pending.len() < 2 {
                        return Ok(());
                    }
                    if &self.pending[..2] != b"\r\n" {
                        return Err("chunked data is missing its terminator".to_string());
                    }
                    self.pending.drain(..2);
                    self.state = State::Size;
                }
                State::Trailer => {
                    let Some(end) = find_crlf(&self.pending) else {
                        return Ok(());
                    };
                    let empty = end == 0;
                    self.pending.drain(..end + 2);
                    if empty {
                        self.finished = true;
                        return Ok(());
                    }
                }
            }
        }
    }
}

fn find_crlf(buffer: &[u8]) -> Option<usize> {
    buffer.windows(2).position(|window| window == b"\r\n")
}

#[cfg(test)]
mod tests;
