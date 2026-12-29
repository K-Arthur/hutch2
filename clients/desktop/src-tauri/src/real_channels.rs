use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::{keychain, setup};

const TELEGRAM_REF: &str = "keychain:hutch/telegram/bot-token";
const EMAIL_REF: &str = "keychain:hutch/email/password";

/// Daemon channel configuration lives at `<app-data>/channels/config.json` and
/// is read by the daemon worker at startup. The desktop form maps onto that
/// exact schema and keeps credentials only in the OS keychain.
pub fn config_path(app_data: &Path) -> PathBuf {
    app_data.join("channels").join("config.json")
}

fn load_config(app_data: &Path) -> Value {
    fs::read_to_string(config_path(app_data))
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}))
}

fn credential_present(reference: &str) -> bool {
    if let Some(name) = reference.strip_prefix("env:") {
        return std::env::var(name).is_ok_and(|value| !value.trim().is_empty());
    }
    keychain::exists(reference)
}

pub fn list_channels(app_data: &Path) -> Value {
    let raw = load_config(app_data);
    let telegram = raw.get("telegram").cloned().unwrap_or_else(|| json!({}));
    let email = raw.get("email").cloned().unwrap_or_else(|| json!({}));
    let tg_ref = telegram
        .get("credential_ref")
        .and_then(Value::as_str)
        .unwrap_or(TELEGRAM_REF);
    let email_ref = email
        .get("password_ref")
        .and_then(Value::as_str)
        .unwrap_or(EMAIL_REF);
    json!({
        "telegram": {
            "enabled": telegram.get("enabled").and_then(Value::as_bool).unwrap_or(false),
            "paired_user_id": telegram.get("paired_user_id").and_then(Value::as_str).unwrap_or(""),
            "chat_id": telegram.get("chat_id").and_then(Value::as_str).unwrap_or(""),
            "approval_alerts": telegram.get("approval_alerts").and_then(Value::as_bool).unwrap_or(false),
            "approval_alerts_ready": telegram.get("approval_alerts").and_then(Value::as_bool).unwrap_or(false)
                && telegram.get("chat_id").and_then(Value::as_str).is_some_and(|id| !id.is_empty())
                && telegram.get("paired_user_id").and_then(Value::as_str).is_some_and(|id| !id.is_empty()),
            "api_base_url": telegram.get("api_base_url").and_then(Value::as_str).unwrap_or("https://api.telegram.org"),
            "credential_ref": tg_ref,
            "token_in_keychain": credential_present(tg_ref),
            "poll_timeout_secs": telegram.get("poll_timeout_secs").and_then(Value::as_u64).unwrap_or(1),
        },
        "email": {
            "enabled": email.get("enabled").and_then(Value::as_bool).unwrap_or(false),
            "imap_host": email.get("imap_host").and_then(Value::as_str).unwrap_or(""),
            "imap_port": email.get("imap_port").and_then(Value::as_u64).unwrap_or(993),
            "imap_tls": email.get("imap_tls").and_then(Value::as_bool).unwrap_or(true),
            "folder": email.get("folder").and_then(Value::as_str).unwrap_or("INBOX"),
            "username": email.get("username").and_then(Value::as_str).unwrap_or(""),
            "password_ref": email_ref,
            "password_in_keychain": credential_present(email_ref),
            "smtp_host": email.get("smtp_host").cloned().unwrap_or(Value::Null),
            "smtp_port": email.get("smtp_port").and_then(Value::as_u64).unwrap_or(465),
            "smtp_tls": email.get("smtp_tls").and_then(Value::as_bool).unwrap_or(true),
            "from_address": email.get("from_address").cloned().unwrap_or(Value::Null),
            "paired_address": email.get("paired_address").and_then(Value::as_str).unwrap_or(""),
            "subject_marker": email.get("subject_marker").cloned().unwrap_or(Value::Null),
            "poll_interval_ms": email.get("poll_interval_ms").and_then(Value::as_u64).unwrap_or(1000),
        },
        "rules": [
            { "label": "Start a job", "value": "Yes", "note": "Your message becomes a job chat. Never auto-approves." },
            { "label": "Answer an approval", "value": "Buttons only", "note": "One tap in the paired private chat approves one time only. Typed replies never approve; lasting permissions stay on this computer or paired phone." },
            { "label": "Send results back", "value": "Summary only", "note": "Files and drafts open only on your devices." }
        ]
    })
}

