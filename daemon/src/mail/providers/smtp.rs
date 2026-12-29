//! SMTP over curl: STARTTLS/SMTPS auth check and multipart message upload.
//! Passwords stay on curl's stdin config; temporary messages are 0600.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::mail::service::MailService;
use crate::mail::store;
use crate::mail::types::{MailError, MailResult};

use super::imap::classify_curl_error;

struct TempMessage {
    path: PathBuf,
}

impl Drop for TempMessage {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

fn scheme(tls: bool, port: u16) -> (&'static str, bool) {
    if !tls {
        ("smtp", false)
    } else if port == 465 {
        ("smtps", false)
    } else {
        ("smtp", true)
    }
}

fn escape(value: &str) -> String {
    crate::channels::compose::curl_escape(value)
}

fn base_config(host: &str, port: u16, tls: bool, username: &str, password: &str) -> String {
    let (scheme, starttls) = scheme(tls, port);
    let mut config = format!(
        "silent\nshow-error\nmax-time = \"30\"\nurl = \"{scheme}://{}:{port}\"\n",
        escape(host)
    );
    if !username.is_empty() {
        config.push_str(&format!(
            "user = \"{}:{}\"\n",
            escape(username),
            escape(password)
        ));
    }
    if starttls {
        config.push_str("ssl-reqd\n");
    }
    config
}

pub fn validate(
    host: &str,
    port: u16,
    tls: bool,
    username: &str,
    password: &str,
) -> MailResult<()> {
    let mut config = base_config(host, port, tls, username, password);
    config.push_str("request = \"NOOP\"\n");
    let output = run(&config, password, "smtp")?;
    let _ = output;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub fn send(
    service: &MailService,
    host: &str,
    port: u16,
    tls: bool,
    username: &str,
    password: &str,
    from: &str,
    recipients: &[String],
    raw: &[u8],
) -> MailResult<()> {
    if recipients.is_empty() {
        return Err(MailError::bad_request(
            "an SMTP send needs at least one recipient",
        ));
    }
    let temp = write_temp(&service.app_data, raw)?;
    let mut config = base_config(host, port, tls, username, password);
    config.push_str(&format!("mail-from = \"{}\"\n", escape(from)));
    for recipient in recipients {
        config.push_str(&format!("mail-rcpt = \"{}\"\n", escape(recipient)));
    }
    config.push_str(&format!(
        "upload-file = \"{}\"\n",
        escape(&temp.path.to_string_lossy())
    ));
    let _ = run(&config, password, "smtp")?;
    drop(temp);
    Ok(())
}

fn write_temp(app_data: &Path, raw: &[u8]) -> MailResult<TempMessage> {
    let dir = store::mail_dir(app_data);
    std::fs::create_dir_all(&dir).map_err(|error| {
        MailError::new(
            503,
            "store_unavailable",
            format!("cannot create mail folder: {error}"),
        )
    })?;
    let path = dir.join(format!(".smtp-{}", store::new_id("send")));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&path).map_err(|error| {
        MailError::new(
            503,
            "store_unavailable",
            format!("cannot create message file: {error}"),
        )
    })?;
    file.write_all(raw).map_err(|error| {
        MailError::new(
            503,
            "store_unavailable",
            format!("cannot write message file: {error}"),
        )
    })?;
    Ok(TempMessage { path })
}

fn run(config: &str, password: &str, label: &str) -> MailResult<Vec<u8>> {
    let mut child = Command::new("curl")
        .args(["--config", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| {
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
        let mut error = classify_curl_error(&stderr);
        if error.code == "auth_failed" {
            error.code = "smtp_auth_failed".to_string();
        } else if error.code == "mail_unreachable" {
            error.code = "smtp_unreachable".to_string();
        }
        let _ = label;
        return Err(error);
    }
    Ok(output.stdout)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smtp_scheme_uses_implicit_tls_only_on_465() {
        assert_eq!(scheme(true, 465).0, "smtps");
        assert_eq!(scheme(true, 587).0, "smtp");
        assert!(scheme(true, 587).1);
        assert_eq!(scheme(false, 25).0, "smtp");
        assert!(!scheme(false, 25).1);
    }
}
