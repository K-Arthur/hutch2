//! The loopback redirect receiver. It binds 127.0.0.1 only, serves exactly one
//! path, accepts a reply only when `state` matches (constant-time) and hands
//! back the authorization code (and the RFC 9207 `iss` value when sent).
//! Anything else is answered and ignored so a stray request cannot end the
//! sign-in. Shared by Studio publishing accounts and MCP connectors.

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::subscription::encoding::parse_query;

pub const CALLBACK_PATH: &str = "/callback";

/// A state-matched authorization reply.
#[derive(Debug, PartialEq, Eq)]
pub struct Callback {
    pub code: String,
    /// The `iss` parameter (RFC 9207), when the server sent one.
    pub iss: Option<String>,
}

/// Why the wait ended without a code.
#[derive(Debug, PartialEq, Eq)]
pub enum Stop {
    Cancelled,
    Expired,
    /// The provider sent `error=` (the user said no, or the app is misconfigured).
    Denied(String),
    Unavailable(String),
}

pub fn bind(port: Option<u16>) -> Result<TcpListener, String> {
    TcpListener::bind(("127.0.0.1", port.unwrap_or(0))).map_err(|err| match port {
        Some(port) => format!("cannot listen on 127.0.0.1:{port}: {err}"),
        None => format!("cannot open a loopback port: {err}"),
    })
}

/// Block until a state-matched reply arrives, the deadline passes or the
/// attempt is cancelled.
pub fn wait_for_code(
    listener: &TcpListener,
    state: &str,
    deadline: Instant,
    cancel: &AtomicBool,
) -> Result<String, Stop> {
    wait_for_reply(listener, state, deadline, cancel).map(|reply| reply.code)
}

