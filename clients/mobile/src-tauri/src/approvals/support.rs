//! Formatting and validation helpers shared by the approval commands.

use std::time::{SystemTime, UNIX_EPOCH};

const MAX_PROMPT_CHARS: usize = 120;
const STANDING_DAYS_SECONDS: u64 = 7 * 24 * 3600;

pub(super) fn clean_detail(value: &str) -> String {
    value
        .chars()
        .filter(|ch| !ch.is_control())
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

pub(super) fn fallback(value: &str, default: &str) -> String {
    let clean = clean_detail(value);
    if clean.is_empty() {
        default.to_string()
    } else {
        clean
    }
}

pub(super) fn truncate_chars(value: &str, max: usize) -> String {
    if value.chars().count() <= max {
        return value.to_string();
    }
    let mut out: String = value.chars().take(max).collect();
    out = out.trim_end().to_string();
    out.push_str("...");
    out
}

pub(super) fn confirmation_prompt_text(base: &str) -> String {
    let clean = clean_detail(base);
    let clipped = truncate_chars(clean.trim_end_matches('.'), MAX_PROMPT_CHARS);
    format!("{clipped}. Use your fingerprint, face or phone PIN.")
}

pub(super) fn standing_expires_at() -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0);
    format_rfc3339(now.saturating_add(STANDING_DAYS_SECONDS as i64))
}

pub(super) fn format_rfc3339(seconds: i64) -> String {
    let days = seconds.div_euclid(86_400);
    let rem = seconds.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    let hour = rem / 3_600;
    let minute = (rem % 3_600) / 60;
    let second = rem % 60;
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let shifted = days + 719_468;
    let era = if shifted >= 0 {
        shifted
    } else {
        shifted - 146_096
    } / 146_097;
    let day_of_era = shifted - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let mp = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    let year = year + if month <= 2 { 1 } else { 0 };
    (year, month as u32, day as u32)
}

pub(super) fn validate_approval_id(value: &str) -> Result<(), String> {
    let valid = !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'));
    if valid {
        Ok(())
    } else {
        Err("invalid_request:the approval id is malformed".into())
    }
}

pub(super) fn validate_decision(value: &str) -> Result<(), String> {
    if matches!(value, "approve_once" | "approve_class" | "deny") {
        Ok(())
    } else {
        Err("invalid_decision:that choice is not offered for this approval".into())
    }
}

pub(super) fn private_id(approval_id: &str) -> bool {
    approval_id.starts_with("private-approval-")
}

pub(super) fn is_private_approval(approval: &serde_json::Value) -> bool {
    private_id(text_at(approval, "/id").as_str())
        || text_at(approval, "/run_id").starts_with("private-")
}

pub(super) fn private_refusal() -> String {
    "private_approval_not_available:private runs stay on your computer".into()
}

pub(super) fn text_at(value: &serde_json::Value, pointer: &str) -> String {
    value
        .pointer(pointer)
        .and_then(serde_json::Value::as_str)
        .unwrap_or("")
        .to_string()
}

/// Standard base64 for the picture data URI sent to the phone webview.
pub(super) fn base64_encode(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let first = chunk[0];
        let second = chunk.get(1).copied().unwrap_or(0);
        let third = chunk.get(2).copied().unwrap_or(0);
        out.push(ALPHABET[(first >> 2) as usize] as char);
        out.push(ALPHABET[(((first & 0x03) << 4) | (second >> 4)) as usize] as char);
        out.push(if chunk.len() > 1 {
            ALPHABET[(((second & 0x0f) << 2) | (third >> 6)) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            ALPHABET[(third & 0x3f) as usize] as char
        } else {
            '='
        });
    }
    out
}
