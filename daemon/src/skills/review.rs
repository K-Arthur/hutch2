//! The review a person reads before installing or updating a skill. It says
//! what the skill would be, never what it may do: tools a skill names are
//! offered only if the assistant already has them, `permissions` grant
//! nothing, and connectors it needs are reported, never installed.

use std::path::Path;

use crate::json::Json;

use super::audit::Finding;
use super::discovery::{Discovery, SkillLocation};
use super::managed::{self, Entry};
use super::model::{Skill, SkillSource};

fn strings(items: &[String]) -> Json {
    Json::Array(items.iter().map(Json::string).collect())
}

/// Layers above app data that hold the same id, so the installed copy would
/// not be the one used.
pub fn shadowed_by(app_data: &Path, id: &str) -> Vec<String> {
    let discovery = Discovery::new(app_data);
    discovery
        .directory_roots()
        .into_iter()
        .filter(|(source, dir)| {
            *source != SkillSource::AppData && dir.join(id).symlink_metadata().is_ok()
        })
        .map(|(source, _)| source.as_str().to_string())
        .collect()
}

/// Connectors a skill names in `required_mcps` that are not configured.
pub fn missing_connectors(app_data: &Path, required: &[String]) -> Vec<String> {
    let configured: Vec<String> = crate::mcp::config::load_servers_report(app_data)
        .map(|(servers, _)| servers.into_iter().map(|s| s.name).collect())
        .unwrap_or_default();
    required
        .iter()
        .filter(|name| !configured.contains(name))
        .cloned()
        .collect()
}

fn action(app_data: &Path, record: &Entry) -> (&'static str, Option<Entry>) {
    let installed = managed::load(app_data)
        .ok()
        .and_then(|all| all.get(&record.id).cloned());
    match installed {
        Some(entry) if entry.current.digest == record.current.digest => {
            ("already_installed", Some(entry))
        }
        Some(entry) => ("update", Some(entry)),
        None if super::skill_dir(app_data, &record.id).exists() => ("not_managed", None),
        None => match Discovery::new(app_data).locate(&record.id) {
            Ok(SkillLocation::Builtin(_)) => ("replaces_builtin", None),
            _ => ("install", None),
        },
    }
}

fn diff_against(app_data: &Path, entry: &Entry, files: &[(String, Vec<u8>)]) -> Json {
    let old = super::install::file_set(&super::skill_dir(app_data, &entry.id), &entry.files);
    let new = files
        .iter()
        .map(|(p, b)| (p.clone(), (crate::sha256::sha256_hex(b), b.clone())))
        .collect();
    super::diff::files(&old, &new)
}

fn files_json(skill: &Skill) -> Json {
    let rows = skill.files.iter().map(|f| {
        Json::object(vec![
            ("path", Json::string(&f.path)),
            ("size", Json::from(f.size)),
            ("sha256", Json::string(&f.sha256)),
        ])
    });
    Json::Array(rows.collect())
}

fn scripts_json(skill: &Skill) -> Json {
    let rows = skill.scripts.iter().map(|s| {
        Json::object(vec![
            ("name", Json::string(&s.name)),
            ("path", Json::string(&s.path)),
            ("interpreter", Json::from(s.interpreter.clone())),
            ("class", Json::string(s.class.as_str())),
        ])
    });
    Json::Array(rows.collect())
}

pub fn build(
    app_data: &Path,
    skill: &Skill,
    record: &Entry,
    stage: &str,
    flags: &[Finding],
    files: &[(String, Vec<u8>)],
) -> Json {
    let (action, installed) = action(app_data, record);
    let diff = installed.map(|entry| diff_against(app_data, &entry, files));
    let missing = missing_connectors(app_data, &skill.required_mcps);
    Json::object(vec![
        ("stage", Json::string(stage)),
        ("id", Json::string(&skill.id)),
        ("action", Json::string(action)),
        ("name", Json::string(&skill.name)),
        ("description", Json::from(skill.description.clone())),
        ("version", Json::from(skill.version.clone())),
        ("repo", Json::string(&record.repo)),
        ("commit", Json::string(&record.current.commit)),
        ("digest", Json::string(&skill.digest)),
        ("trust", Json::string("unverified")),
        ("files", files_json(skill)),
        ("scripts", scripts_json(skill)),
        ("declared_tools", strings(&skill.declared_tools)),
        (
            "requested_permissions",
            strings(&skill.requested_permissions),
        ),
        ("missing_connectors", strings(&missing)),
        ("shadowed_by", strings(&shadowed_by(app_data, &skill.id))),
        (
            "flags",
            Json::Array(flags.iter().map(Finding::to_json).collect()),
        ),
        ("diff", diff.unwrap_or(Json::Null)),
        ("starts_switched_off", Json::from(action == "install")),
    ])
}
