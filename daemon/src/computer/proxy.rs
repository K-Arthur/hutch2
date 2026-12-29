//! The loopback HTTP proxy the Hutch browser runs behind. The policy gate
//! checks each tool action; this proxy also checks the browser's own traffic
//! (page subresources, redirects, scripts and websocket tunnels) against the
//! same domain allowlist, and refuses private addresses unless the matching
//! allowlist entry sets `private`. Hosts whose allowlist entry asks first
//! (`auto_allow` false) are reachable only after a tool action for them was
//! approved in this session.

use std::collections::HashSet;
use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

use super::proxy_policy::{IO_TIMEOUT, connect_allowed};

const MAX_HEAD: usize = 16 * 1024;

/// One proxy for one browser session. Dropping it stops the accept loop; the
/// browser is closed before the proxy field is dropped.
pub struct BrowserProxy {
    port: u16,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    granted: Arc<Mutex<HashSet<String>>>,
}

impl BrowserProxy {
    pub fn start(app_data: PathBuf, bot_id: String) -> Result<Self, String> {
        let listener = TcpListener::bind(("127.0.0.1", 0))
            .map_err(|error| format!("cannot start the browser proxy: {error}"))?;
        let port = listener
            .local_addr()
            .map_err(|error| format!("cannot read the browser proxy address: {error}"))?
            .port();
        let stop = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&stop);
        let granted = Arc::new(Mutex::new(HashSet::new()));
        let shared = Arc::clone(&granted);
        let thread = thread::Builder::new()
            .name("hutch-computer-proxy".into())
            .spawn(move || serve(listener, app_data, bot_id, shared, flag))
            .map_err(|error| format!("cannot start the browser proxy thread: {error}"))?;
        Ok(Self {
            port,
            stop,
            thread: Some(thread),
            granted,
        })
    }

    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    /// Lets an allowlisted host whose entry is not `auto_allow` load for this
    /// browser session, after the tool gate approved an action on it.
    pub fn allow_host(&self, host: &str) {
        let host = host.trim().trim_matches(['[', ']']).to_ascii_lowercase();
        let usable = !host.is_empty()
            && !host
                .chars()
                .any(|ch| ch.is_whitespace() || ch.is_control() || matches!(ch, '/' | '\\' | '@'));
        if !usable {
            return;
        }
        self.granted
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(host);
    }

    #[cfg(test)]
    fn port(&self) -> u16 {
        self.port
    }
}

impl Drop for BrowserProxy {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect(("127.0.0.1", self.port));
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn serve(
    listener: TcpListener,
    app_data: PathBuf,
    bot_id: String,
    granted: Arc<Mutex<HashSet<String>>>,
    stop: Arc<AtomicBool>,
) {
    for stream in listener.incoming() {
        if stop.load(Ordering::SeqCst) {
            break;
        }
        let Ok(stream) = stream else {
            break;
        };
        let app_data = app_data.clone();
        let bot_id = bot_id.clone();
        let granted = Arc::clone(&granted);
        let _ = thread::Builder::new()
            .name("hutch-computer-proxy-conn".into())
            .spawn(move || {
                let _ = handle(stream, &app_data, &bot_id, &granted);
            });
    }
}

fn handle(
    mut client: TcpStream,
    app_data: &Path,
    bot_id: &str,
    granted: &Mutex<HashSet<String>>,
) -> Result<(), String> {
    let _ = client.set_read_timeout(Some(IO_TIMEOUT));
    let _ = client.set_write_timeout(Some(IO_TIMEOUT));
    let (head, extra) = read_head(&mut client)?;
    let text =
        String::from_utf8(head.clone()).map_err(|_| "request headers are not UTF-8".to_string())?;
    let request_line = text.lines().next().unwrap_or("").trim_end_matches('\r');
    let mut pieces = request_line.split_whitespace();
    let method = pieces.next().ok_or("bad request line")?;
    let target = pieces.next().ok_or("bad request line")?;
    let version = pieces.next().unwrap_or("HTTP/1.1");
    let granted = granted.lock().map(|set| set.clone()).unwrap_or_default();
    if method.eq_ignore_ascii_case("CONNECT") {
        return tunnel(client, target, app_data, bot_id, &granted);
    }
    forward_http(
        client, method, target, version, &head, &extra, app_data, bot_id, &granted,
    )
}

fn read_head(stream: &mut TcpStream) -> Result<(Vec<u8>, Vec<u8>), String> {
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 1024];
    loop {
        let read = stream
            .read(&mut chunk)
            .map_err(|error| format!("browser proxy read: {error}"))?;
        if read == 0 {
            return Err("connection closed before the request headers".to_string());
        }
        buffer.extend_from_slice(&chunk[..read]);
        if let Some(at) = find(&buffer, b"\r\n\r\n") {
            let end = at + 4;
            let rest = buffer.split_off(end);
            return Ok((buffer, rest));
        }
        if buffer.len() > MAX_HEAD {
            return Err("request headers are larger than 16 KB".to_string());
        }
    }
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

fn parse_port(text: &str) -> Result<u16, String> {
    let port: u16 = text
        .parse()
        .map_err(|_| format!("{text:?} is not a port"))?;
    if port == 0 {
        return Err("port 0 is not a target".to_string());
    }
    Ok(port)
}

fn parse_authority(authority: &str, default_port: u16) -> Result<(String, u16), String> {
    let authority = authority.trim();
    let (host, port) = if let Some(rest) = authority.strip_prefix('[') {
        let end = rest
            .find(']')
            .ok_or("IPv6 host is missing its closing bracket")?;
        let tail = &rest[end + 1..];
        let port = match tail.strip_prefix(':') {
            Some(text) => parse_port(text)?,
            None if tail.is_empty() => default_port,
            None => return Err("malformed authority".to_string()),
        };
        (rest[..end].to_string(), port)
    } else if let Some((host, text)) = authority.rsplit_once(':')
        && !host.contains(':')
    {
        (host.to_string(), parse_port(text)?)
    } else {
        (authority.to_string(), default_port)
    };
    let bad = host.is_empty()
        || host
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control() || matches!(ch, '/' | '\\' | '@'));
    if bad {
        return Err(format!("{authority:?} is not a usable host"));
    }
    Ok((host.to_ascii_lowercase(), port))
}

