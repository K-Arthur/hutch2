//! Binary-body outbound HTTP for the relay push endpoint.
//!
//! Plain HTTP uses std TCP for scripted tests; HTTPS uses curl with the body
//! on stdin so arbitrary ciphertext bytes are never put in a text config.

use std::io::{Read, Write};
use std::net::{IpAddr, TcpStream};
use std::process::{Command, Stdio};
use std::time::Duration;

use super::http::{BinaryHttpRequest, HttpResponse};
use super::http_url::Url;

pub(super) fn send(request: &BinaryHttpRequest) -> Result<HttpResponse, String> {
    let url = Url::parse(&request.url)?;
    if url.scheme != "http" && url.scheme != "https" {
        return Err("the relay URL scheme is not supported".to_string());
    }
    if url.scheme == "https" {
        curl_send(request, &url)
    } else {
        tcp_send(request, &url)
    }
}

fn tcp_send(request: &BinaryHttpRequest, url: &Url) -> Result<HttpResponse, String> {
    let socket = super::network::resolve_request_endpoint(
        &request.url,
        super::network::EndpointPolicy::LoopbackOnly,
    )?
    .1
    .into_iter()
    .next()
    .ok_or_else(|| "no address for the relay host".to_string())?;
    let mut stream = TcpStream::connect_timeout(&socket, Duration::from_secs(15))
        .map_err(|_| "cannot connect to the relay".to_string())?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(30)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(15)));
    let head = request_head(request, &url.host_header(), &url.path);
    stream
        .write_all(head.as_bytes())
        .and_then(|_| stream.write_all(&request.body))
        .map_err(|_| "cannot send the relay request".to_string())?;
    let mut bytes = Vec::new();
    stream
        .read_to_end(&mut bytes)
        .map_err(|_| "cannot read the relay response".to_string())?;
    parse_tcp_response(&bytes)
}

fn request_head(request: &BinaryHttpRequest, host: &str, path: &str) -> String {
    let mut head = format!("{} {} HTTP/1.1\r\nHost: {}\r\n", request.method, path, host);
    for (name, value) in &request.headers {
        head.push_str(name);
        head.push_str(": ");
        head.push_str(value);
        head.push_str("\r\n");
    }
    head.push_str(&format!(
        "Content-Length: {}\r\nConnection: close\r\n\r\n",
        request.body.len()
    ));
    head
}

fn parse_tcp_response(bytes: &[u8]) -> Result<HttpResponse, String> {
    let split = bytes
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .ok_or_else(|| "the relay response is malformed".to_string())?;
    let status_line = String::from_utf8_lossy(&bytes[..split]);
    let status = status_line
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|value| value.parse::<u16>().ok())
        .ok_or_else(|| "the relay response status is invalid".to_string())?;
    Ok(HttpResponse {
        status,
        body: String::from_utf8_lossy(&bytes[split + 4..]).to_string(),
    })
}

fn curl_send(request: &BinaryHttpRequest, url: &Url) -> Result<HttpResponse, String> {
    let (_, addresses) = super::network::resolve_request_endpoint(
        &request.url,
        super::network::EndpointPolicy::PublicHttps,
    )?;
    let mut command = Command::new("curl");
    command
        .args([
            "-sS",
            "--max-time",
            "120",
            "--proto",
            "=https",
            "--max-redirs",
            "0",
            "-X",
            &request.method,
            "-o",
            "-",
            "-w",
            "\n%{http_code}",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    if let Some(address) = addresses.first() {
        let ip: IpAddr = address.ip();
        let pinned = if ip.is_ipv6() {
            format!("[{ip}]")
        } else {
            ip.to_string()
        };
        command
            .arg("--resolve")
            .arg(format!("{}:{}:{}", url.host, url.port, pinned));
    }
    for (name, value) in &request.headers {
        command.arg("-H").arg(format!("{name}: {value}"));
    }
    command.arg("--data-binary").arg("@-").arg(&request.url);
    let mut child = command
        .spawn()
        .map_err(|error| format!("cannot run curl: {error}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(&request.body)
            .map_err(|error| format!("cannot pass the request to curl: {error}"))?;
    }
    let output = child
        .wait_with_output()
        .map_err(|error| format!("curl did not finish: {error}"))?;
    if !output.status.success() {
        return Err("the relay HTTPS request failed".to_string());
    }
    parse_curl_response(&output.stdout)
}

fn parse_curl_response(stdout: &[u8]) -> Result<HttpResponse, String> {
    let split = stdout
        .iter()
        .rposition(|byte| *byte == b'\n')
        .ok_or_else(|| "curl returned no status code".to_string())?;
    let status = std::str::from_utf8(&stdout[split + 1..])
        .ok()
        .and_then(|text| text.trim().parse::<u16>().ok())
        .ok_or_else(|| "curl returned an invalid status code".to_string())?;
    Ok(HttpResponse {
        status,
        body: String::from_utf8_lossy(&stdout[..split]).to_string(),
    })
}
