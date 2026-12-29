//! Safe, bounded rendering for Telegram approval prompts.
//!
//! Arguments and summaries are untrusted: they can carry credentials or be
//! very long. Prompts show a redacted, truncated sentence and never the raw
//! tool arguments. Callback data carries an opaque random token, never an
//! argument or a raw approval id.

use crate::json::Json;
use crate::policy::{Approval, ApprovalState};
use crate::time::duration_until;

const TITLE_LIMIT: usize = 96;
const SUMMARY_LIMIT: usize = 360;
const TOKEN_BYTES: usize = 16;

pub fn callback_token() -> Result<String, String> {
    let mut bytes = [0u8; TOKEN_BYTES];
    getrandom::fill(&mut bytes)
        .map_err(|_| "the system random source is unavailable".to_string())?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

pub fn inline_keyboard(token: &str) -> Json {
    let rows = vec![Json::Array(vec![
        callback_button("Approve once", &format!("approval:{token}:approve")),
        callback_button("Deny", &format!("approval:{token}:deny")),
    ])];
    Json::object(vec![("inline_keyboard", Json::Array(rows))])
}

fn callback_button(text: &str, data: &str) -> Json {
    Json::object(vec![
        ("text", Json::String(text.to_string())),
        ("callback_data", Json::String(data.to_string())),
    ])
}

pub fn render_prompt(approval: &Approval) -> String {
    let title = title_for(approval);
    let sentence = sentence_for(approval);
    let risk = risk_label(&approval.action_class);
    let expiry = expires_phrase(approval);
    format!(
        "Waiting on you · Telegram\n{title}\n{sentence}\n{risk} risk. {expiry}.\nOnly you can answer, from this private chat. One-time decision only."
    )
}

pub fn render_settled(approval: &Approval) -> String {
    let title = title_for(approval);
    let outcome = match approval.state {
        ApprovalState::Approved => match approval.decided_by.as_deref() {
            Some("telegram") => "Approved once on Telegram. Hutch is continuing.",
            Some("phone") => "Approved once on your phone. Hutch is continuing.",
            _ => "Approved once on this computer. Hutch is continuing.",
        },
        ApprovalState::Denied => match approval.decided_by.as_deref() {
            Some("telegram") => "Denied on Telegram. Nothing ran.",
            Some("phone") => "Denied on your phone. Nothing ran.",
            _ => "Denied on this computer. Nothing ran.",
        },
        ApprovalState::Expired => "Expired before a decision. Nothing ran.",
        ApprovalState::Withdrawn => {
            "Withdrawn because the request was cancelled or the run ended. Nothing ran."
        }
        ApprovalState::Pending => "Still waiting on you.",
    };
    format!("{title}\n{outcome}")
}

pub fn title_for(approval: &Approval) -> String {
    let target = if approval.target_value.trim().is_empty() {
        approval.summary.trim()
    } else {
        approval.target_value.trim()
    };
    let target = redact_sensitive(target);
    let target = truncate(&target, TITLE_LIMIT);
    if target.is_empty() {
        return format!("Approval for {}", approval.action_tool);
    }
    let verb = match approval.action_class.as_str() {
        "delete" => "delete",
        "write" => "write",
        "read" => "read",
        "execute" => "run",
        "send" => "send to",
        "network" => "call",
        "install" => "install",
        "configure" => "change settings for",
        "pay" => "pay",
        "sign" => "sign",
        _ => return format!("Hutch wants to use {} on {}", approval.action_tool, target),
    };
    format!("Hutch wants to {verb} {target}")
}

pub fn sentence_for(approval: &Approval) -> String {
    let cleaned = collapse(&redact_sensitive(&approval.summary));
    if cleaned.is_empty() {
        return format!(
            "{} action with {}.",
            capitalize(&approval.action_class),
            approval.action_tool
        );
    }
    truncate(&cleaned, SUMMARY_LIMIT)
}

pub fn risk_label(class: &str) -> &'static str {
    match class {
        "read" => "Low",
        "write" | "execute" | "network" | "install" | "configure" => "Medium",
        _ => "High",
    }
}

fn expires_phrase(approval: &Approval) -> String {
    match approval.state {
        ApprovalState::Expired => "Expired".to_string(),
        ApprovalState::Denied => "Denied".to_string(),
        ApprovalState::Approved => "Approved".to_string(),
        ApprovalState::Withdrawn => "Withdrawn".to_string(),
        ApprovalState::Pending => match duration_until(&approval.expires_at) {
            Some(duration) if duration.as_secs() == 0 => "Expires in under a minute".to_string(),
            Some(duration) => {
                let minutes = duration.as_secs().div_ceil(60).max(1);
                format!("Expires in {minutes} min")
            }
            None => "Expiry not recorded".to_string(),
        },
    }
}

