//! `SKILL.md` frontmatter parsing.
//!
//! Supports the portable creator fields (`name`, `description`, `triggers`,
//! `required_mcps`, `preferred_capabilities`, `autonomy_defaults`) plus the
//! existing `allowed-tools`/`when_to_use`/`version` fields. Lists accept inline
//! `[a, b]`, comma/space separated values or YAML-style `- item` lines.
//! `autonomy_defaults` accepts an inline JSON object or an indented mapping.

use crate::json::{self, Json};

#[derive(Clone, Debug, Default)]
pub struct Frontmatter {
    pub name: Option<String>,
    pub description: Option<String>,
    pub allowed_tools: Vec<String>,
    pub triggers: Vec<String>,
    pub required_mcps: Vec<String>,
    pub preferred_capabilities: Vec<String>,
    pub autonomy_defaults: Option<Json>,
    pub when_to_use: Option<String>,
    pub version: Option<String>,
    /// `permissions` as zeroclaw-skills writes it. Shown at review; it grants
    /// nothing, because tools come from the assistant's own grants.
    pub permissions: Vec<String>,
}

#[derive(Clone, Copy)]
enum ListTarget {
    AllowedTools,
    Triggers,
    RequiredMcps,
    PreferredCapabilities,
    Permissions,
}

pub fn parse_skill_md(text: &str) -> Result<(Frontmatter, String), String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let folded = fold_block_scalars(text);
    let text = folded.as_str();
    let mut frontmatter = Frontmatter::default();
    if !text.starts_with("---") {
        return Ok((frontmatter, text.trim().to_string()));
    }
    let mut lines = text.lines();
    let Some(first) = lines.next() else {
        return Err("SKILL.md frontmatter is malformed".to_string());
    };
    if first.trim() != "---" {
        return Ok((frontmatter, text.trim().to_string()));
    }
    let mut body = Vec::new();
    let mut closed = false;
    fill_frontmatter(lines, &mut frontmatter, &mut body, &mut closed)?;
    if !closed {
        return Err("SKILL.md frontmatter has no closing ---".to_string());
    }
    Ok((frontmatter, body.join("\n").trim().to_string()))
}

