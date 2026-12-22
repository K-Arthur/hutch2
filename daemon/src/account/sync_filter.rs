//! Secret exclusion for the encrypted sync bundle.
//!
//! Credentials live in the OS keychain or the process environment; config
//! files carry only `keychain:`/`env:` references. This filter enforces that
//! at the bundle boundary: secret-named JSON fields are dropped, reference
//! fields not shaped like keychain/env references are replaced, and common
//! secret token shapes are redacted from text and JSON values.

use crate::json::{self, Json};

const REF_KEYS: &[&str] = &[
    "credential_ref",
    "key_ref",
    "password_ref",
    "smtp_password_ref",
    "secret_ref",
];

const SECRET_PATTERNS: &[&str] = &[
    "sk-",
    "rk_",
    "ghp_",
    "github_pat_",
    "xoxb-",
    "xoxp-",
    "AIza",
    "AKIA",
    "-----BEGIN ",
];

pub fn sanitize_file(relative: &str, bytes: &[u8]) -> Vec<u8> {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return bytes.to_vec();
    };
    if relative.ends_with(".json")
        && let Ok(value) = json::parse(text)
    {
        return filter_json(&value, None).to_string().into_bytes();
    }
    if contains_secret_pattern(text) {
        return b"[redacted: sync file contained a secret pattern]".to_vec();
    }
    bytes.to_vec()
}

fn filter_json(value: &Json, key: Option<&str>) -> Json {
    if let Some(key) = key {
        if is_ref_key(key) {
            return match value.as_str() {
                Some(text) if is_reference(text) => Json::String(text.to_string()),
                _ => Json::String("[redacted]".to_string()),
            };
        }
        if is_secret_key(key) {
            return Json::String("[redacted]".to_string());
        }
    }
    match value {
        Json::String(text) => {
            if contains_secret_pattern(text) {
                Json::String("[redacted]".to_string())
            } else {
                Json::String(text.clone())
            }
        }
        Json::Array(items) => {
            Json::Array(items.iter().map(|item| filter_json(item, key)).collect())
        }
        Json::Object(entries) => Json::Object(
            entries
                .iter()
                .filter(|(name, _)| !is_secret_key(name) || is_ref_key(name))
                .map(|(name, item)| (name.clone(), filter_json(item, Some(name))))
                .collect(),
        ),
        other => other.clone(),
    }
}

fn is_ref_key(key: &str) -> bool {
    REF_KEYS.iter().any(|name| key.eq_ignore_ascii_case(name))
}

fn is_reference(value: &str) -> bool {
    value.starts_with("keychain:") || value.starts_with("env:")
}

fn is_secret_key(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.contains("secret")
        || lower.contains("password")
        || lower.contains("token")
        || lower.contains("api_key")
        || lower.contains("apikey")
        || lower.contains("private_key")
        || lower.contains("access_key")
        || lower == "authorization"
}

fn contains_secret_pattern(text: &str) -> bool {
    SECRET_PATTERNS.iter().any(|pattern| {
        if *pattern == "sk-" {
            text.contains("sk-") && text.contains("sk-test")
                || text
                    .split(|c: char| c.is_whitespace() || c == '"' || c == ',')
                    .any(|word| word.starts_with("sk-") && word.len() > 6)
        } else if *pattern == "-----BEGIN " {
            text.contains("PRIVATE KEY-----")
                && (text.contains("BEGIN PRIVATE KEY")
                    || text.contains("BEGIN RSA PRIVATE KEY")
                    || text.contains("BEGIN EC PRIVATE KEY"))
        } else {
            text.contains(pattern)
        }
    })
}
