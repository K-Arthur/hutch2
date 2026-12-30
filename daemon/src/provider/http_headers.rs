//! Binary HTTP requests that also return response headers. Used only by the
//! resumable-upload publishing adapters, which need the `Location` session URL.
//! HTTPS goes through curl with headers on stdout; plain HTTP stays on std.

use std::io::{Read, Write};
use std::net::{IpAddr, TcpStream};
use std::process::{Command, Stdio};
use std::time::Duration;

use super::http::{BinaryHttpRequest, HttpResponse, RawHttpResponse};
use super::http_url::Url;

const HEADER_OVERHEAD: usize = 64 * 1024;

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
        curl_send_raw(request, &url, None)
    } else {
        tcp_send_raw(request, &url, None)
    }
}

/// Fetch headers and binary body while refusing to buffer more than `max_bytes`.
pub(super) fn send_raw_limited(
    request: &BinaryHttpRequest,
    max_bytes: usize,
) -> Result<RawHttpResponse, String> {
    let url = Url::parse(&request.url)?;
    if url.scheme == "https" {
        curl_send_raw(request, &url, Some(max_bytes))
    } else {
        tcp_send_raw(request, &url, Some(max_bytes))
    }
}

fn read_limited<R: Read>(reader: &mut R, max_bytes: usize, label: &str) -> Result<Vec<u8>, String> {
    let limit = max_bytes.saturating_add(HEADER_OVERHEAD);
    let mut bytes = Vec::new();
    let mut chunk = [0u8; 16 * 1024];
    loop {
        let read = reader
            .read(&mut chunk)
            .map_err(|error| format!("cannot read response from {label}: {error}"))?;
        if read == 0 {
            break;
        }
        if bytes.len().saturating_add(read) > limit {
            return Err("response_too_large".to_string());
        }
        bytes.extend_from_slice(&chunk[..read]);
    }
    Ok(bytes)
}

fn send_tcp_request(
    request: &BinaryHttpRequest,
    url: &Url,
    stream: &mut TcpStream,
    address: &str,
) -> Result<(), String> {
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
        .map_err(|error| format!("cannot send request to {address}: {error}"))
}

fn finish_raw(bytes: &[u8], max_bytes: Option<usize>) -> Result<RawHttpResponse, String> {
    let parsed = parse_response_raw(bytes)?;
    if let Some(max) = max_bytes
        && parsed.2.len() > max
    {
        return Err("response_too_large".to_string());
    }
    Ok(parsed)
}

fn tcp_send_raw(
    request: &BinaryHttpRequest,
    url: &Url,
    max_bytes: Option<usize>,
) -> Result<RawHttpResponse, String> {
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
    send_tcp_request(request, url, &mut stream, &address)?;
    let bytes = match max_bytes {
        Some(max) => read_limited(&mut stream, max, &address)?,
        None => {
            let mut bytes = Vec::new();
            stream
                .read_to_end(&mut bytes)
                .map_err(|error| format!("cannot read response from {address}: {error}"))?;
            bytes
        }
    };
    finish_raw(&bytes, max_bytes)
}

fn curl_send_raw(
    request: &BinaryHttpRequest,
    url: &Url,
    max_bytes: Option<usize>,
) -> Result<RawHttpResponse, String> {
    let send_body = !request.body.is_empty() || !request.method.eq_ignore_ascii_case("GET");
    let mut command = curl_command(request, url, send_body, max_bytes)?;
    let mut child = command
        .spawn()
        .map_err(|error| format!("cannot run curl: {error}"))?;
    if send_body && let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(&request.body)
            .map_err(|error| format!("cannot pass the request to curl: {error}"))?;
    }
    let bytes = match max_bytes {
        Some(max) => match child.stdout.take() {
            Some(mut stdout) => match read_limited(&mut stdout, max, "curl") {
                Ok(bytes) => bytes,
                Err(error) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(error);
                }
            },
            None => Vec::new(),
        },
        None => {
            let output = child
                .wait_with_output()
                .map_err(|error| format!("curl did not finish: {error}"))?;
            if !output.status.success() {
                return Err("the HTTPS request failed".to_string());
            }
            return parse_response_raw(&output.stdout);
        }
    };
    let status = child
        .wait()
        .map_err(|error| format!("curl did not finish: {error}"))?;
    if status.code() == Some(63) {
        return Err("response_too_large".to_string());
    }
    if !status.success() {
        return Err("the HTTPS request failed".to_string());
    }
    finish_raw(&bytes, max_bytes)
}

fn curl_command(
    request: &BinaryHttpRequest,
    url: &Url,
    send_body: bool,
    max_bytes: Option<usize>,
) -> Result<Command, String> {
    let (_, addresses) = super::network::resolve_request_endpoint(
        &request.url,
        super::network::EndpointPolicy::PublicHttps,
    )?;
    let max_text;
    let mut command = Command::new("curl");
    let mut args = vec![
        "-sS".to_string(),
        "--max-time".to_string(),
        "120".to_string(),
        "--proto".to_string(),
        "=https".to_string(),
        "--max-redirs".to_string(),
        "0".to_string(),
        "-D".to_string(),
        "-".to_string(),
        "-o".to_string(),
        "-".to_string(),
        "-X".to_string(),
        request.method.clone(),
    ];
    if let Some(max) = max_bytes {
        max_text = max.to_string();
        args.push("--max-filesize".to_string());
        args.push(max_text);
    }
    if let Some(address) = addresses.first() {
        args.push("--resolve".to_string());
        args.push(format!(
            "{}:{}:{}",
            url.host,
            url.port,
            pin_ip(address.ip())
        ));
    }
    command.args(&args);
    command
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
    Ok(command)
}

fn pin_ip(ip: IpAddr) -> String {
    if ip.is_ipv6() {
        format!("[{ip}]")
    } else {
        ip.to_string()
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::thread;

    fn serve_once(body: &'static [u8]) -> (String, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("listener");
        let port = listener.local_addr().expect("addr").port();
        let handle = thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            let mut scratch = [0u8; 4096];
            let _ = stream.read(&mut scratch);
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(body);
        });
        (format!("http://127.0.0.1:{port}/blob"), handle)
    }

    #[test]
    fn bounded_tcp_fetch_refuses_a_body_above_the_cap() {
        let (url, handle) = serve_once(&[b'x'; 2048]);
        let request = BinaryHttpRequest {
            method: "GET".to_string(),
            url,
            headers: Vec::new(),
            body: Vec::new(),
        };
        assert_eq!(
            send_raw_limited(&request, 1024).expect_err("too large"),
            "response_too_large"
        );
        handle.join().expect("server");
    }

    #[test]
    fn bounded_tcp_fetch_accepts_a_body_within_the_cap() {
        let (url, handle) = serve_once(b"ok");
        let request = BinaryHttpRequest {
            method: "GET".to_string(),
            url,
            headers: Vec::new(),
            body: Vec::new(),
        };
        let (status, _, body) = send_raw_limited(&request, 1024).expect("bounded fetch");
        assert_eq!(status, 200);
        assert_eq!(body, b"ok");
        handle.join().expect("server");
    }
}
