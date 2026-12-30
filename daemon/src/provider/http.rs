use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

use super::http_url::Url;

#[derive(Clone, Debug)]
pub struct HttpRequest {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<String>,
}

#[derive(Clone, Debug)]
pub struct HttpResponse {
    pub status: u16,
    pub body: String,
}

/// A request with an arbitrary binary body, used for the opaque Web Push
/// ciphertext sent to the relay endpoint.
#[derive(Clone, Debug)]
pub struct BinaryHttpRequest {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

pub type RawHttpResponse = (u16, Vec<(String, String)>, Vec<u8>);

pub trait HttpTransport: Send + Sync {
    fn send(&self, request: &HttpRequest) -> Result<HttpResponse, String>;

    /// Send a request and report its status and body chunks as they arrive.
    /// Transports without native streaming fall back to one buffered send.
    fn send_stream(
        &self,
        request: &HttpRequest,
        on_event: &mut dyn FnMut(Option<u16>, &[u8]),
    ) -> Result<HttpResponse, String> {
        let response = self.send(request)?;
        on_event(Some(response.status), &[]);
        on_event(None, response.body.as_bytes());
        Ok(response)
    }

    /// Send a request and return its response headers too, so callers can
    /// honor `Retry-After` and provider diagnostics. Default keeps transports
    /// that only implement `send` working.
    fn send_with_headers(
        &self,
        request: &HttpRequest,
    ) -> Result<(HttpResponse, Vec<(String, String)>), String> {
        self.send(request).map(|response| (response, Vec::new()))
    }

    /// Send a binary body. Implementations that only support text reject
    /// non-UTF-8 bodies instead of corrupting them.
    fn send_bytes(&self, request: &BinaryHttpRequest) -> Result<HttpResponse, String> {
        let body = std::str::from_utf8(&request.body)
            .map_err(|_| "the HTTP transport does not support binary bodies".to_string())?;
        self.send(&HttpRequest {
            method: request.method.clone(),
            url: request.url.clone(),
            headers: request.headers.clone(),
            body: Some(body.to_string()),
        })
    }

    /// Send a binary body and return response headers too (resumable upload
    /// session URLs live in `Location`). Default keeps headerless transports
    /// working with an empty header list.
    fn send_bytes_with_headers(
        &self,
        request: &BinaryHttpRequest,
    ) -> Result<(HttpResponse, Vec<(String, String)>), String> {
        self.send_bytes(request)
            .map(|response| (response, Vec::new()))
    }

    /// Send a request and return status, headers and exact raw response bytes
    /// (no UTF-8 lossy decoding), used for binary video downloads.
    fn fetch_bytes(&self, request: &BinaryHttpRequest) -> Result<RawHttpResponse, String> {
        let (response, headers) = self.send_bytes_with_headers(request)?;
        Ok((response.status, headers, response.body.into_bytes()))
    }

