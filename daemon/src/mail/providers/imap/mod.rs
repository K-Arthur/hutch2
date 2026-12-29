//! IMAP/SMTP configuration and curl-backed protocol transport. Passwords
//! travel on curl's stdin config only and never appear in argv or errors.

use std::io::Write;
use std::process::{Command, Stdio};

use crate::json::Json;

use super::super::credentials;
use super::super::service::MailService;
use super::super::types::{MailError, MailResult};
use super::super::util;

mod actions;
mod ops;
mod parse;
mod read;
#[cfg(test)]
mod tests;
mod thread;

pub use actions::{apply_action, undo_action};
pub use ops::{folders, prepare, reconcile_sent, revoke, send_as, send_prepared, test, validate};
pub use parse::{extract_literal, listed_folders, protocol_error};
pub use read::search;
pub use thread::thread;

#[derive(Clone, Debug)]
pub struct ImapConfig {
    pub account_id: Option<String>,
    pub email: String,
    pub imap_host: String,
    pub imap_port: u16,
    pub imap_tls: bool,
    pub imap_username: String,
    pub password: String,
    pub smtp_host: String,
    pub smtp_port: u16,
    pub smtp_tls: bool,
    pub smtp_username: String,
    pub smtp_password: String,
    pub from_address: String,
    pub display_name: Option<String>,
    pub warnings: Vec<String>,
}

pub fn config_from_account(service: &MailService, account: &Json) -> MailResult<ImapConfig> {
    let id = util::str_field(account, "id");
    let saved = credentials::load_password(&*service.credentials, id)?;
    let email = util::str_field(account, "email").to_string();
    let password = saved.password;
    let smtp_password = saved.smtp_password.unwrap_or_else(|| password.clone());
    Ok(ImapConfig {
        account_id: None,
        imap_host: util::str_field(account, "imap_host").to_string(),
        imap_port: account
            .get("imap_port")
            .and_then(Json::as_u64)
            .unwrap_or(993) as u16,
        imap_tls: account
            .get("imap_tls")
            .and_then(Json::as_bool)
            .unwrap_or(true),
        imap_username: util::opt_str(account, "imap_username").unwrap_or_else(|| email.clone()),
        password,
        smtp_host: util::str_field(account, "smtp_host").to_string(),
        smtp_port: account
            .get("smtp_port")
            .and_then(Json::as_u64)
            .unwrap_or(465) as u16,
        smtp_tls: account
            .get("smtp_tls")
            .and_then(Json::as_bool)
            .unwrap_or(true),
        smtp_username: util::opt_str(account, "smtp_username").unwrap_or_else(|| email.clone()),
        smtp_password,
        from_address: util::opt_str(account, "from_address").unwrap_or_else(|| email.clone()),
        email,
        display_name: util::opt_str(account, "display_name"),
        warnings: Vec::new(),
    })
}

pub fn config_from_payload(body: &Json) -> MailResult<ImapConfig> {
    util::reject_unknown(
        body,
        &[
            "email",
            "display_name",
            "imap_host",
            "imap_port",
            "imap_tls",
            "imap_username",
            "password",
            "smtp_host",
            "smtp_port",
            "smtp_tls",
            "smtp_username",
            "smtp_password",
            "from_address",
            "allow_plaintext",
            "account_id",
        ],
        "IMAP account",
    )?;
    let email = util::normalize_email(&util::required_text(body, "email", "IMAP account")?)?;
    let password = util::required_text(body, "password", "IMAP account")?;
    if password.len() > 1024 {
        return Err(MailError::bad_request("password is too long"));
    }
    let endpoints = parse_endpoints(body)?;
    let (imap_username, smtp_username, smtp_password, from_address) =
        parse_identities(body, &email, &password)?;
    Ok(ImapConfig {
        account_id: parse_account_id(body)?,
        email,
        imap_host: endpoints.imap_host,
        imap_port: endpoints.imap_port,
        imap_tls: endpoints.imap_tls,
        imap_username,
        password,
        smtp_host: endpoints.smtp_host,
        smtp_port: endpoints.smtp_port,
        smtp_tls: endpoints.smtp_tls,
        smtp_username,
        smtp_password,
        from_address,
        display_name: util::optional_text(body, "display_name", "IMAP account")?,
        warnings: endpoints.warnings,
    })
}

