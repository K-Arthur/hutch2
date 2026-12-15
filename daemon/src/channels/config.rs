use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::json::{self, Json};
use crate::provider::SystemCredentials;
use crate::provider::credentials::CredentialStore;
use crate::supervisor::paths;

const TELEGRAM_BASE: &str = "https://api.telegram.org";
const TELEGRAM_TOKEN_REF: &str = "keychain:hutch/telegram/bot-token";
const EMAIL_PASSWORD_REF: &str = "keychain:hutch/email/password";

#[derive(Clone, Debug)]
pub struct TelegramSettings {
    pub enabled: bool,
    pub api_base_url: String,
    pub credential_ref: String,
    pub paired_user_id: String,
    pub poll_timeout_secs: u64,
}

#[derive(Clone, Debug)]
pub struct EmailSettings {
    pub enabled: bool,
    pub imap_host: String,
    pub imap_port: u16,
    pub imap_tls: bool,
    pub folder: String,
    pub username: String,
    pub password_ref: String,
    pub smtp_host: Option<String>,
    pub smtp_port: u16,
    pub smtp_tls: bool,
    pub smtp_username: Option<String>,
    pub smtp_password_ref: Option<String>,
    pub from_address: Option<String>,
    pub paired_address: String,
    pub subject_marker: Option<String>,
    pub poll_interval_ms: u64,
}

#[derive(Clone, Debug, Default)]
pub struct ChannelsConfig {
    pub telegram: Option<TelegramSettings>,
    pub email: Option<EmailSettings>,
}

pub fn channels_dir(app_data: &Path) -> PathBuf {
    app_data.join("channels")
}

pub fn config_path(app_data: &Path) -> PathBuf {
    channels_dir(app_data).join("config.json")
}

pub fn load_config(app_data: &Path) -> Result<ChannelsConfig, String> {
    let path = config_path(app_data);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(ChannelsConfig::default());
        }
        Err(error) => return Err(format!("cannot read {}: {error}", path.display())),
    };
    let value = json::parse(&text).map_err(|error| format!("invalid channel config: {error}"))?;
    parse_config(&value)
}

pub fn save_config(app_data: &Path, config: &ChannelsConfig) -> Result<(), String> {
    let mut entries = vec![("version".to_string(), Json::from(1))];
    if let Some(telegram) = &config.telegram {
        entries.push(("telegram".to_string(), telegram_json(telegram)));
    }
    if let Some(email) = &config.email {
        entries.push(("email".to_string(), email_json(email)));
    }
    let path = config_path(app_data);
    paths::write_atomic(&path, &Json::Object(entries).to_string())
        .map_err(|error| format!("cannot write {}: {error}", path.display()))?;
    restrict_mode(&path);
    Ok(())
}

fn restrict_mode(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    #[cfg(not(unix))]
    let _ = path;
}

pub fn parse_config(value: &Json) -> Result<ChannelsConfig, String> {
    let object = value
        .as_object()
        .ok_or_else(|| "channel config must be an object".to_string())?;
    for (key, _) in object {
        if !matches!(key.as_str(), "version" | "telegram" | "email") {
            return Err(format!("unknown channel config field {key}"));
        }
    }
    let telegram = match value.get("telegram") {
        None | Some(Json::Null) => None,
        Some(section) => Some(parse_telegram(section)?),
    };
    let email = match value.get("email") {
        None | Some(Json::Null) => None,
        Some(section) => Some(parse_email(section)?),
    };
    Ok(ChannelsConfig { telegram, email })
}

fn parse_telegram(value: &Json) -> Result<TelegramSettings, String> {
    let object = value
        .as_object()
        .ok_or_else(|| "telegram config must be an object".to_string())?;
    let allowed = [
        "enabled",
        "api_base_url",
        "credential_ref",
        "paired_user_id",
        "poll_timeout_secs",
    ];
    reject_unknown(object, &allowed)?;
    let paired_user_id = match value.get("paired_user_id") {
        Some(Json::String(text)) if !text.trim().is_empty() => text.trim().to_string(),
        Some(Json::Int(number)) => number.to_string(),
        Some(Json::Float(_)) => {
            return Err("telegram.paired_user_id must be a numeric ID, not a float".to_string());
        }
        Some(_) => return Err("telegram.paired_user_id must be a numeric ID".to_string()),
        None => return Err("telegram.paired_user_id is required".to_string()),
    };
    Ok(TelegramSettings {
        enabled: bool_field(value, "enabled", true)?,
        api_base_url: string_field(value, "api_base_url", TELEGRAM_BASE)?,
        credential_ref: string_field(value, "credential_ref", TELEGRAM_TOKEN_REF)?,
        paired_user_id,
        poll_timeout_secs: u64_field(value, "poll_timeout_secs", 1)?,
    })
}

fn parse_email(value: &Json) -> Result<EmailSettings, String> {
    let object = value
        .as_object()
        .ok_or_else(|| "email config must be an object".to_string())?;
    let allowed = [
        "enabled",
        "imap_host",
        "imap_port",
        "imap_tls",
        "folder",
        "username",
        "password_ref",
        "smtp_host",
        "smtp_port",
        "smtp_tls",
        "smtp_username",
        "smtp_password_ref",
        "from_address",
        "paired_address",
        "subject_marker",
        "poll_interval_ms",
    ];
    reject_unknown(object, &allowed)?;
    let imap_host = required_string(value, "imap_host")?;
    let username = required_string(value, "username")?;
    let paired_address = required_string(value, "paired_address")?;
    Ok(EmailSettings {
        enabled: bool_field(value, "enabled", true)?,
        imap_host,
        imap_port: u16_field(value, "imap_port", 993)?,
        imap_tls: bool_field(value, "imap_tls", true)?,
        folder: string_field(value, "folder", "INBOX")?,
        username,
        password_ref: string_field(value, "password_ref", EMAIL_PASSWORD_REF)?,
        smtp_host: optional_string(value, "smtp_host")?,
        smtp_port: u16_field(value, "smtp_port", 465)?,
        smtp_tls: bool_field(value, "smtp_tls", true)?,
        smtp_username: optional_string(value, "smtp_username")?,
        smtp_password_ref: optional_string(value, "smtp_password_ref")?,
        from_address: optional_string(value, "from_address")?,
        paired_address,
        subject_marker: optional_string(value, "subject_marker")?,
        poll_interval_ms: u64_field(value, "poll_interval_ms", 1000)?,
    })
}

