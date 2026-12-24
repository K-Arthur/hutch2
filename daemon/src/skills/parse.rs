use std::path::Path;

use hutch_policy::ActionClass;

use crate::json::Json;
use crate::versions::SKILL_CONFIG_VERSION;

use super::loader::{config_file, parse_json};
use super::model::SkillScript;
use super::validate_script_name;

pub struct Frontmatter {
    pub name: Option<String>,
    pub description: Option<String>,
    pub allowed_tools: Vec<String>,
}

pub struct SkillConfig {
    pub web_search: bool,
    pub scripts: Option<Vec<ConfiguredScript>>,
}

pub struct ConfiguredScript {
    pub name: String,
    pub path: String,
    pub class: ActionClass,
    pub interpreter: Option<String>,
    pub description: Option<String>,
}

pub fn parse_skill_md(text: &str) -> Result<(Frontmatter, String), String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut frontmatter = Frontmatter {
        name: None,
        description: None,
        allowed_tools: Vec::new(),
    };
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
    let mut tools_list = false;
    for line in lines {
        if !closed && line.trim() == "---" {
            closed = true;
            continue;
        }
        if closed {
            body.push(line);
        } else if tools_list && line.trim_start().starts_with("- ") {
            let item = line
                .trim_start()
                .trim_start_matches("- ")
                .trim()
                .trim_matches(['"', '\''])
                .to_string();
            if !item.is_empty() {
                frontmatter.allowed_tools.push(item);
            }
        } else {
            tools_list = parse_frontmatter_line(line, &mut frontmatter);
        }
    }
    if !closed {
        return Err("SKILL.md frontmatter has no closing ---".to_string());
    }
    Ok((frontmatter, body.join("\n").trim().to_string()))
}

fn parse_frontmatter_line(line: &str, frontmatter: &mut Frontmatter) -> bool {
    let Some((key, value)) = line.split_once(':') else {
        return false;
    };
    let key = key.trim();
    let value = value.trim().trim_matches(['"', '\'']).to_string();
    match key {
        "name" if !value.is_empty() => frontmatter.name = Some(value),
        "description" if !value.is_empty() => frontmatter.description = Some(value),
        "allowed-tools" | "allowed_tools" => {
            if value.is_empty() {
                return true;
            }
            frontmatter.allowed_tools = parse_tool_list(&value);
        }
        _ => {}
    }
    false
}

fn parse_tool_list(value: &str) -> Vec<String> {
    let trimmed = value.trim().trim_start_matches('[').trim_end_matches(']');
    if trimmed.contains(',') {
        trimmed
            .split(',')
            .map(|item| item.trim().trim_matches(['"', '\'']).to_string())
            .filter(|item| !item.is_empty())
            .collect()
    } else {
        trimmed
            .split_whitespace()
            .map(|item| item.trim_matches(['"', '\'']).to_string())
            .filter(|item| !item.is_empty())
            .collect()
    }
}

pub fn parse_config(root: &Path, files: &[String]) -> Result<SkillConfig, String> {
    let Some(relative) = files.iter().find(|path| path.as_str() == config_file()) else {
        return Ok(SkillConfig {
            web_search: false,
            scripts: None,
        });
    };
    let text = std::fs::read_to_string(root.join(relative))
        .map_err(|error| format!("cannot read {}: {error}", config_file()))?;
    parse_config_text(&text)
}

pub fn parse_config_text(text: &str) -> Result<SkillConfig, String> {
    let value = parse_json(text)?;
    let object = value
        .as_object()
        .ok_or_else(|| format!("{} must be an object", config_file()))?;
    for (key, _) in object {
        if !matches!(key.as_str(), "schema_version" | "web_search" | "scripts") {
            return Err(format!("{}: unknown field {key}", config_file()));
        }
    }
    if let Some(version) = value.get("schema_version")
        && version.as_str() != Some(SKILL_CONFIG_VERSION)
    {
        return Err(format!(
            "{}: schema_version must be {SKILL_CONFIG_VERSION}",
            config_file()
        ));
    }
    let web_search = match value.get("web_search") {
        None | Some(Json::Null) => false,
        Some(Json::Bool(flag)) => *flag,
        Some(_) => {
            return Err(format!("{}: web_search must be a boolean", config_file()));
        }
    };
    let scripts = match value.get("scripts") {
        None | Some(Json::Null) => None,
        Some(Json::Array(items)) => Some(
            items
                .iter()
                .map(parse_configured_script)
                .collect::<Result<Vec<_>, _>>()?,
        ),
        Some(_) => return Err(format!("{}: scripts must be an array", config_file())),
    };
    Ok(SkillConfig {
        web_search,
        scripts,
    })
}