fn text_field(payload: &Value, key: &str) -> String {
    payload
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string()
}

fn number_field(payload: &Value, key: &str, fallback: u64) -> u64 {
    payload
        .get(key)
        .and_then(|value| {
            value
                .as_u64()
                .or_else(|| value.as_str()?.parse::<u64>().ok())
        })
        .unwrap_or(fallback)
}

fn bool_field(payload: &Value, key: &str, fallback: bool) -> bool {
    payload
        .get(key)
        .and_then(Value::as_bool)
        .unwrap_or(fallback)
}

fn optional_text(payload: &Value, key: &str) -> Value {
    let text = text_field(payload, key);
    if text.is_empty() {
        Value::Null
    } else {
        json!(text)
    }
}

fn save_telegram(doc: &mut Value, payload: &Value) -> Result<(), String> {
    let enabled = bool_field(payload, "enabled", false);
    let paired = text_field(payload, "paired_user_id");
    if enabled && paired.is_empty() {
        return Err("A numeric Telegram user ID is required to enable the channel.".to_string());
    }
    if !paired.is_empty() && !paired.chars().all(|ch| ch.is_ascii_digit()) {
        return Err("The paired Telegram user ID must be numeric.".to_string());
    }
    let chat_id = text_field(payload, "chat_id");
    if !chat_id.is_empty() && !chat_id.chars().all(|ch| ch.is_ascii_digit()) {
        return Err("The authorized Telegram chat ID must be numeric.".to_string());
    }
    let approval_alerts = bool_field(payload, "approval_alerts", !chat_id.is_empty());
    if enabled && approval_alerts && chat_id.is_empty() {
        return Err(
            "Press Find me to capture the authorized private chat ID before enabling Telegram approval buttons."
                .to_string(),
        );
    }
    let reference = text_field(payload, "credential_ref");
    let reference = if reference.is_empty() {
        TELEGRAM_REF.to_string()
    } else {
        reference
    };
    let token = text_field(payload, "token");
    if !token.is_empty() {
        keychain::store_secret(&reference, "Hutch Telegram Bot", &token)?;
    }
    if enabled && !credential_present(&reference) {
        return Err(
            "Add the Telegram bot token to the OS keychain before enabling the channel."
                .to_string(),
        );
    }
    let api_base = text_field(payload, "api_base_url");
    let entry = json!({
        "enabled": enabled,
        "api_base_url": if api_base.is_empty() { "https://api.telegram.org".to_string() } else { api_base },
        "credential_ref": reference,
        "paired_user_id": paired,
        "chat_id": if chat_id.is_empty() { Value::Null } else { json!(chat_id) },
        "approval_alerts": approval_alerts,
        "poll_timeout_secs": number_field(payload, "poll_timeout_secs", 1),
    });
    if let Some(map) = doc.as_object_mut() {
        map.insert("telegram".to_string(), entry);
    }
    Ok(())
}

fn save_email(doc: &mut Value, payload: &Value) -> Result<(), String> {
    let enabled = bool_field(payload, "enabled", false);
    let imap_host = text_field(payload, "imap_host");
    let username = text_field(payload, "username");
    let paired_address = text_field(payload, "paired_address");
    if enabled && (imap_host.is_empty() || username.is_empty() || paired_address.is_empty()) {
        return Err(
            "IMAP host, username and paired address are required to enable email.".to_string(),
        );
    }
    let reference = text_field(payload, "password_ref");
    let reference = if reference.is_empty() {
        EMAIL_REF.to_string()
    } else {
        reference
    };
    let password = text_field(payload, "password");
    if !password.is_empty() {
        keychain::store_secret(&reference, "Hutch Email", &password)?;
    }
    if enabled && !credential_present(&reference) {
        return Err(
            "Add the mailbox password to the OS keychain before enabling email.".to_string(),
        );
    }
    let entry = json!({
        "enabled": enabled,
        "imap_host": imap_host,
        "imap_port": number_field(payload, "imap_port", 993),
        "imap_tls": bool_field(payload, "imap_tls", true),
        "folder": if text_field(payload, "folder").is_empty() { "INBOX".to_string() } else { text_field(payload, "folder") },
        "username": username,
        "password_ref": reference,
        "smtp_host": optional_text(payload, "smtp_host"),
        "smtp_port": number_field(payload, "smtp_port", 465),
        "smtp_tls": bool_field(payload, "smtp_tls", true),
        "from_address": optional_text(payload, "from_address"),
        "paired_address": paired_address,
        "subject_marker": optional_text(payload, "subject_marker"),
        "poll_interval_ms": number_field(payload, "poll_interval_ms", 1000),
    });
    if let Some(map) = doc.as_object_mut() {
        map.insert("email".to_string(), entry);
    }
    Ok(())
}