fn fill_frontmatter<'a>(
    lines: impl Iterator<Item = &'a str>,
    frontmatter: &mut Frontmatter,
    body: &mut Vec<&'a str>,
    closed: &mut bool,
) -> Result<(), String> {
    let mut list: Option<ListTarget> = None;
    let mut autonomy: Option<Vec<(String, Json)>> = None;
    for line in lines {
        if !*closed && line.trim() == "---" {
            *closed = true;
            list = None;
            continue;
        }
        if *closed {
            body.push(line);
            continue;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let indented = line.starts_with(' ') || line.starts_with('\t');
        if let Some(entries) = autonomy.as_mut()
            && indented
            && !trimmed.starts_with("- ")
            && let Some((key, value)) = trimmed.split_once(':')
        {
            entries.push((
                key.trim().to_string(),
                scalar_json(value.trim(), "autonomy_defaults")?,
            ));
            continue;
        }
        if let Some(target) = list {
            if let Some(item) = trimmed.strip_prefix("- ") {
                push_list(frontmatter, target, unquote(item.trim()));
                continue;
            }
            list = None;
        }
        let Some((key, value)) = trimmed.split_once(':') else {
            continue;
        };
        let key = key.trim();
        let value = value.trim();
        if let Some(target) = parse_key_value(key, value, frontmatter)? {
            list = Some(target);
        } else if value.is_empty() && matches!(key, "autonomy_defaults" | "autonomy-defaults") {
            autonomy = Some(Vec::new());
        }
    }
    if let Some(entries) = autonomy.take() {
        frontmatter.autonomy_defaults = Some(Json::Object(entries));
    }
    Ok(())
}

fn parse_key_value(
    key: &str,
    value: &str,
    frontmatter: &mut Frontmatter,
) -> Result<Option<ListTarget>, String> {
    match key {
        "name" if !value.is_empty() => frontmatter.name = Some(unquote(value)),
        "description" if !value.is_empty() => frontmatter.description = Some(unquote(value)),
        "when_to_use" | "when-to-use" if !value.is_empty() => {
            frontmatter.when_to_use = Some(unquote(value));
        }
        "version" if !value.is_empty() => frontmatter.version = Some(unquote(value)),
        "allowed-tools" | "allowed_tools" => {
            if value.is_empty() {
                return Ok(Some(ListTarget::AllowedTools));
            }
            frontmatter.allowed_tools = split_list(value);
        }
        "triggers" => {
            if value.is_empty() {
                return Ok(Some(ListTarget::Triggers));
            }
            frontmatter.triggers = split_list(value);
        }
        "required_mcps" | "required-mcps" => {
            if value.is_empty() {
                return Ok(Some(ListTarget::RequiredMcps));
            }
            frontmatter.required_mcps = split_list(value);
        }
        "preferred_capabilities" | "preferred-capabilities" => {
            if value.is_empty() {
                return Ok(Some(ListTarget::PreferredCapabilities));
            }
            frontmatter.preferred_capabilities = split_list(value);
        }
        "permissions" => {
            if value.is_empty() {
                return Ok(Some(ListTarget::Permissions));
            }
            frontmatter.permissions = split_list(value);
        }
        "autonomy_defaults" | "autonomy-defaults" if !value.is_empty() => {
            let parsed = json::parse(value)
                .map_err(|error| format!("SKILL.md autonomy_defaults: {error}"))?;
            if parsed.as_object().is_none() {
                return Err("SKILL.md autonomy_defaults must be a JSON object".to_string());
            }
            frontmatter.autonomy_defaults = Some(parsed);
        }
        _ => {}
    }
    Ok(None)
}

fn push_list(frontmatter: &mut Frontmatter, target: ListTarget, item: String) {
    if item.is_empty() {
        return;
    }
    match target {
        ListTarget::AllowedTools => frontmatter.allowed_tools.push(item),
        ListTarget::Triggers => frontmatter.triggers.push(item),
        ListTarget::RequiredMcps => frontmatter.required_mcps.push(item),
        ListTarget::PreferredCapabilities => frontmatter.preferred_capabilities.push(item),
        ListTarget::Permissions => frontmatter.permissions.push(item),
    }
}

const BLOCK_MARKS: &[&str] = &[">", ">-", ">+", "|", "|-", "|+"];

/// Rewrite YAML block scalars in the frontmatter (`description: >-` followed
/// by indented lines, as zeroclaw-skills and many Agent Skills write it) onto
/// one line, so the line parser reads the text instead of the marker.
/// Multi-line values are read as one line, joined with spaces.
fn fold_block_scalars(text: &str) -> String {
    if !text.starts_with("---") {
        return text.to_string();
    }
    let mut out: Vec<String> = Vec::new();
    let mut lines = text.lines().peekable();
    let mut in_front = false;
    while let Some(line) = lines.next() {
        if line.trim() == "---" {
            in_front = out.is_empty();
            out.push(line.to_string());
            if !in_front {
                out.extend(lines.map(str::to_string));
                break;
            }
            continue;
        }
        let block = line.split_once(':').filter(|(key, value)| {
            !key.starts_with([' ', '\t']) && BLOCK_MARKS.contains(&value.trim())
        });
        let Some((key, _)) = block.filter(|_| in_front) else {
            out.push(line.to_string());
            continue;
        };
        let mut parts = Vec::new();
        while let Some(next) = lines.peek() {
            if !(next.trim().is_empty() || next.starts_with([' ', '\t'])) {
                break;
            }
            parts.push(next.trim().to_string());
            lines.next();
        }
        let joined: Vec<String> = parts.into_iter().filter(|p| !p.is_empty()).collect();
        out.push(format!("{key}: {}", joined.join(" ")));
    }
    out.join("\n")
}

fn split_list(value: &str) -> Vec<String> {
    let trimmed = value.trim().trim_start_matches('[').trim_end_matches(']');
    let separator = if trimmed.contains(',') { ',' } else { ' ' };
    trimmed
        .split(separator)
        .map(str::trim)
        .map(unquote)
        .filter(|item| !item.is_empty())
        .collect()
}

fn unquote(value: &str) -> String {
    value.trim().trim_matches(['"', '\'']).trim().to_string()
}

fn scalar_json(value: &str, field: &str) -> Result<Json, String> {
    if value.is_empty() {
        return Ok(Json::Null);
    }
    let quoted = value.starts_with('"') || value.starts_with('\'');
    if quoted {
        return Ok(Json::String(unquote(value)));
    }
    match value {
        "true" => return Ok(Json::Bool(true)),
        "false" => return Ok(Json::Bool(false)),
        "null" | "~" => return Ok(Json::Null),
        _ => {}
    }
    if let Ok(number) = value.parse::<i64>() {
        return Ok(Json::Int(number));
    }
    if let Ok(number) = value.parse::<f64>()
        && number.is_finite()
    {
        return Ok(Json::Float(number));
    }
    if value.starts_with('{') || value.starts_with('[') {
        return json::parse(value).map_err(|error| format!("SKILL.md {field}: {error}"));
    }
    Ok(Json::String(value.to_string()))
}

#[cfg(test)]
mod block_tests {
    use super::*;

    #[test]
    fn folded_descriptions_and_permissions_are_read() {
        let text = "---\nname: sql-executor\ndescription: >-\n  Write and execute SQL\n  from requests.\nversion: \"0.1.0\"\npermissions:\n  - shell_exec\n---\n\n# Body\nkey: >\n";
        let (front, body) = parse_skill_md(text).unwrap();
        assert_eq!(
            front.description.as_deref(),
            Some("Write and execute SQL from requests.")
        );
        assert_eq!(front.version.as_deref(), Some("0.1.0"));
        assert_eq!(front.permissions, vec!["shell_exec"]);
        assert_eq!(body, "# Body\nkey: >");
    }
}
