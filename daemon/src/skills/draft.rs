use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use super::parse::{parse_config_text, parse_skill_md};
use super::{validate_script_name, validate_skill_id};

const MAX_FILES: usize = 64;
const MAX_FILE_BYTES: usize = 512 * 1024;
const MAX_TOTAL_BYTES: usize = 1024 * 1024;
const MAX_PATH_CHARS: usize = 200;
const SKILL_FILE: &str = "SKILL.md";
const CONFIG_FILE: &str = "skill.json";

/// Validates a complete skill folder in memory before it is stored as a
/// proposal draft. Nothing is written to disk by this check.
pub fn validate_draft(skill_id: &str, files: &[(String, String)]) -> Result<(), String> {
    validate_skill_id(skill_id)?;
    let map = file_map(files)?;
    let skill_md = map
        .get(SKILL_FILE)
        .ok_or_else(|| format!("draft is missing {SKILL_FILE}"))?;
    parse_skill_md(skill_md)?;
    match map.get(CONFIG_FILE) {
        Some(config) => validate_configured(&map, config)?,
        None => validate_discovered(&map)?,
    }
    Ok(())
}

/// Validates a relative POSIX path that must stay inside a skill folder.
pub fn validate_draft_path(path: &str) -> Result<(), String> {
    if path.is_empty() || path.chars().count() > MAX_PATH_CHARS {
        return Err("skill file path must be between 1 and 200 characters".to_string());
    }
    if path.starts_with('/') || path.contains('\\') || path.contains('\0') {
        return Err(format!("skill file path {path} must be relative POSIX"));
    }
    for part in path.split('/') {
        if part.is_empty() || part == "." || part == ".." || part == ".git" {
            return Err(format!("skill file path {path} escapes the skill folder"));
        }
    }
    Ok(())
}

fn file_map(files: &[(String, String)]) -> Result<BTreeMap<String, String>, String> {
    if files.is_empty() || files.len() > MAX_FILES {
        return Err(format!("a skill draft needs 1 to {MAX_FILES} files"));
    }
    let mut map = BTreeMap::new();
    let mut total = 0usize;
    for (path, content) in files {
        validate_draft_path(path)?;
        if content.len() > MAX_FILE_BYTES {
            return Err(format!(
                "skill file {path} exceeds the {MAX_FILE_BYTES} byte limit"
            ));
        }
        total = total.saturating_add(content.len());
        if total > MAX_TOTAL_BYTES {
            return Err("skill draft exceeds the total size limit".to_string());
        }
        if map.insert(path.clone(), content.clone()).is_some() {
            return Err(format!("skill draft lists {path} twice"));
        }
    }
    Ok(map)
}

fn validate_configured(map: &BTreeMap<String, String>, config: &str) -> Result<(), String> {
    let parsed = parse_config_text(config)?;
    let Some(scripts) = parsed.scripts else {
        return validate_discovered(map);
    };
    let mut names = BTreeSet::new();
    for script in scripts {
        if !map.contains_key(&script.path) {
            return Err(format!(
                "skill.json declares script {} at missing path {}",
                script.name, script.path
            ));
        }
        if !names.insert(script.name.clone()) {
            return Err(format!("skill.json declares script {} twice", script.name));
        }
    }
    Ok(())
}

fn validate_discovered(map: &BTreeMap<String, String>) -> Result<(), String> {
    let mut names = BTreeSet::new();
    for path in map.keys().filter(|path| path.starts_with("scripts/")) {
        let stem = Path::new(path)
            .file_stem()
            .and_then(|value| value.to_str())
            .ok_or_else(|| format!("script path {path} has no usable name"))?
            .to_string();
        validate_script_name(&stem)?;
        if !names.insert(stem.clone()) {
            return Err(format!("skill declares script {stem} twice"));
        }
    }
    Ok(())
}
