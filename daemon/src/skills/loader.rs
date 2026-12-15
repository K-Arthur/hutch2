use std::path::Path;

use crate::json::Json;
use crate::sha256::sha256_hex;

use super::model::{FileContent, Skill, SkillFile};
use super::parse::{build_scripts, parse_config, parse_skill_md};
use super::{skill_dir, skills_dir, validate_skill_id};

const CONFIG_FILE: &str = "skill.json";
const SKILL_FILE: &str = "SKILL.md";

pub fn load_skills(app_data: &Path) -> Result<Vec<Skill>, String> {
    let directory = skills_dir(app_data);
    let entries = match std::fs::read_dir(&directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("cannot read {}: {error}", directory.display())),
    };
    let mut names: Vec<String> = entries
        .flatten()
        .filter(|entry| entry.path().is_dir())
        .filter_map(|entry| entry.file_name().into_string().ok())
        .collect();
    names.sort();
    names
        .iter()
        .map(|name| load_skill(app_data, name))
        .collect()
}

pub fn load_skill(app_data: &Path, skill_id: &str) -> Result<Skill, String> {
    validate_skill_id(skill_id)?;
    let path = skill_dir(app_data, skill_id);
    let metadata = std::fs::symlink_metadata(&path)
        .map_err(|error| format!("skill {skill_id} is not readable: {error}"))?;
    if !metadata.is_dir() || metadata.file_type().is_symlink() {
        return Err(format!(
            "skill {skill_id} must be a regular folder at {}",
            path.display()
        ));
    }
    let mut relative_paths = Vec::new();
    collect_files(&path, &path, &mut relative_paths)?;
    relative_paths.sort();
    let files = read_files(&path, &relative_paths)?;
    let skill_text = text_file(&files, SKILL_FILE)?;
    let (frontmatter, instructions) = parse_skill_md(skill_text)?;
    let config = parse_config(&path, &relative_paths)?;
    let scripts = build_scripts(skill_id, &path, &relative_paths, &config.scripts)?;
    let digest = digest_files(&files);
    let instructions_sha256 = sha256_hex(instructions.as_bytes());
    Ok(Skill {
        id: skill_id.to_string(),
        path,
        name: frontmatter.name.unwrap_or_else(|| skill_id.to_string()),
        description: frontmatter.description,
        instructions,
        declared_tools: frontmatter.allowed_tools,
        web_search: config.web_search,
        scripts,
        files,
        digest,
        instructions_sha256,
    })
}

fn collect_files(root: &Path, current: &Path, out: &mut Vec<String>) -> Result<(), String> {
    let entries = std::fs::read_dir(current)
        .map_err(|error| format!("cannot read {}: {error}", current.display()))?;
    for entry in entries.flatten() {
        let path = entry.path();
        let metadata = std::fs::symlink_metadata(&path)
            .map_err(|error| format!("cannot inspect {}: {error}", path.display()))?;
        if metadata.file_type().is_symlink() {
            return Err(format!(
                "skill contents may not contain symlinks: {}",
                path.display()
            ));
        }
        if metadata.is_dir() {
            collect_files(root, &path, out)?;
            continue;
        }
        if !metadata.is_file() {
            continue;
        }
        let relative = path
            .strip_prefix(root)
            .map_err(|_| format!("{} escaped the skill folder", path.display()))?;
        out.push(slash_path(relative)?);
    }
    Ok(())
}

fn read_files(root: &Path, paths: &[String]) -> Result<Vec<SkillFile>, String> {
    let mut files = Vec::new();
    for relative in paths {
        let path = root.join(relative);
        let bytes = std::fs::read(&path)
            .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
        let content = match String::from_utf8(bytes.clone()) {
            Ok(text) => FileContent::Text(text),
            Err(_) => FileContent::Hex(hex_encode(&bytes)),
        };
        files.push(SkillFile {
            path: relative.clone(),
            size: bytes.len() as u64,
            sha256: sha256_hex(&bytes),
            content,
        });
    }
    Ok(files)
}

fn text_file<'a>(files: &'a [SkillFile], path: &str) -> Result<&'a str, String> {
    let file = files
        .iter()
        .find(|file| file.path == path)
        .ok_or_else(|| format!("skill is missing {path}"))?;
    match &file.content {
        FileContent::Text(text) => Ok(text),
        FileContent::Hex(_) => Err(format!("{path} must be UTF-8 text")),
    }
}

fn digest_files(files: &[SkillFile]) -> String {
    let mut material = String::new();
    for file in files {
        material.push_str(&format!("{}\0{}\0{}\n", file.path, file.size, file.sha256));
    }
    sha256_hex(material.as_bytes())
}

fn slash_path(path: &Path) -> Result<String, String> {
    let parts: Vec<String> = path
        .components()
        .map(|component| component.as_os_str().to_string_lossy().to_string())
        .collect();
    if parts.is_empty() {
        return Err("empty relative path in skill folder".to_string());
    }
    Ok(parts.join("/"))
}

fn hex_encode(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

pub(super) fn config_file() -> &'static str {
    CONFIG_FILE
}

pub(super) fn parse_json(text: &str) -> Result<Json, String> {
    crate::json::parse(text).map_err(|error| format!("invalid JSON in {}: {error}", CONFIG_FILE))
}
