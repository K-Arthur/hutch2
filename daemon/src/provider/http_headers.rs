//! Binary HTTP requests that also return response headers. Used only by the
//! resumable-upload publishing adapters, which need the `Location` session URL.
//! HTTPS goes through curl with headers on stdout; plain HTTP stays on std.

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::process::{Command, Stdio};
use std::time::Duration;

use super::http::{BinaryHttpRequest, HttpResponse, RawHttpResponse};
use super::http_url::Url;

pub(super) fn send(
    request: &BinaryHttpRequest,
) -> Result<(HttpResponse, Vec<(String, String)>), String> {
    let (status, headers, body) = send_raw(request)?;
    Ok((
        HttpResponse {
            status,
            body: String::from_utf8_lossy(&body).to_string(),
        },
        headers,
    ))
}

pub(super) fn send_raw(request: &BinaryHttpRequest) -> Result<RawHttpResponse, String> {
    let url = Url::parse(&request.url)?;
    if url.scheme == "https" {
        curl_send_raw(request)
    } else {
        tcp_send_raw(request, &url)
    }
}

fn tcp_send_raw(request: &BinaryHttpRequest, url: &Url) -> Result<RawHttpResponse, String> {
    let address = format!("{}:{}", url.host, url.port);
    let socket = address
        .to_socket_addrs()
        .map_err(|error| format!("cannot resolve {address}: {error}"))?
        .next()
        .ok_or_else(|| format!("no address for {address}"))?;
    let mut stream = TcpStream::connect_timeout(&socket, Duration::from_secs(30))
        .map_err(|error| format!("cannot connect to {address}: {error}"))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(120)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(30)));
    let mut head = format!(
        "{} {} HTTP/1.1\r\nHost: {}\r\n",
        request.method,
        url.path,
        url.host_header()
    );
    for (name, value) in &request.headers {
        head.push_str(name);
        head.push_str(": ");
        head.push_str(value);
        head.push_str("\r\n");
    }
    let send_body = !request.body.is_empty() || !request.method.eq_ignore_ascii_case("GET");
    if send_body {
        head.push_str(&format!(
            "Content-Length: {}\r\nConnection: close\r\n\r\n",
            request.body.len()
        ));
    } else {
        head.push_str("Connection: close\r\n\r\n");
    }
    stream
        .write_all(head.as_bytes())
        .and_then(|_| {
            if send_body {
                stream.write_all(&request.body)
            } else {
                Ok(())
            }
        })
        .map_err(|error| format!("cannot send request to {address}: {error}"))?;
    let mut bytes = Vec::new();
    stream
        .read_to_end(&mut bytes)
        .map_err(|error| format!("cannot read response from {address}: {error}"))?;
    parse_response_raw(&bytes)
}

fn curl_send_raw(request: &BinaryHttpRequest) -> Result<RawHttpResponse, String> {
    let send_body = !request.body.is_empty() || !request.method.eq_ignore_ascii_case("GET");
    let mut command = Command::new("curl");
    command
        .args([
            "-sS",
            "--max-time",
            "120",
            "-D",
            "-",
            "-o",
            "-",
            "-X",
            &request.method,
        ])
        .stdin(if send_body {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    for (name, value) in &request.headers {
        command.arg("-H").arg(format!("{name}: {value}"));
    }
    if send_body {
        command.arg("--data-binary").arg("@-");
    }
    command.arg(&request.url);
    let mut child = command
        .spawn()
        .map_err(|error| format!("cannot run curl: {error}"))?;
    if send_body && let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(&request.body)
            .map_err(|error| format!("cannot pass the request to curl: {error}"))?;
    }
    let output = child
        .wait_with_output()
        .map_err(|error| format!("curl did not finish: {error}"))?;
    if !output.status.success() {
        return Err("the HTTPS request failed".to_string());
    }
    parse_response_raw(&output.stdout)
}

fn parse_response_raw(bytes: &[u8]) -> Result<RawHttpResponse, String> {
    let mut offset = 0usize;
    loop {
        let rest = &bytes[offset..];
        let Some(split) = rest.windows(4).position(|window| window == b"\r\n\r\n") else {
            return Err("response has no header terminator".to_string());
        };
        let head = String::from_utf8_lossy(&rest[..split]);
        let body_bytes = &rest[split + 4..];
        let status = head
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse::<u16>().ok())
            .ok_or_else(|| "response has no valid status line".to_string())?;
        if (100..200).contains(&status) {
            offset += split + 4;
            continue;
        }
        let headers = parse_headers(&head);
        let body = decode_chunked_if_needed(&headers, body_bytes);
        return Ok((status, headers, body));
    }
}

fn parse_headers(head: &str) -> Vec<(String, String)> {
    head.lines()
        .skip(1)
        .filter_map(|line| line.split_once(':'))
        .map(|(name, value)| (name.trim().to_string(), value.trim().to_string()))
        .collect()
}

fn decode_chunked_if_needed(headers: &[(String, String)], body: &[u8]) -> Vec<u8> {
    let chunked = headers.iter().any(|(name, value)| {
        name.eq_ignore_ascii_case("transfer-encoding")
            && value.to_ascii_lowercase().contains("chunked")
    });
    if !chunked {
        return body.to_vec();
    }
    let mut out = Vec::new();
    let mut rest = body;
    while let Some(end) = rest.windows(2).position(|window| window == b"\r\n") {
        let size_text = String::from_utf8_lossy(&rest[..end]);
        let size_text = size_text.split(';').next().unwrap_or("").trim();
        let Ok(size) = usize::from_str_radix(size_text, 16) else {
            break;
        };
        rest = &rest[end + 2..];
        if size == 0 || rest.len() < size {
            out.extend_from_slice(&rest[..rest.len().min(size)]);
            break;
        }
        out.extend_from_slice(&rest[..size]);
        rest = &rest[size..];
        rest = rest.strip_prefix(b"\r\n").unwrap_or(rest);
    }
    out
}
