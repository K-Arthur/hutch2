use crate::json::Json;
use crate::store::Total;

const CONTROL_TAGS: &[&str] = &[
    "<details",
    "</details",
    "<summary",
    "</summary",
    "<script",
    "</script",
    "<style",
    "</style",
];

pub fn text<'a>(value: &'a Json, key: &str) -> &'a str {
    value.get(key).and_then(Json::as_str).unwrap_or("")
}

pub fn event_type(event: &Json) -> &str {
    text(event, "type")
}

pub fn payload(event: &Json) -> &Json {
    event.get("payload").unwrap_or(&Json::Null)
}

pub fn line(out: &mut String, label: &str, value: &str) {
    out.push_str(&format!("- **{label}:** {}\n", escape_inline(value)));
}

pub fn opt_line(out: &mut String, label: &str, value: &str) {
    if !value.trim().is_empty() {
        line(out, label, value);
    }
}

pub fn normalize_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(character) = chars.next() {
        match character {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                out.push('\n');
            }
            '\n' | '\t' => out.push(character),
            character if character < ' ' || character == '\u{7f}' => out.push('\u{fffd}'),
            other => out.push(other),
        }
    }
    out
}

pub fn escape_inline(text: &str) -> String {
    let normalized = normalize_text(text);
    let mut out = String::with_capacity(normalized.len());
    let mut space = false;
    for character in normalized.chars() {
        match character {
            '\n' | '\t' | ' ' => {
                if !space {
                    out.push(' ');
                }
                space = true;
            }
            '&' => {
                out.push_str("&amp;");
                space = false;
            }
            '<' => {
                out.push_str("&lt;");
                space = false;
            }
            '>' => {
                out.push_str("&gt;");
                space = false;
            }
            '|' => {
                out.push_str("\\|");
                space = false;
            }
            other => {
                out.push(other);
                space = false;
            }
        }
    }
    out.trim().to_string()
}

pub fn escape_summary(text: &str) -> String {
    escape_inline(text).replace('"', "&quot;")
}

pub fn sanitize_markdown(text: &str) -> String {
    let normalized = normalize_text(text);
    let lower = normalized.to_ascii_lowercase();
    let mut out = String::with_capacity(normalized.len() + 16);
    let mut index = 0;
    while index < normalized.len() {
        if normalized.as_bytes()[index] == b'<'
            && CONTROL_TAGS
                .iter()
                .any(|tag| lower[index..].starts_with(*tag))
        {
            out.push_str("&lt;");
            index += 1;
            continue;
        }
        let Some(character) = normalized[index..].chars().next() else {
            break;
        };
        out.push(character);
        index += character.len_utf8();
    }
    out
}

pub fn fence(content: &str, language: &str) -> String {
    let normalized = normalize_text(content);
    let size = longest_backticks(&normalized).saturating_add(1).max(3);
    let marker = "`".repeat(size);
    let mut out = String::new();
    out.push_str(&marker);
    out.push_str(language);
    out.push('\n');
    out.push_str(&normalized);
    if !normalized.ends_with('\n') {
        out.push('\n');
    }
    out.push_str(&marker);
    out.push('\n');
    out
}

fn longest_backticks(text: &str) -> usize {
    let (mut longest, mut current) = (0, 0);
    for character in text.chars() {
        if character == '`' {
            current += 1;
            longest = longest.max(current);
        } else {
            current = 0;
        }
    }
    longest
}

pub fn yaml_string(text: &str) -> String {
    let single = normalize_text(text).replace(['\n', '\t'], " ");
    Json::String(single).to_string()
}

pub fn pretty_json(value: &Json) -> String {
    let mut out = String::new();
    write_pretty(value, 0, &mut out);
    out
}

fn write_pretty(value: &Json, depth: usize, out: &mut String) {
    match value {
        Json::Array(items) if !items.is_empty() => {
            out.push_str("[\n");
            for (index, item) in items.iter().enumerate() {
                push_indent(out, depth + 1);
                write_pretty(item, depth + 1, out);
                if index + 1 < items.len() {
                    out.push(',');
                }
                out.push('\n');
            }
            push_indent(out, depth);
            out.push(']');
        }
        Json::Object(entries) if !entries.is_empty() => {
            out.push_str("{\n");
            for (index, (key, item)) in entries.iter().enumerate() {
                push_indent(out, depth + 1);
                out.push_str(&Json::String(key.clone()).to_string());
                out.push_str(": ");
                write_pretty(item, depth + 1, out);
                if index + 1 < entries.len() {
                    out.push(',');
                }
                out.push('\n');
            }
            push_indent(out, depth);
            out.push('}');
        }
        other => out.push_str(&other.to_string()),
    }
}

fn push_indent(out: &mut String, depth: usize) {
    for _ in 0..depth {
        out.push_str("  ");
    }
}

pub fn money_text(money: Option<&Json>) -> String {
    let Some(money) = money else {
        return "unknown".to_string();
    };
    let known = money.get("known").and_then(Json::as_bool).unwrap_or(false);
    if !known {
        return "unknown".to_string();
    }
    match money.get("amount_usd").and_then(Json::as_f64) {
        Some(amount) => format_usd(amount),
        None => "unknown".to_string(),
    }
}

pub fn format_usd(value: f64) -> String {
    if !value.is_finite() {
        return "unknown".to_string();
    }
    let formatted = format!("{value:.8}");
    let trimmed = formatted.trim_end_matches('0').trim_end_matches('.');
    if trimmed.is_empty() || trimmed == "-0" {
        "$0".to_string()
    } else {
        format!("${trimmed}")
    }
}

pub fn total_cost_text(total: &Total) -> String {
    match total.spent_usd() {
        Some(value) => format_usd(value),
        None => "unknown".to_string(),
    }
}

pub fn join_text(value: &Json, key: &str) -> String {
    let Some(items) = value.get(key).and_then(Json::as_array) else {
        return String::new();
    };
    items
        .iter()
        .filter_map(Json::as_str)
        .map(str::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}
