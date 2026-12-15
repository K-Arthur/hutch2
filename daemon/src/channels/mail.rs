use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

use super::compose::{curl_escape, encode_folder};
use super::config::{EmailSettings, channels_dir};
use super::mime::{body_text, header_map};

static CONFIG_COUNTER: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug)]
pub struct MailHeader {
    pub uid: u32,
    pub from: String,
    pub subject: String,
    pub message_id: Option<String>,
    pub in_reply_to: Option<String>,
    pub references: Vec<String>,
}

struct TempFile {
    path: PathBuf,
}

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

pub fn search_unseen(settings: &EmailSettings, password: &str) -> Result<Vec<u32>, String> {
    let config = imap_config(settings, password);
    let output = run_curl(&config, &["--request", "UID SEARCH UNSEEN"], password)?;
    let text = String::from_utf8_lossy(&output);
    let mut uids = Vec::new();
    for line in text.lines() {
        let Some(rest) = line.trim().strip_prefix("* SEARCH") else {
            continue;
        };
        for token in rest.split_whitespace() {
            if let Ok(uid) = token.parse::<u32>() {
                uids.push(uid);
            }
        }
    }
    uids.sort_unstable();
    uids.dedup();
    Ok(uids)
}

pub fn fetch_header(
    settings: &EmailSettings,
    password: &str,
    uid: u32,
) -> Result<MailHeader, String> {
    let command = format!(
        "UID FETCH {uid} BODY.PEEK[HEADER.FIELDS (FROM SUBJECT MESSAGE-ID IN-REPLY-TO REFERENCES DATE)]"
    );
    let bytes = fetch_literal(settings, password, &command)?;
    let map = header_map(&bytes);
    Ok(MailHeader {
        uid,
        from: map.get("from").cloned().unwrap_or_default(),
        subject: map.get("subject").cloned().unwrap_or_default(),
        message_id: map.get("message-id").map(|value| normalize_id(value)),
        in_reply_to: map.get("in-reply-to").map(|value| normalize_id(value)),
        references: map
            .get("references")
            .map(|value| parse_ids(value))
            .unwrap_or_default(),
    })
}

pub fn fetch_body(settings: &EmailSettings, password: &str, uid: u32) -> Result<String, String> {
    let bytes = fetch_literal(settings, password, &format!("UID FETCH {uid} BODY.PEEK[]"))?;
    Ok(body_text(&bytes))
}

fn fetch_literal(
    settings: &EmailSettings,
    password: &str,
    command: &str,
) -> Result<Vec<u8>, String> {
    let config = imap_config(settings, password);
    let output = run_curl(&config, &["--request", command], password)?;
    extract_literal(&output).ok_or_else(|| "IMAP fetch response carried no literal".to_string())
}

pub struct OutgoingMail<'a> {
    pub to: &'a str,
    pub subject: &'a str,
    pub body: &'a str,
    pub in_reply_to: Option<&'a str>,
    pub references: &'a [String],
}

pub fn send_mail(
    app_data: &Path,
    settings: &EmailSettings,
    password: &str,
    mail: &OutgoingMail<'_>,
) -> Result<(), String> {
    let host = settings
        .smtp_host
        .as_deref()
        .ok_or_else(|| "outbound email is not configured (smtp_host is unset)".to_string())?;
    let from = settings
        .from_address
        .as_deref()
        .unwrap_or(&settings.username);
    let message = super::compose::compose_message(
        from,
        mail.to,
        mail.subject,
        mail.body,
        mail.in_reply_to,
        mail.references,
    );
    let config = smtp_config(settings, host, from, mail.to, password);
    let message_file = write_temp_message(app_data, message.as_bytes())?;
    let path = message_file.path.to_string_lossy().to_string();
    run_curl(&config, &["--upload-file", &path], password).map(|_| ())
}

pub fn sender_address(from: &str) -> String {
    let address = match (from.find('<'), from.rfind('>')) {
        (Some(start), Some(end)) if end > start => from[start + 1..end].trim(),
        _ => from.trim(),
    };
    address.to_ascii_lowercase()
}

pub fn thread_key(header: &MailHeader) -> String {
    if let Some(last) = header.references.last() {
        return last.clone();
    }
    if let Some(parent) = &header.in_reply_to {
        return parent.clone();
    }
    if let Some(message_id) = &header.message_id {
        return message_id.clone();
    }
    format!("uid-{}", header.uid)
}

pub fn reply_references(header: &MailHeader) -> Vec<String> {
    let mut chain = header.references.clone();
    if let Some(parent) = &header.in_reply_to
        && !chain.contains(parent)
    {
        chain.push(parent.clone());
    }
    chain
}

