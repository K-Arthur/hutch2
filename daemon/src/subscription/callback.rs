//! The loopback listener the browser returns to. It binds 127.0.0.1 only,
//! answers nothing but the one callback path, ignores requests whose state
//! does not match the attempt (so a stray or hostile local request cannot end
//! a real sign-in), and stops after the first matching callback, a cancel,
//! or the attempt's deadline.

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::config::{CALLBACK_PATH, Deps};
use super::encoding::parse_query;
use super::signin::{self, Callback, Pending};
use super::store;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Phase {
    Pending,
    Exchanging,
    Connected {
        email: Option<String>,
        plan_usage: bool,
    },
    Failed {
        code: String,
        message: String,
    },
    Cancelled,
    Expired,
}

impl Phase {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Exchanging => "exchanging",
            Self::Connected { .. } => "connected",
            Self::Failed { .. } => "failed",
            Self::Cancelled => "cancelled",
            Self::Expired => "expired",
        }
    }

    pub fn is_open(&self) -> bool {
        matches!(self, Self::Pending | Self::Exchanging)
    }
}

pub struct Attempt {
    pub app_data: PathBuf,
    pub deps: Deps,
    pub pending: Pending,
    pub phase: Arc<Mutex<Phase>>,
    pub cancel: Arc<AtomicBool>,
}

enum Handled {
    KeepWaiting,
    Done,
}

pub fn serve(listener: TcpListener, attempt: Attempt) {
    let outcome = listener.set_nonblocking(true);
    if let Err(error) = outcome {
        set(
            &attempt.phase,
            failed("callback_unavailable", error.to_string()),
        );
        return;
    }
    loop {
        if attempt.cancel.load(Ordering::SeqCst) {
            finish_if_open(&attempt.phase, Phase::Cancelled);
            return;
        }
        if store::now() > attempt.pending.expires_at {
            finish_if_open(&attempt.phase, Phase::Expired);
            return;
        }
        match listener.accept() {
            Ok((stream, _)) => {
                if let Handled::Done = handle(stream, &attempt) {
                    return;
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(error) => {
                set(
                    &attempt.phase,
                    failed("callback_unavailable", error.to_string()),
                );
                return;
            }
        }
    }
}

fn handle(mut stream: TcpStream, attempt: &Attempt) -> Handled {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let Some(target) = read_target(&stream) else {
        respond(
            &mut stream,
            400,
            "Bad request",
            "This address only serves Hutch's sign-in.",
        );
        return Handled::KeepWaiting;
    };
    let (path, query) = target.split_once('?').unwrap_or((target.as_str(), ""));
    if path != CALLBACK_PATH {
        respond(
            &mut stream,
            404,
            "Not found",
            "This address only serves Hutch's sign-in.",
        );
        return Handled::KeepWaiting;
    }
    let Some(callback) = parse_callback(query) else {
        respond(
            &mut stream,
            400,
            "Bad request",
            "The sign-in reply could not be read.",
        );
        return Handled::KeepWaiting;
    };
    if !same(callback.state.as_deref(), &attempt.pending.state) {
        respond(
            &mut stream,
            400,
            "Sign-in link mismatch",
            "This reply does not belong to the sign-in Hutch started. Close this tab.",
        );
        return Handled::KeepWaiting;
    }
    finish(&mut stream, attempt, &callback);
    Handled::Done
}

fn finish(stream: &mut TcpStream, attempt: &Attempt, callback: &Callback) {
    set(&attempt.phase, Phase::Exchanging);
    match signin::complete(&attempt.app_data, &attempt.deps, &attempt.pending, callback) {
        Ok(record) => {
            let plan_usage = record
                .scopes
                .iter()
                .any(|scope| scope == super::config::PLAN_SCOPE);
            set(
                &attempt.phase,
                Phase::Connected {
                    email: record.email,
                    plan_usage,
                },
            );
            respond(
                stream,
                200,
                "Signed in",
                "Hutch is connected to your ChatGPT account. You can close this tab.",
            );
        }
        Err(error) => {
            set(&attempt.phase, failed(error.code, error.message));
            respond(
                stream,
                200,
                "Sign-in did not finish",
                "Return to Hutch to see what happened.",
            );
        }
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

fn parse_callback(query: &str) -> Option<Callback> {
    let pairs = parse_query(query).ok()?;
    let take = |name: &str| {
        pairs
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.clone())
    };
    Some(Callback {
        state: take("state"),
        code: take("code"),
        error: take("error"),
        client_id: take("client_id"),
        scope: take("scope"),
    })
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

fn respond(stream: &mut TcpStream, status: u16, title: &str, message: &str) {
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

fn failed(code: impl Into<String>, message: impl Into<String>) -> Phase {
    Phase::Failed {
        code: code.into(),
        message: message.into(),
    }
}

fn set(phase: &Mutex<Phase>, value: Phase) {
    if let Ok(mut current) = phase.lock() {
        *current = value;
    }
}

fn finish_if_open(phase: &Mutex<Phase>, value: Phase) {
    if let Ok(mut current) = phase.lock()
        && current.is_open()
    {
        *current = value;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn callbacks_parse_and_state_compares_exactly() {
        let callback = parse_callback("code=abc&state=s1&client_id=oaiapp_x&scope=openid%20email")
            .expect("callback");
        assert_eq!(callback.code.as_deref(), Some("abc"));
        assert_eq!(callback.scope.as_deref(), Some("openid email"));
        assert!(same(Some("s1"), "s1"));
        assert!(!same(Some("s2"), "s1"));
        assert!(!same(Some("s1x"), "s1"));
        assert!(!same(None, "s1"));
    }
}
