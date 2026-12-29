//! Redacts credential-shaped values from approval card text and arguments.
//!
//! Approval arguments can contain tokens, passwords or secret env references.
//! The transcript still holds the original record; only the desktop view is
//! redacted, and every redaction increments a count the card shows explicitly.

use serde_json::{Value, json};

pub struct Redacted {
    pub text: String,
    pub hidden: usize,
}

pub fn redact_text(text: &str) -> Redacted {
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
    Redacted {
        text: out.join(" "),
        hidden,
    }
}

fn is_secret_flag(token: &str) -> bool {
    token.starts_with("--") && looks_like_secret_key(token.trim_start_matches('-'))
}

fn is_secret_header_prefix(token: &str) -> bool {
    token.ends_with(':') && looks_like_secret_key(token.trim_end_matches(':'))
}

pub fn redact_json(value: &Value) -> (Value, usize) {
    let mut hidden = 0;
    let cleaned = redact_json_inner(value, &mut hidden);
    (cleaned, hidden)
}

fn redact_json_inner(value: &Value, hidden: &mut usize) -> Value {
    match value {
        Value::String(text) => {
            let result = redact_text(text);
            *hidden += result.hidden;
            Value::String(result.text)
        }
        Value::Array(items) => Value::Array(
            items
                .iter()
                .map(|item| redact_json_inner(item, hidden))
                .collect(),
        ),
        Value::Object(entries) => {
            let mut output = serde_json::Map::new();
            for (key, item) in entries {
                if looks_like_secret_key(key) && item.is_string() && !is_placeholder(item) {
                    *hidden += 1;
                    output.insert(key.clone(), json!("[hidden]"));
                } else {
                    output.insert(key.clone(), redact_json_inner(item, hidden));
                }
            }
            Value::Object(output)
        }
        other => other.clone(),
    }
}

fn is_placeholder(value: &Value) -> bool {
    value
        .as_str()
        .is_some_and(|text| text.starts_with('[') && text.ends_with(']'))
}

fn redact_assignment(token: &str) -> (String, usize) {
    for separator in ['=', ':'] {
        let Some((key, value)) = token.split_once(separator) else {
            continue;
        };
        if value.is_empty()
            || is_placeholder(&Value::String(value.to_string()))
            || !looks_like_secret_key(key)
        {
            continue;
        }
        return (format!("{key}{separator}[hidden]"), 1);
    }
    (token.to_string(), 0)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secret_values_are_hidden_and_counted() {
        let result = redact_text("API_KEY=abc123 Bearer eyJhbGciOi env.GITHUB_TOKEN");
        assert_eq!(result.hidden, 3, "{}", result.text);
        assert!(!result.text.contains("abc123"));
        assert!(!result.text.contains("eyJhbGciOi"));
        assert!(!result.text.contains("env.GITHUB_TOKEN"));
    }

    #[test]
    fn json_secret_fields_are_replaced() {
        let (value, hidden) = redact_json(&json!({
            "path": "notes.txt",
            "api_key": "top-secret",
            "nested": { "token": "abc" }
        }));
        assert_eq!(hidden, 2);
        assert_eq!(value["path"], "notes.txt");
        assert_eq!(value["api_key"], "[hidden]");
        assert_eq!(value["nested"]["token"], "[hidden]");
    }

    #[test]
    fn header_flags_colons_and_json_shaped_tokens_are_hidden() {
        let result = redact_text(
            "Authorization: Bearer abc --token secret KEY=\"quoted\" API_KEY: value {\"api_key\":\"xyz\"}",
        );
        assert!(result.hidden >= 5, "{}", result.text);
        assert!(!result.text.contains("abc"));
        assert!(!result.text.contains("secret"));
        assert!(!result.text.contains("quoted"));
        assert!(!result.text.contains("xyz"));
    }

    #[test]
    fn ordinary_text_keeps_paths_and_urls() {
        let result = redact_text("path: notes.txt url: https://example.test/a");
        assert_eq!(result.hidden, 0);
        assert_eq!(result.text, "path: notes.txt url: https://example.test/a");
    }
}