fn parse_account_id(body: &Json) -> MailResult<Option<String>> {
    let account_id = util::optional_text(body, "account_id", "IMAP account")?;
    if let Some(id) = &account_id
        && (id.is_empty()
            || id.len() > 120
            || !id
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_')))
    {
        return Err(MailError::bad_request("account_id is malformed"));
    }
    Ok(account_id)
}

fn parse_identities(
    body: &Json,
    email: &str,
    password: &str,
) -> MailResult<(String, String, String, String)> {
    let imap_username = util::optional_text(body, "imap_username", "IMAP account")?
        .unwrap_or_else(|| email.to_string());
    let smtp_username = util::optional_text(body, "smtp_username", "IMAP account")?
        .unwrap_or_else(|| imap_username.clone());
    let smtp_password = util::optional_text(body, "smtp_password", "IMAP account")?
        .unwrap_or_else(|| password.to_string());
    let from_address = util::optional_text(body, "from_address", "IMAP account")?
        .unwrap_or_else(|| email.to_string());
    util::normalize_email(&from_address)?;
    Ok((imap_username, smtp_username, smtp_password, from_address))
}

struct Endpoints {
    imap_host: String,
    imap_port: u16,
    imap_tls: bool,
    smtp_host: String,
    smtp_port: u16,
    smtp_tls: bool,
    warnings: Vec<String>,
}

fn parse_endpoints(body: &Json) -> MailResult<Endpoints> {
    let imap_host = host_field(body, "imap_host")?;
    let smtp_host = host_field(body, "smtp_host")?;
    let imap_port = util::optional_u16(body, "imap_port", Some(993))?
        .ok_or_else(|| MailError::bad_request("imap_port is required"))?;
    let smtp_port = util::optional_u16(body, "smtp_port", Some(465))?
        .ok_or_else(|| MailError::bad_request("smtp_port is required"))?;
    let imap_tls = util::optional_bool(body, "imap_tls", "IMAP account")?.unwrap_or(true);
    let smtp_tls = util::optional_bool(body, "smtp_tls", "IMAP account")?.unwrap_or(true);
    let allow_plain =
        util::optional_bool(body, "allow_plaintext", "IMAP account")?.unwrap_or(false);
    let mut warnings = Vec::new();
    check_tls("IMAP", &imap_host, imap_tls, allow_plain, &mut warnings)?;
    check_tls("SMTP", &smtp_host, smtp_tls, allow_plain, &mut warnings)?;
    Ok(Endpoints {
        imap_host,
        imap_port,
        imap_tls,
        smtp_host,
        smtp_port,
        smtp_tls,
        warnings,
    })
}

fn host_field(body: &Json, key: &str) -> MailResult<String> {
    let value = util::required_text(body, key, "IMAP account")?;
    if value.contains(char::is_whitespace)
        || value.contains('/')
        || value.contains('@')
        || value.len() > 255
    {
        return Err(MailError::bad_request(format!("{key} is not a valid host")));
    }
    Ok(value)
}

fn is_loopback(host: &str) -> bool {
    matches!(
        host.trim_matches(['[', ']']).to_ascii_lowercase().as_str(),
        "localhost" | "127.0.0.1" | "::1"
    )
}

fn check_tls(
    label: &str,
    host: &str,
    tls: bool,
    allow_plain: bool,
    warnings: &mut Vec<String>,
) -> MailResult<()> {
    if tls {
        return Ok(());
    }
    if !is_loopback(host) && !allow_plain {
        return Err(MailError::bad_request(format!(
            "{label} TLS is required for {host}; pass allow_plaintext: true only for an explicit local/non-TLS opt-in"
        )));
    }
    if !is_loopback(host) {
        warnings.push(format!(
            "{label} plaintext connection to {host} was explicitly requested; credentials cross the network unencrypted"
        ));
    }
    Ok(())
}

pub(super) fn scheme(tls: bool, port: u16) -> (&'static str, bool) {
    if !tls {
        ("imap", false)
    } else if port == 993 {
        ("imaps", false)
    } else {
        ("imap", true)
    }
}

fn curl_imap_config(config: &ImapConfig, folder: &str, command: &str) -> String {
    let (scheme, starttls) = scheme(config.imap_tls, config.imap_port);
    let url = format!(
        "{scheme}://{}:{}/{}",
        config.imap_host,
        config.imap_port,
        util::url_encode(folder)
    );
    let escape = crate::channels::compose::curl_escape;
    let mut text = format!(
        "silent\nshow-error\nmax-time = \"20\"\nurl = \"{}\"\nuser = \"{}:{}\"\nrequest = \"{}\"\n",
        escape(&url),
        escape(&config.imap_username),
        escape(&config.password),
        escape(command),
    );
    if starttls {
        text.push_str("ssl-reqd\n");
    }
    text
}

pub(super) fn imap_raw(config: &ImapConfig, folder: &str, command: &str) -> MailResult<Vec<u8>> {
    let curl_config = curl_imap_config(config, folder, command);
    run_curl(&curl_config, &[], &config.password)
}

pub(super) fn imap_command(
    config: &ImapConfig,
    folder: &str,
    command: &str,
) -> MailResult<Vec<u8>> {
    let output = imap_raw(config, folder, command)?;
    if let Some(error) = protocol_error(&output) {
        return Err(MailError::new(
            502,
            "imap_command_failed",
            format!("IMAP refused the command: {error}"),
        ));
    }
    Ok(output)
}

pub(super) fn run_curl(config: &str, args: &[&str], password: &str) -> MailResult<Vec<u8>> {
    let mut command = Command::new("curl");
    command.args(["--config", "-"]).args(args);
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().map_err(|error| {
        MailError::provider("mail_unreachable", format!("cannot run curl: {error}"))
    })?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(config.as_bytes()).map_err(|error| {
            MailError::provider(
                "mail_unreachable",
                format!("cannot pass config to curl: {error}"),
            )
        })?;
    }
    let output = child.wait_with_output().map_err(|error| {
        MailError::provider("mail_unreachable", format!("curl did not finish: {error}"))
    })?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).replace(password, "[redacted]");
        return Err(classify_curl_error(&stderr));
    }
    Ok(output.stdout)
}

