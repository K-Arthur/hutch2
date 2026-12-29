//! HTTPS for remote MCP servers through curl. Unlike the shared provider
//! transport, every header (credentials included) and the body travel in a
//! config written to curl's stdin, so nothing secret shows in the process list.
//! Each request is pinned to the address `net_guard` admitted, limited to
//! HTTPS, and never follows a redirect.

use std::io::{Read, Write};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use super::net_guard::Admitted;

const MAX_BYTES: usize = 16 * 1024 * 1024;

pub(super) type Response = (u16, Vec<(String, String)>, String);
type Head<'a> = (u16, Vec<(String, String)>, &'a [u8]);

fn config(pin: &Admitted, method: &str, headers: &[(String, String)], timeout: Duration) -> String {
    let mut out = String::from("silent\nshow-error\nproto = \"=https\"\nmax-redirs = 0\n");
    out.push_str(&format!("max-time = \"{}\"\n", timeout.as_secs().max(1)));
    out.push_str(&format!("resolve = \"{}\"\n", escape(&pin.curl_resolve())));
    out.push_str(&format!("url = \"{}\"\n", escape(&pin.url())));
    out.push_str(&format!("request = \"{}\"\n", escape(method)));
    for (name, value) in headers {
        out.push_str(&format!(
            "header = \"{}: {}\"\n",
            escape(name),
            escape(value)
        ));
    }
    out
}

fn escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }
    out
}

fn spawn(config: &str, extra: &[&str]) -> Result<Child, String> {
    let mut child = Command::new("curl")
        .args(["--config", "-", "--include"])
        .args(extra)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("cannot run curl: {error}"))?;
    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| "curl has no stdin".to_string())?;
    stdin
        .write_all(config.as_bytes())
        .map_err(|error| format!("cannot pass the request to curl: {error}"))?;
    Ok(child)
}

pub(super) fn request(
    pin: &Admitted,
    method: &str,
    headers: &[(String, String)],
    body: Option<&str>,
    timeout: Duration,
) -> Result<Response, String> {
    let mut text = config(pin, method, headers, timeout);
    if let Some(body) = body {
        text.push_str(&format!("data-binary = \"{}\"\n", escape(body)));
    }
    let child = spawn(&text, &[])?;
    let output = child
        .wait_with_output()
        .map_err(|error| format!("curl did not finish: {error}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let first = stderr.lines().next().unwrap_or("unknown error");
        return Err(format!("curl failed: {first}"));
    }
    if output.stdout.len() > MAX_BYTES {
        return Err("MCP HTTP response is too large".to_string());
    }
    let (status, headers, rest) = split_head(&output.stdout)?;
    Ok((status, headers, String::from_utf8_lossy(rest).to_string()))
}

/// Parse the last response head in `bytes` (curl prints a `100 Continue`
/// head first when the server sends one) and return what follows it.
pub(super) fn split_head(bytes: &[u8]) -> Result<Head<'_>, String> {
    let mut rest = bytes;
    loop {
        let end = rest
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .ok_or_else(|| "MCP HTTP response has no header".to_string())?;
        let head = String::from_utf8_lossy(&rest[..end]).to_string();
        rest = &rest[end + 4..];
        let mut lines = head.lines();
        let status: u16 = lines
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|code| code.parse().ok())
            .ok_or_else(|| "MCP HTTP response has no status".to_string())?;
        if (100..200).contains(&status) {
            continue;
        }
        // Through an HTTPS proxy curl prints the tunnel's own head (`200
        // Connection established`, no fields) before the server's.
        let tunnel = (200..300).contains(&status) && head.lines().count() == 1;
        if tunnel && rest.starts_with(b"HTTP/") {
            continue;
        }
        let headers = lines
            .filter_map(|line| line.split_once(':'))
            .map(|(name, value)| (name.trim().to_string(), value.trim().to_string()))
            .collect();
        return Ok((status, headers, rest));
    }
}

/// Stream a GET (the SSE channel). `on_chunk` sees the body only after a 200
/// head; any other status ends the stream with an error.
pub(super) fn stream_get(
    pin: &Admitted,
    headers: &[(String, String)],
    stop: &Arc<AtomicBool>,
    on_chunk: &mut dyn FnMut(&[u8]),
) -> Result<(), String> {
    let text = config(pin, "GET", headers, Duration::from_secs(24 * 3600));
    let mut child = spawn(&text, &["--no-buffer"])?;
    let mut stdout = child
        .stdout
        .take()
        .ok_or_else(|| "curl produced no stdout".to_string())?;
    let result = pump(&mut stdout, stop, on_chunk);
    let _ = child.kill();
    let _ = child.wait();
    result
}

fn pump(
    stdout: &mut impl Read,
    stop: &Arc<AtomicBool>,
    on_chunk: &mut dyn FnMut(&[u8]),
) -> Result<(), String> {
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 4096];
    let mut head_done = false;
    while !stop.load(Ordering::SeqCst) {
        let count = stdout
            .read(&mut chunk)
            .map_err(|error| format!("SSE read failed: {error}"))?;
        if count == 0 {
            return Ok(());
        }
        if head_done {
            on_chunk(&chunk[..count]);
            continue;
        }
        buffer.extend_from_slice(&chunk[..count]);
        let Ok((status, _, rest)) = split_head(&buffer) else {
            if buffer.len() > 64 * 1024 {
                return Err("SSE response head is too large".to_string());
            }
            continue;
        };
        if status != 200 {
            return Err(format!("SSE GET returned HTTP {status}"));
        }
        on_chunk(rest);
        head_done = true;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mcp::net_guard::{admit, parse_target};

    #[test]
    fn config_pins_the_address_and_keeps_secrets_off_the_command_line() {
        let pin = admit(&parse_target("https://93.184.216.34/mcp").unwrap(), false).unwrap();
        let headers = vec![("Authorization".to_string(), "Bearer s\"x".to_string())];
        let text = config(&pin, "POST", &headers, Duration::from_secs(5));
        assert!(text.contains("resolve = \"93.184.216.34:443:93.184.216.34\""));
        assert!(text.contains("proto = \"=https\""));
        assert!(text.contains("max-redirs = 0"));
        assert!(text.contains("header = \"Authorization: Bearer s\\\"x\""));
    }

    #[test]
    fn split_head_skips_a_proxy_tunnel_head() {
        let bytes = b"HTTP/1.1 200 Connection established\r\n\r\nHTTP/2 200\r\ncontent-type: text/plain\r\n\r\n{\"plugins\":[]}";
        let (status, headers, rest) = split_head(bytes).unwrap();
        assert_eq!(status, 200);
        assert_eq!(
            headers,
            vec![("content-type".to_string(), "text/plain".to_string())]
        );
        assert_eq!(rest, b"{\"plugins\":[]}");
    }

    #[test]
    fn split_head_skips_interim_responses() {
        let raw = b"HTTP/1.1 100 Continue\r\n\r\nHTTP/2 200\r\nMcp-Session-Id: s1\r\n\r\n{}";
        let (status, headers, rest) = split_head(raw).unwrap();
        assert_eq!(status, 200);
        assert_eq!(
            headers,
            vec![("Mcp-Session-Id".to_string(), "s1".to_string())]
        );
        assert_eq!(rest, b"{}");
    }
}
