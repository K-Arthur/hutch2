use std::path::{Path, PathBuf};

use crate::sha256::sha256_hex;

use super::discovery::{Discovery, SkillLocation};
use super::limits::{MAX_FILE_BYTES, MAX_FILES, MAX_TOTAL_BYTES, slash_path, validate_path};
use super::model::{Skill, SkillFile, SkillSource};
use super::parse::{build_scripts, parse_config_text, parse_skill_md};
use super::{builtin::BuiltinSkill, validate_skill_id};

const CONFIG_FILE: &str = "skill.json";
const SKILL_FILE: &str = "SKILL.md";

pub fn load_skills(app_data: &Path) -> Result<Vec<Skill>, String> {
    load_skills_with(app_data, None, None)
}

/// Load every discovered skill using explicit workspace/home roots (tests and
/// callers that do not read process environment).
pub fn load_skills_with(
    app_data: &Path,
    workspace_root: Option<&Path>,
    home: Option<&Path>,
) -> Result<Vec<Skill>, String> {
    let discovery = Discovery::with_roots(app_data, workspace_root, home);
    let ids = discovery.ids()?;
    ids.iter()
        .map(|id| load_from_discovery(&discovery, id))
        .collect()
}

/// Load a skill from a folder outside discovery (a staged install), with the
/// same checks as an installed one. It is never enabled.
pub fn load_folder(app_data: &Path, skill_id: &str, dir: &Path) -> Result<Skill, String> {
    validate_skill_id(skill_id)?;
    load_disk(app_data, skill_id, SkillSource::AppData, dir, false)
}

pub fn load_skill(app_data: &Path, skill_id: &str) -> Result<Skill, String> {
    load_from_discovery(&Discovery::new(app_data), skill_id)
}

pub fn load_skill_with(
    app_data: &Path,
    skill_id: &str,
    workspace_root: Option<&Path>,
    home: Option<&Path>,
) -> Result<Skill, String> {
    let discovery = Discovery::with_roots(app_data, workspace_root, home);
    load_from_discovery(&discovery, skill_id)
}

fn load_from_discovery(discovery: &Discovery, skill_id: &str) -> Result<Skill, String> {
    validate_skill_id(skill_id)?;
    let location = discovery.locate(skill_id)?;
    let enabled = super::discovery::is_enabled(discovery.app_data(), skill_id)?;
    match location {
        SkillLocation::Disk { source, dir } => {
            load_disk(discovery.app_data(), skill_id, source, &dir, enabled)
        }
        SkillLocation::Builtin(skill) => load_builtin(discovery.app_data(), skill, enabled),
    }
}

struct Scanned {
    path: String,
    size: u64,
    abs: PathBuf,
}

fn scan_disk(root: &Path) -> Result<Vec<Scanned>, String> {
    let metadata = std::fs::symlink_metadata(root)
        .map_err(|error| format!("skill folder is not readable: {error}"))?;
    if !metadata.is_dir() || metadata.file_type().is_symlink() {
        return Err(format!(
            "skill must be a regular folder at {}",
            root.display()
        ));
    }
    let mut entries = Vec::new();
    let mut total = 0u64;
    collect_disk(root, root, &mut entries, &mut total)?;
    entries.sort_by(|left, right| left.path.cmp(&right.path));
    Ok(entries)
}

fn collect_disk(
    root: &Path,
    current: &Path,
    out: &mut Vec<Scanned>,
    total: &mut u64,
) -> Result<(), String> {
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
            if entry.file_name() == ".git" {
                return Err(format!(
                    "skill folder may not contain .git: {}",
                    path.display()
                ));
            }
            collect_disk(root, &path, out, total)?;
            continue;
        }
        if !metadata.is_file() {
            continue;
        }
        let relative = path
            .strip_prefix(root)
            .map_err(|_| format!("{} escaped the skill folder", path.display()))?;
        let slash = slash_path(relative)?;
        if out.len() >= MAX_FILES {
            return Err(format!("skill folder exceeds the {MAX_FILES} file limit"));
        }
        let size = metadata.len();
        if size > MAX_FILE_BYTES as u64 {
            return Err(format!(
                "skill file {slash} exceeds the {MAX_FILE_BYTES} byte limit"
            ));
        }
        *total = total.saturating_add(size);
        if *total > MAX_TOTAL_BYTES as u64 {
            return Err("skill folder exceeds the total size limit".to_string());
        }
        out.push(Scanned {
            path: slash,
            size,
            abs: path,
        });
    }
    Ok(())
}