/// Like `wait_for_code`, keeping the reply's `iss` for issuer checks.
pub fn wait_for_reply(
    listener: &TcpListener,
    state: &str,
    deadline: Instant,
    cancel: &AtomicBool,
) -> Result<Callback, Stop> {
    listener
        .set_nonblocking(true)
        .map_err(|err| Stop::Unavailable(err.to_string()))?;
    loop {
        if cancel.load(Ordering::SeqCst) {
            return Err(Stop::Cancelled);
        }
        if Instant::now() >= deadline {
            return Err(Stop::Expired);
        }
        match listener.accept() {
            Ok((stream, _)) => {
                if let Some(outcome) = handle(stream, state) {
                    return outcome;
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(err) => return Err(Stop::Unavailable(err.to_string())),
        }
    }
}

/// What the browser is shown, and what (if anything) the sign-in learned from it.
struct Reply {
    status: u16,
    title: &'static str,
    text: &'static str,
    outcome: Option<Result<Callback, Stop>>,
}

fn refuse(status: u16, title: &'static str, text: &'static str) -> Reply {
    Reply {
        status,
        title,
        text,
        outcome: None,
    }
}

fn handle(mut stream: TcpStream, state: &str) -> Option<Result<Callback, Stop>> {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let reply = match read_target(&stream) {
        Some(target) => answer(&target, state),
        None => refuse(
            400,
            "Bad request",
            "This address only serves Hutch's sign-in.",
        ),
    };
    page(&mut stream, reply.status, reply.title, reply.text);
    reply.outcome
}

fn answer(target: &str, state: &str) -> Reply {
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    if path != CALLBACK_PATH {
        return refuse(
            404,
            "Not found",
            "This address only serves Hutch's sign-in.",
        );
    }
    let Ok(pairs) = parse_query(query) else {
        return refuse(400, "Bad request", "The sign-in reply could not be read.");
    };
    let take = |name: &str| {
        pairs
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    };
    if !same(take("state"), state) {
        return refuse(
            400,
            "Sign-in link mismatch",
            "This reply does not belong to the sign-in Hutch started. Close this tab.",
        );
    }
    if let Some(reason) = take("error") {
        let detail = take("error_description").unwrap_or(reason);
        return Reply {
            status: 200,
            title: "Sign-in not completed",
            text: "You can close this tab and return to Hutch.",
            outcome: Some(Err(Stop::Denied(detail.chars().take(200).collect()))),
        };
    }
    let Some(code) = take("code").filter(|code| !code.is_empty()) else {
        return refuse(400, "Bad request", "The sign-in reply had no code.");
    };
    Reply {
        status: 200,
        title: "Return to Hutch",
        text: "Hutch received the approval and is finishing the connection. You can close this tab.",
        outcome: Some(Ok(Callback {
            code: code.to_string(),
            iss: take("iss").map(str::to_string),
        })),
    }
}

fn read_target(stream: &TcpStream) -> Option<String> {
    let mut reader = BufReader::new(stream.try_clone().ok()?);
    let mut line = String::new();
    reader.read_line(&mut line).ok()?;
    let mut parts = line.split_whitespace();
    if parts.next()? != "GET" {
        return None;
    }
    let target = parts.next()?.to_string();
    loop {
        let mut header = String::new();
        if reader.read_line(&mut header).ok()? == 0 || header.trim().is_empty() {
            break;
        }
    }
    Some(target)
}

fn same(candidate: Option<&str>, expected: &str) -> bool {
    let Some(candidate) = candidate else {
        return false;
    };
    candidate.len() == expected.len()
        && candidate
            .bytes()
            .zip(expected.bytes())
            .fold(0u8, |difference, (a, b)| difference | (a ^ b))
            == 0
}

fn page(stream: &mut TcpStream, status: u16, title: &str, message: &str) {
    let body = format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><title>{title}</title></head>\
         <body style=\"font-family:system-ui,sans-serif;margin:3rem\"><h1>{title}</h1><p>{message}</p></body></html>"
    );
    let _ = write!(
        stream,
        "HTTP/1.1 {status} {title}\r\nContent-Type: text/html; charset=utf-8\r\n\
         Cache-Control: no-store\r\nReferrer-Policy: no-referrer\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.flush();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    fn get(port: u16, target: &str) -> String {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect");
        write!(stream, "GET {target} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").expect("write");
        let mut text = String::new();
        stream.read_to_string(&mut text).expect("read");
        text
    }

    fn serve(
        state: &'static str,
        wait: Duration,
    ) -> (u16, std::thread::JoinHandle<Result<String, Stop>>) {
        let listener = bind(None).expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let handle = std::thread::spawn(move || {
            let cancel = AtomicBool::new(false);
            wait_for_code(&listener, state, Instant::now() + wait, &cancel)
        });
        (port, handle)
    }

    #[test]
    fn a_state_matched_reply_returns_the_code_after_ignoring_stray_requests() {
        let (port, handle) = serve("good-state", Duration::from_secs(10));
        assert!(get(port, "/favicon.ico").starts_with("HTTP/1.1 404"));
        assert!(get(port, "/callback?code=x&state=wrong").starts_with("HTTP/1.1 400"));
        assert!(get(port, "/callback?state=good-state").starts_with("HTTP/1.1 400"));
        assert!(get(port, "/callback?code=abc%2F123&state=good-state").starts_with("HTTP/1.1 200"));
        assert_eq!(handle.join().expect("join"), Ok("abc/123".to_string()));
    }

    #[test]
    fn a_provider_error_ends_the_wait_with_the_reason() {
        let (port, handle) = serve("s", Duration::from_secs(10));
        let reply = get(
            port,
            "/callback?error=access_denied&error_description=User%20said%20no&state=s",
        );
        assert!(reply.starts_with("HTTP/1.1 200"));
        assert_eq!(
            handle.join().expect("join"),
            Err(Stop::Denied("User said no".to_string()))
        );
    }

    #[test]
    fn the_wait_expires_and_can_be_cancelled() {
        let listener = bind(None).expect("bind");
        let cancel = AtomicBool::new(false);
        let outcome = wait_for_code(
            &listener,
            "s",
            Instant::now() + Duration::from_millis(80),
            &cancel,
        );
        assert_eq!(outcome, Err(Stop::Expired));
        cancel.store(true, Ordering::SeqCst);
        let outcome = wait_for_code(
            &listener,
            "s",
            Instant::now() + Duration::from_secs(5),
            &cancel,
        );
        assert_eq!(outcome, Err(Stop::Cancelled));
    }

    #[test]
    fn only_loopback_is_bound_and_a_busy_port_is_reported() {
        let listener = bind(None).expect("bind");
        let address = listener.local_addr().expect("addr");
        assert!(address.ip().is_loopback());
        let clash = bind(Some(address.port())).expect_err("port already taken");
        assert!(clash.contains(&address.port().to_string()), "{clash}");
    }

    #[test]
    fn the_reply_keeps_the_issuer_for_mix_up_checks() {
        let listener = bind(None).expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let handle = std::thread::spawn(move || {
            let cancel = AtomicBool::new(false);
            let deadline = Instant::now() + Duration::from_secs(10);
            wait_for_reply(&listener, "s1", deadline, &cancel)
        });
        let target = "/callback?code=c1&state=s1&iss=https%3A%2F%2Fauth.example.com";
        assert!(get(port, target).starts_with("HTTP/1.1 200"));
        let reply = handle.join().expect("join").expect("reply");
        assert_eq!(reply.code, "c1");
        assert_eq!(reply.iss.as_deref(), Some("https://auth.example.com"));
    }
}