    /// Fetch a binary response but refuse to buffer more than `max_bytes`.
    fn fetch_bytes_limited(
        &self,
        request: &BinaryHttpRequest,
        max_bytes: usize,
    ) -> Result<RawHttpResponse, String> {
        let (status, headers, bytes) = self.fetch_bytes(request)?;
        if bytes.len() > max_bytes {
            return Err("response_too_large".to_string());
        }
        Ok((status, headers, bytes))
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SystemHttp;

impl HttpTransport for SystemHttp {
    fn send(&self, request: &HttpRequest) -> Result<HttpResponse, String> {
        let url = Url::parse(&request.url)?;
        guard_url(&request.url, &url)?;
        if url.scheme == "https" {
            super::http_curl::curl_send(request)
        } else {
            stdio_send(request, &url)
        }
    }

    fn send_stream(
        &self,
        request: &HttpRequest,
        on_event: &mut dyn FnMut(Option<u16>, &[u8]),
    ) -> Result<HttpResponse, String> {
        let url = Url::parse(&request.url)?;
        guard_url(&request.url, &url)?;
        if url.scheme == "https" {
            super::http_curl::curl_send_stream(request, on_event)
        } else {
            super::http_stream::stdio_stream(request, &url, on_event)
        }
    }

    fn send_with_headers(
        &self,
        request: &HttpRequest,
    ) -> Result<(HttpResponse, Vec<(String, String)>), String> {
        let url = Url::parse(&request.url)?;
        guard_url(&request.url, &url)?;
        guard_binary(&request.url)?;
        let binary = BinaryHttpRequest {
            method: request.method.clone(),
            url: request.url.clone(),
            headers: request.headers.clone(),
            body: request.body.clone().unwrap_or_default().into_bytes(),
        };
        super::http_headers::send(&binary)
    }

    fn send_bytes(&self, request: &BinaryHttpRequest) -> Result<HttpResponse, String> {
        guard_binary(&request.url)?;
        super::http_binary::send(request)
    }

    fn send_bytes_with_headers(
        &self,
        request: &BinaryHttpRequest,
    ) -> Result<(HttpResponse, Vec<(String, String)>), String> {
        guard_binary(&request.url)?;
        super::http_headers::send(request)
    }

    fn fetch_bytes(&self, request: &BinaryHttpRequest) -> Result<RawHttpResponse, String> {
        guard_binary(&request.url)?;
        super::http_headers::send_raw(request)
    }

    fn fetch_bytes_limited(
        &self,
        request: &BinaryHttpRequest,
        max_bytes: usize,
    ) -> Result<RawHttpResponse, String> {
        guard_binary(&request.url)?;
        super::http_headers::send_raw_limited(request, max_bytes)
    }
}

fn guard_binary(value: &str) -> Result<(), String> {
    let url = Url::parse(value)?;
    guard_url(value, &url)
}

fn guard_url(value: &str, url: &Url) -> Result<(), String> {
    let policy = if url.scheme == "https" {
        super::network::EndpointPolicy::PublicHttps
    } else if url.scheme == "http" {
        super::network::EndpointPolicy::LoopbackOnly
    } else {
        return Err(format!("unsupported URL scheme {}", url.scheme));
    };
    super::network::resolve_request_endpoint(value, policy).map(|_| ())
}

fn stdio_send(request: &HttpRequest, url: &Url) -> Result<HttpResponse, String> {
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
    stream
        .set_read_timeout(Some(Duration::from_secs(120)))
        .map_err(|error| format!("cannot set read timeout: {error}"))?;
    stream
        .set_write_timeout(Some(Duration::from_secs(30)))
        .map_err(|error| format!("cannot set write timeout: {error}"))?;
    let request_text = build_stdio_request(request, url);
    stream
        .write_all(request_text.as_bytes())
        .map_err(|error| format!("cannot send request to {address}: {error}"))?;
    let mut bytes = Vec::new();
    stream
        .read_to_end(&mut bytes)
        .map_err(|error| format!("cannot read response from {address}: {error}"))?;
    parse_stdio_response(&bytes)
}

pub(super) fn build_stdio_request(request: &HttpRequest, url: &Url) -> String {
    let mut text = format!("{} {} HTTP/1.1\r\n", request.method, url.path);
    let mut has_host = false;
    let mut has_length = false;
    for (name, value) in &request.headers {
        if name.eq_ignore_ascii_case("host") {
            has_host = true;
        }
        if name.eq_ignore_ascii_case("content-length") {
            has_length = true;
        }
        text.push_str(name);
        text.push_str(": ");
        text.push_str(value);
        text.push_str("\r\n");
    }
    if !has_host {
        text.push_str(&format!("Host: {}\r\n", url.host_header()));
    }
    if let Some(body) = &request.body
        && !has_length
    {
        text.push_str(&format!("Content-Length: {}\r\n", body.len()));
    }
    text.push_str("Connection: close\r\n\r\n");
    if let Some(body) = &request.body {
        text.push_str(body);
    }
    text
}

fn parse_stdio_response(bytes: &[u8]) -> Result<HttpResponse, String> {
    let split = bytes
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .ok_or_else(|| "response has no header terminator".to_string())?;
    let head = String::from_utf8_lossy(&bytes[..split]);
    let mut lines = head.lines();
    let status_line = lines
        .next()
        .ok_or_else(|| "response has no status line".to_string())?;
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|value| value.parse().ok())
        .ok_or_else(|| format!("invalid HTTP status line {status_line}"))?;
    let mut chunked = false;
    for line in lines {
        if let Some((name, value)) = line.split_once(':')
            && name.eq_ignore_ascii_case("transfer-encoding")
            && value.to_ascii_lowercase().contains("chunked")
        {
            chunked = true;
        }
    }
    let body = &bytes[split + 4..];
    let body = if chunked {
        decode_chunked(body)?
    } else {
        body.to_vec()
    };
    Ok(HttpResponse {
        status,
        body: String::from_utf8_lossy(&body).to_string(),
    })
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
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_chunked_bodies() {
        let body = b"4\r\nWiki\r\n5\r\npedia\r\n0\r\n";
        assert_eq!(
            decode_chunked(body).expect("chunked"),
            b"Wikipedia".to_vec()
        );
    }
}