fn telegram_json(settings: &TelegramSettings) -> Json {
    Json::object(vec![
        ("enabled", Json::from(settings.enabled)),
        ("api_base_url", Json::string(&settings.api_base_url)),
        ("credential_ref", Json::string(&settings.credential_ref)),
        ("paired_user_id", Json::string(&settings.paired_user_id)),
        ("poll_timeout_secs", Json::from(settings.poll_timeout_secs)),
    ])
}

fn email_json(settings: &EmailSettings) -> Json {
    Json::object(vec![
        ("enabled", Json::from(settings.enabled)),
        ("imap_host", Json::string(&settings.imap_host)),
        ("imap_port", Json::from(u32::from(settings.imap_port))),
        ("imap_tls", Json::from(settings.imap_tls)),
        ("folder", Json::string(&settings.folder)),
        ("username", Json::string(&settings.username)),
        ("password_ref", Json::string(&settings.password_ref)),
        ("smtp_host", Json::from(settings.smtp_host.clone())),
        ("smtp_port", Json::from(u32::from(settings.smtp_port))),
        ("smtp_tls", Json::from(settings.smtp_tls)),
        ("smtp_username", Json::from(settings.smtp_username.clone())),
        (
            "smtp_password_ref",
            Json::from(settings.smtp_password_ref.clone()),
        ),
        ("from_address", Json::from(settings.from_address.clone())),
        ("paired_address", Json::string(&settings.paired_address)),
        (
            "subject_marker",
            Json::from(settings.subject_marker.clone()),
        ),
        ("poll_interval_ms", Json::from(settings.poll_interval_ms)),
    ])
}

fn reject_unknown(object: &[(String, Json)], allowed: &[&str]) -> Result<(), String> {
    for (key, _) in object {
        if !allowed.contains(&key.as_str()) {
            return Err(format!("unknown channel config field {key}"));
        }
    }
    Ok(())
}

fn required_string(value: &Json, key: &str) -> Result<String, String> {
    value
        .get(key)
        .and_then(Json::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
        .ok_or_else(|| format!("{key} is required"))
}

fn string_field(value: &Json, key: &str, default: &str) -> Result<String, String> {
    match value.get(key) {
        None | Some(Json::Null) => Ok(default.to_string()),
        Some(Json::String(text)) if !text.trim().is_empty() => Ok(text.trim().to_string()),
        Some(Json::String(_)) => Err(format!("{key} must not be empty")),
        Some(_) => Err(format!("{key} must be a string")),
    }
}

fn optional_string(value: &Json, key: &str) -> Result<Option<String>, String> {
    match value.get(key) {
        None | Some(Json::Null) => Ok(None),
        Some(Json::String(text)) if text.trim().is_empty() => Ok(None),
        Some(Json::String(text)) => Ok(Some(text.trim().to_string())),
        Some(_) => Err(format!("{key} must be a string")),
    }
}

fn bool_field(value: &Json, key: &str, default: bool) -> Result<bool, String> {
    match value.get(key) {
        None | Some(Json::Null) => Ok(default),
        Some(Json::Bool(flag)) => Ok(*flag),
        Some(_) => Err(format!("{key} must be a boolean")),
    }
}

fn u64_field(value: &Json, key: &str, default: u64) -> Result<u64, String> {
    match value.get(key) {
        None | Some(Json::Null) => Ok(default),
        Some(Json::Int(number)) if *number >= 0 => Ok(*number as u64),
        Some(_) => Err(format!("{key} must be a non-negative integer")),
    }
}

fn u16_field(value: &Json, key: &str, default: u16) -> Result<u16, String> {
    let number = u64_field(value, key, u64::from(default))?;
    u16::try_from(number).map_err(|_| format!("{key} is out of range"))
}

pub fn resolve_credential(reference: &str) -> Result<String, String> {
    SystemCredentials.resolve(reference)
}

pub fn clear_credential(reference: &str) -> Result<(), String> {
    if reference.starts_with("env:") {
        return Ok(());
    }
    let rest = reference
        .strip_prefix("keychain:")
        .ok_or_else(|| format!("credential {reference} is not a keychain reference"))?;
    let parts: Vec<&str> = rest.split('/').collect();
    if parts.len() < 2 || parts.len() > 3 || parts.iter().any(|part| part.is_empty()) {
        return Err(format!(
            "credential {reference} must be keychain:<service>/<provider>[/<bot>]"
        ));
    }
    let mut command = Command::new("secret-tool");
    command.args(["clear", "service", parts[0], "provider", parts[1]]);
    if let Some(bot) = parts.get(2) {
        command.args(["bot", bot]);
    }
    let output = command
        .stdin(Stdio::null())
        .output()
        .map_err(|error| format!("secret-tool clear failed for {reference}: {error}"))?;
    if output.status.success() {
        return Ok(());
    }
    let detail = String::from_utf8_lossy(&output.stderr).trim().to_string();
    Err(if detail.is_empty() {
        format!("the OS keychain could not clear {reference}")
    } else {
        format!("the OS keychain could not clear {reference}: {detail}")
    })
}