fn parse_configured_script(value: &Json) -> Result<ConfiguredScript, String> {
    let object = value
        .as_object()
        .ok_or_else(|| format!("{}: script entry must be an object", config_file()))?;
    for (key, _) in object {
        if !matches!(
            key.as_str(),
            "name" | "path" | "class" | "interpreter" | "description"
        ) {
            return Err(format!("{}: unknown script field {key}", config_file()));
        }
    }
    let name = string_field(value, "name")?;
    validate_script_name(&name)?;
    let path = string_field(value, "path")?;
    validate_relative_path(&path)?;
    let class = match value.get("class") {
        None | Some(Json::Null) => ActionClass::Execute,
        Some(item) => item
            .as_str()
            .and_then(ActionClass::parse)
            .ok_or_else(|| format!("{}: script {name} has unknown class", config_file()))?,
    };
    let interpreter = optional_string(value, "interpreter")?;
    let description = optional_string(value, "description")?;
    Ok(ConfiguredScript {
        name,
        path,
        class,
        interpreter,
        description,
    })
}

pub fn build_scripts(
    skill_id: &str,
    root: &Path,
    files: &[String],
    configured: &Option<Vec<ConfiguredScript>>,
) -> Result<Vec<SkillScript>, String> {
    let entries = match configured {
        Some(items) => items
            .iter()
            .map(|item| Entry {
                name: item.name.clone(),
                path: item.path.clone(),
                class: item.class,
                interpreter: item.interpreter.clone(),
                description: item.description.clone(),
            })
            .collect(),
        None => discover_scripts(files)?,
    };
    let mut scripts = Vec::new();
    for entry in entries {
        if !files.iter().any(|file| file == &entry.path) {
            return Err(format!(
                "skill {skill_id}: script {} is missing at {}",
                entry.name, entry.path
            ));
        }
        let script_path = root.join(&entry.path);
        ensure_inside(root, &script_path)?;
        let tool_name = format!("skill.{skill_id}.{}", entry.name);
        scripts.push(SkillScript {
            name: entry.name,
            path: entry.path,
            class: entry.class,
            interpreter: entry.interpreter,
            description: entry.description,
            tool_name,
        });
    }
    scripts.sort_by(|left, right| left.name.cmp(&right.name));
    for pair in scripts.windows(2) {
        if pair[0].name == pair[1].name {
            return Err(format!(
                "skill {skill_id} declares script {} twice",
                pair[0].name
            ));
        }
    }
    Ok(scripts)
}

struct Entry {
    name: String,
    path: String,
    class: ActionClass,
    interpreter: Option<String>,
    description: Option<String>,
}

fn discover_scripts(files: &[String]) -> Result<Vec<Entry>, String> {
    let mut entries = Vec::new();
    for path in files.iter().filter(|path| path.starts_with("scripts/")) {
        let stem = Path::new(path)
            .file_stem()
            .and_then(|value| value.to_str())
            .ok_or_else(|| format!("script path {path} has no usable name"))?
            .to_string();
        validate_script_name(&stem)?;
        entries.push(Entry {
            name: stem,
            path: path.clone(),
            class: ActionClass::Execute,
            interpreter: infer_interpreter(path),
            description: None,
        });
    }
    Ok(entries)
}

fn infer_interpreter(path: &str) -> Option<String> {
    match Path::new(path).extension().and_then(|value| value.to_str()) {
        Some("py") => Some("python3".to_string()),
        Some("sh") => Some("sh".to_string()),
        Some("js") => Some("node".to_string()),
        Some("rb") => Some("ruby".to_string()),
        Some("pl") => Some("perl".to_string()),
        _ => None,
    }
}

fn ensure_inside(root: &Path, path: &Path) -> Result<(), String> {
    let canonical_root = std::fs::canonicalize(root)
        .map_err(|error| format!("cannot resolve {}: {error}", root.display()))?;
    let canonical_path = std::fs::canonicalize(path)
        .map_err(|error| format!("cannot resolve {}: {error}", path.display()))?;
    if canonical_path.starts_with(&canonical_root) {
        Ok(())
    } else {
        Err(format!("{} escapes the skill folder", path.display()))
    }
}

pub(super) fn validate_relative_path(path: &str) -> Result<(), String> {
    if path.is_empty() || path.starts_with('/') || path.contains('\\') {
        return Err(format!("script path {path} must be a relative POSIX path"));
    }
    if path
        .split('/')
        .any(|part| part.is_empty() || part == "." || part == "..")
    {
        return Err(format!(
            "script path {path} must stay inside the skill folder"
        ));
    }
    Ok(())
}

fn string_field(value: &Json, key: &str) -> Result<String, String> {
    match value.get(key).and_then(Json::as_str) {
        Some(text) if !text.is_empty() => Ok(text.to_string()),
        _ => Err(format!(
            "{}: script {key} must be a non-empty string",
            config_file()
        )),
    }
}

fn optional_string(value: &Json, key: &str) -> Result<Option<String>, String> {
    match value.get(key) {
        None | Some(Json::Null) => Ok(None),
        Some(Json::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(format!("{}: script {key} must be a string", config_file())),
    }
}
