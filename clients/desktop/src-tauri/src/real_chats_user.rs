use std::fs;
use std::path::Path;

use serde_json::{Value, json};

/// Reads the profile name shown in the sidebar from the shared About You
/// memory file, falling back to the OS user name when no file names one.
pub fn real_user_info(app_data: &Path) -> Value {
    if let Ok(text) = fs::read_to_string(app_data.join("memory").join("about-you.md"))
        && let Some(name) = extract_name(&text)
    {
        let initial = name
            .chars()
            .next()
            .unwrap_or('Y')
            .to_uppercase()
            .to_string();
        return json!({ "name": name, "initial": initial });
    }
    let env_name = std::env::var("USER")
        .or_else(|_| std::env::var("USERNAME"))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let name = env_name
        .map(|raw| capitalize_word(&raw))
        .unwrap_or_else(|| "You".to_string());
    let initial = name
        .chars()
        .next()
        .unwrap_or('Y')
        .to_uppercase()
        .to_string();
    json!({ "name": name, "initial": initial })
}

fn extract_name(text: &str) -> Option<String> {
    for line in text.lines() {
        let trimmed = line.trim();
        for prefix in ["Name:", "name:", "- Name:", "- name:"] {
            if let Some(rest) = trimmed.strip_prefix(prefix) {
                let candidate = rest.trim();
                if !candidate.is_empty() {
                    return Some(candidate.to_string());
                }
            }
        }
    }
    None
}

fn capitalize_word(raw: &str) -> String {
    let mut chars = raw.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => "You".to_string(),
    }
}
