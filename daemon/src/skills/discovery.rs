//! Layered skill discovery: workspace (`./.hutch/skills/`), user
//! (`~/.hutch/skills/`), app-data (`<app-data>/skills/`) and built-in skills.
//! Workspace wins over user, then app-data, then built-in. Enable/disable state
//! lives in `<app-data>/skills/state.json` and never deletes a skill folder.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::json::{self, Json};

use super::builtin::{self, BuiltinSkill};
use super::model::SkillSource;
use super::validate_skill_id;

const STATE_FILE: &str = "state.json";

pub enum SkillLocation {
    Disk { source: SkillSource, dir: PathBuf },
    Builtin(&'static BuiltinSkill),
}

pub struct Discovery {
    app_data: PathBuf,
    workspace: Option<PathBuf>,
    home: Option<PathBuf>,
}

impl Discovery {
    pub fn new(app_data: &Path) -> Self {
        let workspace = std::env::var("HUTCH_SKILLS_WORKSPACE")
            .ok()
            .filter(|value| !value.trim().is_empty())
            .map(PathBuf::from)
            .or_else(|| std::env::current_dir().ok());
        let home = std::env::var("HOME")
            .ok()
            .or_else(|| std::env::var("USERPROFILE").ok())
            .filter(|value| !value.trim().is_empty())
            .map(PathBuf::from);
        Self {
            app_data: app_data.to_path_buf(),
            workspace,
            home,
        }
    }

    pub fn with_roots(app_data: &Path, workspace_root: Option<&Path>, home: Option<&Path>) -> Self {
        Self {
            app_data: app_data.to_path_buf(),
            workspace: workspace_root.map(Path::to_path_buf),
            home: home.map(Path::to_path_buf),
        }
    }

    pub fn app_data(&self) -> &Path {
        &self.app_data
    }

    /// Directories in precedence order, highest first.
    pub fn directory_roots(&self) -> Vec<(SkillSource, PathBuf)> {
        let mut roots = Vec::new();
        if let Some(workspace) = &self.workspace {
            roots.push((SkillSource::Workspace, workspace.join(".hutch/skills")));
        }
        if let Some(home) = &self.home {
            roots.push((SkillSource::User, home.join(".hutch/skills")));
        }
        roots.push((SkillSource::AppData, self.app_data.join("skills")));
        roots
    }

    pub fn locate(&self, skill_id: &str) -> Result<SkillLocation, String> {
        validate_skill_id(skill_id)?;
        for (source, directory) in self.directory_roots() {
            let path = directory.join(skill_id);
            if path.symlink_metadata().is_ok() {
                return Ok(SkillLocation::Disk { source, dir: path });
            }
        }
        if let Some(skill) = builtin::get(skill_id) {
            return Ok(SkillLocation::Builtin(skill));
        }
        Err(format!("unknown skill {skill_id}"))
    }

    pub fn exists(&self, skill_id: &str) -> bool {
        self.locate(skill_id).is_ok()
    }

    pub fn ids(&self) -> Result<Vec<String>, String> {
        let mut ids = BTreeSet::new();
        for (_, directory) in self.directory_roots() {
            let entries = match std::fs::read_dir(&directory) {
                Ok(entries) => entries,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                Err(error) => {
                    return Err(format!("cannot read {}: {error}", directory.display()));
                }
            };
            for entry in entries.flatten() {
                // A name that cannot be a skill id (`.hutch`, where managed
                // installs keep their staging and history) is not a skill.
                if entry.path().is_dir()
                    && let Some(name) = entry.file_name().to_str()
                    && validate_skill_id(name).is_ok()
                {
                    ids.insert(name.to_string());
                }
            }
        }
        for skill in builtin::all() {
            ids.insert(skill.id.to_string());
        }
        Ok(ids.into_iter().collect())
    }
}

/// Read the persisted disabled-skill set.
pub fn disabled_skills(app_data: &Path) -> Result<BTreeSet<String>, String> {
    let path = state_path(app_data);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeSet::new()),
        Err(error) => return Err(format!("cannot read {}: {error}", path.display())),
    };
    if text.trim().is_empty() {
        return Ok(BTreeSet::new());
    }
    let value = json::parse(&text)
        .map_err(|error| format!("invalid JSON in {}: {error}", path.display()))?;
    let object = value
        .as_object()
        .ok_or_else(|| format!("{} must be an object", path.display()))?;
    let mut disabled = BTreeSet::new();
    for (key, item) in object {
        match key.as_str() {
            "schema_version" | "disabled" => {}
            other => return Err(format!("{}: unknown field {other}", path.display())),
        }
        if key == "disabled"
            && let Some(items) = item.as_array()
        {
            for entry in items {
                let id = entry.as_str().ok_or_else(|| {
                    format!("{}: disabled entries must be strings", path.display())
                })?;
                disabled.insert(id.to_string());
            }
        } else if key == "disabled" && !matches!(item, Json::Null) {
            return Err(format!("{}: disabled must be an array", path.display()));
        }
    }
    Ok(disabled)
}

pub fn is_enabled(app_data: &Path, skill_id: &str) -> Result<bool, String> {
    Ok(!disabled_skills(app_data)?.contains(skill_id))
}

/// Enable or disable one skill. Returns whether the persisted state changed.
pub fn set_enabled(app_data: &Path, skill_id: &str, enabled: bool) -> Result<bool, String> {
    validate_skill_id(skill_id)?;
    let mut disabled = disabled_skills(app_data)?;
    let changed = if enabled {
        disabled.remove(skill_id)
    } else {
        disabled.insert(skill_id.to_string())
    };
    if changed {
        let raw = Json::object(vec![
            (
                "schema_version",
                Json::string(crate::versions::SKILL_CONFIG_VERSION),
            ),
            (
                "disabled",
                Json::Array(disabled.iter().map(Json::string).collect()),
            ),
        ]);
        crate::supervisor::paths::write_atomic(&state_path(app_data), &raw.to_string())
            .map_err(|error| format!("cannot write skill state: {error}"))?;
    }
    Ok(changed)
}

fn state_path(app_data: &Path) -> PathBuf {
    app_data.join("skills").join(STATE_FILE)
}
