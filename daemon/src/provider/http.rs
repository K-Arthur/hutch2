use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::process::{Command, Stdio};
use std::time::Duration;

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

pub trait HttpTransport: Send + Sync {
    fn send(&self, request: &HttpRequest) -> Result<HttpResponse, String>;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SystemHttp;

impl HttpTransport for SystemHttp {
    fn send(&self, request: &HttpRequest) -> Result<HttpResponse, String> {
        let url = Url::parse(&request.url)?;
        if url.scheme == "https" {
            curl_send(request)
        } else {
            stdio_send(request, &url)
        }
    }
}

#[derive(Clone, Debug)]
struct Url {
    scheme: String,
    host: String,
    port: u16,
    path: String,
}

impl Url {
    fn parse(value: &str) -> Result<Self, String> {
        let (scheme, rest) = value
            .split_once("://")
            .ok_or_else(|| format!("url {value} has no scheme"))?;
        let scheme = scheme.to_ascii_lowercase();
        let (authority, path) = match rest.find('/') {
            Some(index) => (&rest[..index], &rest[index..]),
            None => (rest, "/"),
        };
        let (host, port) = split_authority(authority, &scheme)?;
        if host.is_empty() {
            return Err(format!("url {value} has no host"));
        }
        Ok(Self {
            scheme,
            host,
            port,
            path: if path.is_empty() {
                "/".to_string()
            } else {
                path.to_string()
            },
        })
    }

    fn host_header(&self) -> String {
        let default = match self.scheme.as_str() {
            "https" => 443,
            _ => 80,
        };
        if self.port == default {
            self.host.clone()
        } else {
            format!("{}:{}", self.host, self.port)
        }
    }
}

fn split_authority(authority: &str, scheme: &str) -> Result<(String, u16), String> {
    let default = if scheme == "https" { 443 } else { 80 };
    if let Some(rest) = authority.strip_prefix('[')
        && let Some((host, tail)) = rest.split_once(']')
    {
        let port = match tail.strip_prefix(':') {
            Some(port) => port
                .parse()
                .map_err(|_| format!("invalid port in {authority}"))?,
            None => default,
        };
        return Ok((host.to_string(), port));
    }
    match authority.rsplit_once(':') {
        Some((host, port))
            if !host.is_empty() && port.chars().all(|value| value.is_ascii_digit()) =>
        {
            Ok((
                host.to_string(),
                port.parse()
                    .map_err(|_| format!("invalid port in {authority}"))?,
            ))
        }
        _ => Ok((authority.to_string(), default)),
    }
}

fn stdio_send(request: &HttpRequest, url: &Url) -> Result<HttpResponse, String> {
    let address = format!("{}:{}", url.host, url.port);
    let socket = address
        .to_socket_addrs()
        .map_err(|error| format!("cannot resolve {address}: {error}"))?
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

fn build_stdio_request(request: &HttpRequest, url: &Url) -> String {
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

fn curl_send(request: &HttpRequest) -> Result<HttpResponse, String> {
    let mut config = String::new();
    config.push_str("silent\nshow-error\nmax-time = \"120\"\n");
    config.push_str(&format!("url = \"{}\"\n", curl_escape(&request.url)));
    config.push_str(&format!("request = \"{}\"\n", curl_escape(&request.method)));
    for (name, value) in &request.headers {
        config.push_str(&format!(
            "header = \"{}: {}\"\n",
            curl_escape(name),
            curl_escape(value)
        ));
    }
    if let Some(body) = &request.body {
        config.push_str(&format!("data-binary = \"{}\"\n", curl_escape(body)));
    }
    config.push_str("write-out = \"\\n%{http_code}\"\n");
    let mut child = Command::new("curl")
        .args(["--config", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("cannot run curl: {error}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(config.as_bytes())
            .map_err(|error| format!("cannot pass the request to curl: {error}"))?;
    }
    let output = child
        .wait_with_output()
        .map_err(|error| format!("curl did not finish: {error}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "curl failed: {}",
            stderr.lines().next().unwrap_or("unknown error")
        ));
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let (body, status) = text
        .rsplit_once('\n')
        .ok_or_else(|| "curl returned no status code".to_string())?;
    let status = status
        .trim()
        .parse()
        .map_err(|_| format!("curl returned an invalid status code {status}"))?;
    Ok(HttpResponse {
        status,
        body: body.to_string(),
    })
}

fn curl_escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            character => out.push(character),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_urls_with_defaults_and_paths() {
        let url = Url::parse("http://127.0.0.1:8080/v1/models").expect("url");
        assert_eq!(url.host, "127.0.0.1");
        assert_eq!(url.port, 8080);
        assert_eq!(url.path, "/v1/models");
        let url = Url::parse("https://openrouter.ai").expect("url");
        assert_eq!(url.port, 443);
        assert_eq!(url.host_header(), "openrouter.ai");
    }

    #[test]
    fn decodes_chunked_bodies() {
        let body = b"4\r\nWiki\r\n5\r\npedia\r\n0\r\n";
        assert_eq!(
            decode_chunked(body).expect("chunked"),
            b"Wikipedia".to_vec()
        );
    }

    #[test]
    fn curl_config_escapes_quotes_and_newlines() {
        assert_eq!(curl_escape("a\"b\nc"), "a\\\"b\\nc");
    }
}