pub(super) fn classify_curl_error(stderr: &str) -> MailError {
    let lowered = stderr.to_ascii_lowercase();
    let line: String = stderr
        .lines()
        .next()
        .unwrap_or("curl failed")
        .chars()
        .take(180)
        .collect();
    if lowered.contains("535")
        || lowered.contains("authentication")
        || lowered.contains("login failed")
        || lowered.contains("invalid credentials")
        || lowered.contains("auth")
    {
        return MailError::new(
            409,
            "auth_failed",
            format!("mail server refused the credentials: {line}"),
        );
    }
    if lowered.contains("resolve")
        || lowered.contains("connect")
        || lowered.contains("timed out")
        || lowered.contains("timeout")
        || lowered.contains("network")
    {
        return MailError::provider(
            "mail_unreachable",
            format!("mail server unreachable: {line}"),
        );
    }
    MailError::new(
        502,
        "mail_protocol_failed",
        format!("mail server error: {line}"),
    )
}

pub(super) fn escape_quoted(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

pub fn revoke_account(_account: &Json) -> Json {
    Json::object(vec![
        ("attempted", Json::from(false)),
        ("revoked", Json::from(false)),
        (
            "error",
            Json::string("IMAP/SMTP accounts have no OAuth grant to revoke"),
        ),
    ])
}