/// Hide credential-shaped tokens; this is a bounded best-effort scrub, not a
/// proof that no secret can ever appear in free-form arguments.
pub fn redact_sensitive(text: &str) -> String {
    redact_tokens(text).0
}

fn redact_tokens(text: &str) -> (String, usize) {
    let tokens: Vec<&str> = text.split_whitespace().collect();
    let mut out = Vec::new();
    let mut hidden = 0;
    let mut index = 0;
    while index < tokens.len() {
        let token = tokens[index];
        if token.eq_ignore_ascii_case("Bearer") {
            out.push("Bearer".to_string());
            if index + 1 < tokens.len() {
                out.push("[hidden]".to_string());
                hidden += 1;
                index += 2;
            } else {
                index += 1;
            }
            continue;
        }
        if is_secret_flag(token) || is_secret_header_prefix(token) {
            out.push(token.to_string());
            if index + 2 < tokens.len() && tokens[index + 1].eq_ignore_ascii_case("Bearer") {
                out.push("Bearer".to_string());
                out.push("[hidden]".to_string());
                hidden += 1;
                index += 3;
            } else if index + 1 < tokens.len() {
                out.push("[hidden]".to_string());
                hidden += 1;
                index += 2;
            } else {
                index += 1;
            }
            continue;
        }
        if is_secret_env_ref(token) || has_secret_prefix(token) {
            out.push("[hidden]".to_string());
            hidden += 1;
            index += 1;
            continue;
        }
        let (cleaned, count) = redact_assignment(token);
        hidden += count;
        out.push(cleaned);
        index += 1;
    }
    (out.join(" "), hidden)
}

fn is_secret_flag(token: &str) -> bool {
    token.starts_with("--") && looks_like_secret_key(token.trim_start_matches('-'))
}

fn is_secret_header_prefix(token: &str) -> bool {
    token.ends_with(':') && looks_like_secret_key(token.trim_end_matches(':'))
}

fn redact_assignment(token: &str) -> (String, usize) {
    for separator in ['=', ':'] {
        let Some((key, value)) = token.split_once(separator) else {
            continue;
        };
        if value.is_empty() || !looks_like_secret_key(key) || is_placeholder(value) {
            continue;
        }
        return (format!("{key}{separator}[hidden]"), 1);
    }
    (token.to_string(), 0)
}

fn is_placeholder(value: &str) -> bool {
    value.starts_with('[') && value.ends_with(']')
}

fn looks_like_secret_key(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    let trimmed = lower.trim_matches(|character: char| !character.is_ascii_alphanumeric());
    [
        "token",
        "secret",
        "password",
        "passwd",
        "api_key",
        "apikey",
        "authorization",
        "credential",
    ]
    .iter()
    .any(|needle| trimmed.contains(needle))
        || trimmed == "key"
        || trimmed.ends_with("_key")
        || trimmed.ends_with("-key")
}

fn is_secret_env_ref(token: &str) -> bool {
    let trimmed = token.trim_matches(|character: char| {
        matches!(character, ',' | ';' | '"' | '\'' | ')' | '(' | ']' | '[')
    });
    trimmed
        .strip_prefix("env.")
        .or_else(|| trimmed.strip_prefix("$env:"))
        .is_some_and(looks_like_secret_key)
}

fn has_secret_prefix(token: &str) -> bool {
    let trimmed = token.trim_matches(|character: char| {
        matches!(character, ',' | ';' | '"' | '\'' | ')' | '(' | ']' | '[')
    });
    if [
        "sk-",
        "ghp_",
        "github_pat_",
        "xoxb-",
        "xoxp-",
        "AKIA",
        "AIza",
        "eyJ",
    ]
    .iter()
    .any(|prefix| trimmed.starts_with(prefix))
    {
        return true;
    }
    trimmed.len() >= 24
        && trimmed.chars().any(|character| character.is_ascii_digit())
        && trimmed
            .chars()
            .any(|character| character.is_ascii_alphabetic())
        && trimmed
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "_-+=".contains(character))
}

fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn truncate(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let mut output: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    output.push('…');
    output
}

fn capitalize(text: &str) -> String {
    let mut characters = text.chars();
    match characters.next() {
        Some(first) => format!("{}{}", first.to_uppercase(), characters.as_str()),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_header_flags_colons_and_secret_values() {
        let redacted = redact_sensitive(
            "Authorization: Bearer abc123 --token secret KEY: value KEY=\"quoted\" API_KEY=xyz env.GITHUB_TOKEN",
        );
        assert!(!redacted.contains("abc123"), "{redacted}");
        assert!(!redacted.contains("secret"), "{redacted}");
        assert!(!redacted.contains("value"), "{redacted}");
        assert!(!redacted.contains("quoted"), "{redacted}");
        assert!(!redacted.contains("xyz"), "{redacted}");
        assert!(!redacted.contains("env.GITHUB_TOKEN"), "{redacted}");
        assert!(redacted.contains("[hidden]"), "{redacted}");
    }
}