pub fn save_channel(app_data: &Path, payload: &Value) -> Result<Value, String> {
    let kind = payload
        .get("kind")
        .and_then(Value::as_str)
        .ok_or_else(|| "channel kind is required".to_string())?;
    let mut doc = load_config(app_data);
    if !doc.is_object() {
        doc = json!({});
    }
    if let Some(map) = doc.as_object_mut() {
        map.insert("version".to_string(), json!(2));
    }
    match kind {
        "telegram" => save_telegram(&mut doc, payload)?,
        "email" => save_email(&mut doc, payload)?,
        other => return Err(format!("unsupported channel kind {other}")),
    }
    let path = config_path(app_data);
    let encoded = serde_json::to_string_pretty(&doc)
        .map_err(|error| format!("cannot encode channel config: {error}"))?;
    setup::write_atomic(&path, &(encoded + "\n"))?;
    restrict_mode(&path);
    Ok(list_channels(app_data))
}

fn restrict_mode(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
    }
    #[cfg(not(unix))]
    let _ = path;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("hutch-channels-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create");
        dir
    }

    #[test]
    fn empty_config_reads_as_disabled_channels() {
        let dir = temp("empty");
        let view = list_channels(&dir);
        assert_eq!(view["telegram"]["enabled"], false);
        assert_eq!(view["email"]["enabled"], false);
        assert_eq!(view["rules"].as_array().map(|items| items.len()), Some(3));
    }

    #[test]
    fn saving_a_disabled_channel_writes_the_daemon_schema_without_secrets() {
        let dir = temp("save");
        let view = save_channel(
            &dir,
            &json!({
                "kind": "telegram",
                "enabled": false,
                "paired_user_id": "123456",
                "chat_id": "5001",
                "approval_alerts": true,
                "api_base_url": "https://api.telegram.org"
            }),
        )
        .expect("save");
        assert_eq!(view["telegram"]["paired_user_id"], "123456");
        assert_eq!(view["telegram"]["chat_id"], "5001");
        assert_eq!(view["telegram"]["approval_alerts"], true);
        assert_eq!(view["telegram"]["approval_alerts_ready"], true);
        let text = fs::read_to_string(config_path(&dir)).expect("config");
        let parsed: Value = serde_json::from_str(&text).expect("json");
        assert_eq!(parsed["version"], 2);
        assert_eq!(parsed["telegram"]["paired_user_id"], "123456");
        assert_eq!(parsed["telegram"]["chat_id"], "5001");
        assert_eq!(parsed["telegram"]["approval_alerts"], true);
        assert_eq!(parsed["telegram"]["credential_ref"], TELEGRAM_REF);
        assert!(!text.contains("bot-token\": \"1"));
    }

    #[test]
    fn enabling_without_a_credential_or_pair_is_refused() {
        let dir = temp("refuse");
        let no_pair = save_channel(&dir, &json!({ "kind": "telegram", "enabled": true }));
        assert!(no_pair.expect_err("pair required").contains("user ID"));
        let bad_pair = save_channel(
            &dir,
            &json!({ "kind": "telegram", "enabled": true, "paired_user_id": "@alice" }),
        );
        assert!(bad_pair.expect_err("numeric").contains("numeric"));
        let bad_chat = save_channel(
            &dir,
            &json!({ "kind": "telegram", "enabled": false, "paired_user_id": "123", "chat_id": "abc" }),
        );
        assert!(bad_chat.expect_err("chat numeric").contains("chat ID"));
        let no_chat = save_channel(
            &dir,
            &json!({ "kind": "telegram", "enabled": true, "paired_user_id": "123", "approval_alerts": true }),
        );
        assert!(no_chat.expect_err("chat required").contains("chat ID"));
        let no_password = save_channel(
            &dir,
            &json!({
                "kind": "email",
                "enabled": true,
                "imap_host": "imap.example.com",
                "username": "me@example.com",
                "paired_address": "me@example.com"
            }),
        );
        assert!(no_password.expect_err("password").contains("keychain"));
        assert!(!config_path(&dir).exists(), "a refused save wrote a config");
    }
}