pub fn message_id_for(uid: u32, header: &MailHeader) -> String {
    header
        .message_id
        .clone()
        .unwrap_or_else(|| format!("uid-{uid}@hutch.local"))
}

fn normalize_id(value: &str) -> String {
    value
        .trim()
        .trim_start_matches('<')
        .trim_end_matches('>')
        .trim()
        .to_string()
}

fn parse_ids(value: &str) -> Vec<String> {
    let mut ids = Vec::new();
    for token in value.split_whitespace() {
        let id = normalize_id(token);
        if !id.is_empty() {
            ids.push(id);
        }
    }
    ids
}

fn imap_config(settings: &EmailSettings, password: &str) -> String {
    let scheme = if settings.imap_tls { "imaps" } else { "imap" };
    let url = format!(
        "{scheme}://{}:{}/{}",
        settings.imap_host,
        settings.imap_port,
        encode_folder(&settings.folder)
    );
    format!(
        "silent\nshow-error\nmax-time = \"15\"\nurl = \"{}\"\nuser = \"{}:{}\"\n",
        curl_escape(&url),
        curl_escape(&settings.username),
        curl_escape(password)
    )
}

fn smtp_config(
    settings: &EmailSettings,
    host: &str,
    from: &str,
    to: &str,
    password: &str,
) -> String {
    let scheme = if settings.smtp_tls && settings.smtp_port == 465 {
        "smtps"
    } else {
        "smtp"
    };
    let username = settings
        .smtp_username
        .as_deref()
        .unwrap_or(&settings.username);
    let mut content = format!(
        "silent\nshow-error\nmax-time = \"15\"\nurl = \"{scheme}://{host}:{}\"\nmail-from = \"{}\"\nmail-rcpt = \"{}\"\n",
        settings.smtp_port,
        curl_escape(from),
        curl_escape(to)
    );
    if !username.is_empty() {
        content.push_str(&format!(
            "user = \"{}:{}\"\n",
            curl_escape(username),
            curl_escape(password)
        ));
    }
    if settings.smtp_tls && settings.smtp_port != 465 {
        content.push_str("ssl-reqd\n");
    }
    content
}

fn write_temp_message(app_data: &Path, data: &[u8]) -> Result<TempFile, String> {
    let dir = channels_dir(app_data);
    std::fs::create_dir_all(&dir)
        .map_err(|error| format!("cannot create {}: {error}", dir.display()))?;
    let path = dir.join(format!(
        ".mail-{}-{}",
        std::process::id(),
        CONFIG_COUNTER.fetch_add(1, Ordering::SeqCst)
    ));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(&path)
        .map_err(|error| format!("cannot create mail file: {error}"))?;
    file.write_all(data)
        .map_err(|error| format!("cannot write mail file: {error}"))?;
    Ok(TempFile { path })
}

fn run_curl(config: &str, args: &[&str], password: &str) -> Result<Vec<u8>, String> {
    let mut command = Command::new("curl");
    command.args(["--config", "-"]);
    command.args(args);
    command.stdin(Stdio::piped());
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = command
        .spawn()
        .map_err(|error| format!("cannot run curl: {error}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(config.as_bytes())
            .map_err(|error| format!("cannot pass config to curl: {error}"))?;
    }
    let output = child
        .wait_with_output()
        .map_err(|error| format!("curl did not finish: {error}"))?;
    if !output.status.success() {
        let code = output.status.code().unwrap_or(-1);
        let stderr = String::from_utf8_lossy(&output.stderr);
        let first = stderr
            .lines()
            .next()
            .unwrap_or("")
            .replace(password, "<redacted>");
        return Err(format!("curl exited with status {code}: {first}"));
    }
    Ok(output.stdout)
}

fn extract_literal(output: &[u8]) -> Option<Vec<u8>> {
    let mut index = 0;
    while index < output.len() {
        if output[index] != b'{' {
            index += 1;
            continue;
        }
        let mut cursor = index + 1;
        while cursor < output.len() && output[cursor].is_ascii_digit() {
            cursor += 1;
        }
        if cursor == index + 1 || output.get(cursor) != Some(&b'}') {
            index += 1;
            continue;
        }
        let size_text = std::str::from_utf8(&output[index + 1..cursor]).ok()?;
        let size = size_text.parse::<usize>().ok()?;
        cursor += 1;
        if output.get(cursor) == Some(&b'\r') {
            cursor += 1;
        }
        if output.get(cursor) == Some(&b'\n') {
            cursor += 1;
        }
        let end = cursor.checked_add(size)?;
        if end <= output.len() {
            return Some(output[cursor..end].to_vec());
        }
        index = cursor;
    }
    None
}
