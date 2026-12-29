//! Explicit mail transport for verification and reset links.
//!
//! Delivery runs an operator-configured argv program (for example
//! `["/usr/sbin/sendmail", "-t"]`) and writes the RFC 5322 message to its
//! standard input. There is no built-in fake delivery: when no command is
//! configured, token endpoints return a clear `mail_unavailable` error.

use std::io::Write;
use std::process::{Command, Stdio};

use crate::auth::config::AuthConfig;
use crate::error::ApiError;

pub fn send_mail(config: &AuthConfig, to: &str, subject: &str, body: &str) -> Result<(), ApiError> {
    let argv = config
        .mail_command
        .as_ref()
        .filter(|argv| !argv.is_empty())
        .ok_or_else(|| {
            ApiError::new(
                503,
                "mail_unavailable",
                "email delivery is not configured on this service",
            )
        })?;
    validate_header(to, "recipient")?;
    validate_header(subject, "subject")?;
    let message = format!(
        "To: {to}\r\nSubject: {subject}\r\nMIME-Version: 1.0\r\nContent-Type: text/plain; charset=utf-8\r\n\r\n{body}\r\n"
    );
    let mut child = Command::new(&argv[0])
        .args(&argv[1..])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| mail_unavailable())?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(message.as_bytes())
            .map_err(|_| mail_unavailable())?;
    }
    let status = child.wait().map_err(|_| mail_unavailable())?;
    if !status.success() {
        return Err(mail_unavailable());
    }
    Ok(())
}

fn validate_header(value: &str, label: &str) -> Result<(), ApiError> {
    if value.is_empty()
        || value.len() > 320
        || value
            .chars()
            .any(|ch| ch == '\r' || ch == '\n' || ch.is_control())
    {
        return Err(ApiError::bad_request(format!(
            "the mail {label} is invalid"
        )));
    }
    Ok(())
}

fn mail_unavailable() -> ApiError {
    ApiError::new(
        503,
        "mail_unavailable",
        "the configured mail transport could not deliver the message",
    )
}