fn split_http_target(target: &str) -> Result<(String, u16, String), String> {
    let rest = target
        .strip_prefix("http://")
        .ok_or_else(|| "only http proxy requests are forwarded".to_string())?;
    let (authority, path) = match rest.find(['/', '?', '#']) {
        Some(at) => {
            let (authority, rest) = rest.split_at(at);
            let path = if rest.is_empty() {
                "/".to_string()
            } else if rest.starts_with('/') {
                rest.to_string()
            } else {
                format!("/{rest}")
            };
            (authority, path)
        }
        None => (rest, "/".to_string()),
    };
    let (host, port) = parse_authority(authority, 80)?;
    Ok((host, port, path))
}

fn refuse(client: &mut TcpStream, status: &str, body: &str) {
    let reply = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = client.write_all(reply.as_bytes());
    let _ = client.flush();
}

fn tunnel(
    mut client: TcpStream,
    target: &str,
    app_data: &Path,
    bot_id: &str,
    granted: &HashSet<String>,
) -> Result<(), String> {
    let (host, port) = parse_authority(target, 443)?;
    let upstream = match connect_allowed(app_data, bot_id, &host, port, granted) {
        Ok(stream) => stream,
        Err(reason) => {
            refuse(&mut client, "403 Forbidden", &reason);
            return Err(reason);
        }
    };
    client
        .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
        .map_err(|error| error.to_string())?;
    client.flush().map_err(|error| error.to_string())?;
    relay(client, upstream);
    Ok(())
}

fn forwarded_head(method: &str, path: &str, version: &str, head: &str) -> String {
    let mut out = format!("{method} {path} {version}\r\n");
    for line in head.lines().skip(1) {
        let line = line.trim_end_matches('\r');
        if line.is_empty() {
            break;
        }
        if let Some((name, _)) = line.split_once(':') {
            let lower = name.trim().to_ascii_lowercase();
            if matches!(
                lower.as_str(),
                "connection" | "proxy-connection" | "proxy-authorization"
            ) {
                continue;
            }
        }
        out.push_str(line);
        out.push_str("\r\n");
    }
    out.push_str("Connection: close\r\n\r\n");
    out
}

#[allow(clippy::too_many_arguments)]
fn forward_http(
    mut client: TcpStream,
    method: &str,
    target: &str,
    version: &str,
    head: &[u8],
    extra: &[u8],
    app_data: &Path,
    bot_id: &str,
    granted: &HashSet<String>,
) -> Result<(), String> {
    let (host, port, path) = match split_http_target(target) {
        Ok(parts) => parts,
        Err(reason) => {
            refuse(&mut client, "400 Bad Request", &reason);
            return Err(reason);
        }
    };
    let mut upstream = match connect_allowed(app_data, bot_id, &host, port, granted) {
        Ok(stream) => stream,
        Err(reason) => {
            refuse(&mut client, "403 Forbidden", &reason);
            return Err(reason);
        }
    };
    let text = String::from_utf8_lossy(head);
    let request = forwarded_head(method, &path, version, &text);
    upstream
        .write_all(request.as_bytes())
        .and_then(|()| upstream.write_all(extra))
        .and_then(|()| upstream.flush())
        .map_err(|error| error.to_string())?;
    relay(client, upstream);
    Ok(())
}

fn relay(client: TcpStream, upstream: TcpStream) {
    let (Ok(mut client_read), Ok(mut upstream_read)) = (client.try_clone(), upstream.try_clone())
    else {
        return;
    };
    let mut upstream_write = upstream;
    let mut client_write = client;
    let to_upstream = thread::spawn(move || {
        let _ = std::io::copy(&mut client_read, &mut upstream_write);
        let _ = upstream_write.shutdown(Shutdown::Write);
    });
    let _ = std::io::copy(&mut upstream_read, &mut client_write);
    let _ = client_write.shutdown(Shutdown::Write);
    let _ = to_upstream.join();
}

#[cfg(test)]
#[path = "proxy_tests.rs"]
mod tests;