fn load_disk(
    app_data: &Path,
    skill_id: &str,
    source: SkillSource,
    root: &Path,
    enabled: bool,
) -> Result<Skill, String> {
    let scanned = scan_disk(root)?;
    if !scanned.iter().any(|entry| entry.path == SKILL_FILE) {
        return Err(format!("skill {skill_id} is missing {SKILL_FILE}"));
    }
    let _ = app_data;
    let (files, skill_text, config_text) = read_disk_files(skill_id, &scanned)?;
    let (frontmatter, instructions) = parse_skill_md(&skill_text)?;
    let config = match config_text {
        Some(text) => parse_config_text(&text)?,
        None => parse_config_text("{}")?,
    };
    let relative_paths: Vec<String> = scanned.iter().map(|entry| entry.path.clone()).collect();
    let scripts = build_scripts(skill_id, root, &relative_paths, &config.scripts)?;
    Ok(build_skill(
        skill_id,
        root.to_path_buf(),
        source,
        enabled,
        frontmatter,
        instructions,
        config.web_search,
        scripts,
        files,
    ))
}

fn read_disk_files(
    skill_id: &str,
    scanned: &[Scanned],
) -> Result<(Vec<SkillFile>, String, Option<String>), String> {
    let mut files = Vec::new();
    let mut skill_text = None;
    let mut config_text = None;
    for entry in scanned {
        let bytes = std::fs::read(&entry.abs)
            .map_err(|error| format!("cannot read {}: {error}", entry.abs.display()))?;
        if entry.path == SKILL_FILE {
            let text = String::from_utf8(bytes.clone())
                .map_err(|_| format!("skill {skill_id}: {SKILL_FILE} must be UTF-8 text"))?;
            skill_text = Some(text);
        } else if entry.path == CONFIG_FILE {
            let text = String::from_utf8(bytes.clone())
                .map_err(|_| format!("skill {skill_id}: {CONFIG_FILE} must be UTF-8 text"))?;
            config_text = Some(text);
        }
        files.push(SkillFile {
            path: entry.path.clone(),
            size: entry.size,
            sha256: sha256_hex(&bytes),
        });
    }
    let skill_text =
        skill_text.ok_or_else(|| format!("skill {skill_id} is missing {SKILL_FILE}"))?;
    Ok((files, skill_text, config_text))
}

#[allow(clippy::too_many_arguments)]
fn build_skill(
    skill_id: &str,
    path: PathBuf,
    source: SkillSource,
    enabled: bool,
    frontmatter: super::frontmatter::Frontmatter,
    instructions: String,
    web_search: bool,
    scripts: Vec<super::model::SkillScript>,
    files: Vec<SkillFile>,
) -> Skill {
    let digest = digest_files(&files);
    let instructions_sha256 = sha256_hex(instructions.as_bytes());
    Skill {
        id: skill_id.to_string(),
        path,
        source,
        enabled,
        name: frontmatter.name.unwrap_or_else(|| skill_id.to_string()),
        description: frontmatter.description,
        when_to_use: frontmatter.when_to_use,
        version: frontmatter.version,
        triggers: frontmatter.triggers,
        required_mcps: frontmatter.required_mcps,
        preferred_capabilities: frontmatter.preferred_capabilities,
        autonomy_defaults: frontmatter.autonomy_defaults,
        instructions,
        declared_tools: frontmatter.allowed_tools,
        requested_permissions: frontmatter.permissions,
        web_search,
        scripts,
        files,
        digest,
        instructions_sha256,
    }
}

fn load_builtin(
    app_data: &Path,
    builtin: &'static BuiltinSkill,
    enabled: bool,
) -> Result<Skill, String> {
    let embedded = super::builtin::files_for(builtin.id)
        .ok_or_else(|| format!("builtin skill {} is missing", builtin.id))?;
    let (mut files, skill_text) = scan_builtin_files(builtin, embedded)?;
    let (frontmatter, instructions) = parse_skill_md(&skill_text)?;
    files.sort_by(|left, right| left.path.cmp(&right.path));
    Ok(build_skill(
        builtin.id,
        app_data.join("skills").join(builtin.id),
        SkillSource::Builtin,
        enabled,
        frontmatter,
        instructions,
        false,
        Vec::new(),
        files,
    ))
}

fn scan_builtin_files(
    builtin: &'static BuiltinSkill,
    embedded: Vec<(&'static str, &'static str)>,
) -> Result<(Vec<SkillFile>, String), String> {
    if embedded.len() > MAX_FILES {
        return Err(format!("builtin skill {} exceeds file cap", builtin.id));
    }
    let mut total = 0usize;
    let mut files = Vec::new();
    let mut skill_text = None;
    for (path, text) in embedded {
        validate_path(path)?;
        let bytes = text.as_bytes();
        if bytes.len() > MAX_FILE_BYTES {
            return Err(format!("builtin skill file {path} exceeds size limit"));
        }
        total = total.saturating_add(bytes.len());
        if total > MAX_TOTAL_BYTES {
            return Err(format!(
                "builtin skill {} exceeds total size limit",
                builtin.id
            ));
        }
        if path == SKILL_FILE {
            skill_text = Some(text.to_string());
        }
        files.push(SkillFile {
            path: path.to_string(),
            size: bytes.len() as u64,
            sha256: sha256_hex(bytes),
        });
    }
    let skill_text = skill_text.ok_or_else(|| "builtin skill is missing SKILL.md".to_string())?;
    Ok((files, skill_text))
}

fn digest_files(files: &[SkillFile]) -> String {
    let mut material = String::new();
    for file in files {
        material.push_str(&format!("{}\0{}\0{}\n", file.path, file.size, file.sha256));
    }
    sha256_hex(material.as_bytes())
}

/// Read one listed skill file on demand. Path traversal, symlinks and files not
/// present in the skill's catalog are refused; size is capped by the loader.
pub fn read_skill_bytes(skill: &Skill, relative: &str) -> Result<Vec<u8>, String> {
    validate_path(relative)?;
    if !skill.files.iter().any(|file| file.path == relative) {
        return Err(format!("skill {} does not list file {relative}", skill.id));
    }
    if skill.source == SkillSource::Builtin {
        return read_builtin_bytes(&skill.id, relative);
    }
    let root = skill
        .path
        .canonicalize()
        .map_err(|error| format!("cannot resolve {}: {error}", skill.path.display()))?;
    let target = skill.path.join(relative);
    let metadata = std::fs::symlink_metadata(&target)
        .map_err(|error| format!("cannot inspect {relative}: {error}"))?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(format!("skill file {relative} must be a regular file"));
    }
    if metadata.len() > MAX_FILE_BYTES as u64 {
        return Err(format!("skill file {relative} exceeds the size limit"));
    }
    let resolved = target
        .canonicalize()
        .map_err(|error| format!("cannot resolve {relative}: {error}"))?;
    if !resolved.starts_with(&root) {
        return Err(format!("skill file {relative} escaped the skill folder"));
    }
    std::fs::read(&resolved).map_err(|error| format!("cannot read {relative}: {error}"))
}

fn read_builtin_bytes(skill_id: &str, relative: &str) -> Result<Vec<u8>, String> {
    let files = super::builtin::files_for(skill_id)
        .ok_or_else(|| format!("builtin skill {skill_id} is missing"))?;
    files
        .into_iter()
        .find(|(path, _)| *path == relative)
        .map(|(_, text)| text.as_bytes().to_vec())
        .ok_or_else(|| format!("builtin skill {skill_id} has no file {relative}"))
}
