//! The record of skills Hutch installed itself, at
//! `<app-data>/skills/managed.json`. Only skills listed here may be updated,
//! rolled back or removed through Hutch; a folder the person made or copied
//! in is never written or deleted. Staging, earlier versions and the journal
//! of unfinished operations live under `<app-data>/skills/.hutch/`, which
//! discovery skips.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::json::{self, Json};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    pub digest: String,
    pub commit: String,
    pub installed_at: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: String,
    pub repo: String,
    pub reference: String,
    pub folder: String,
    pub current: Version,
    /// Files and their sha256, as installed.
    pub files: BTreeMap<String, String>,
    /// Earlier versions kept for roll back, newest first.
    pub history: Vec<Version>,
}

pub fn root(app_data: &Path) -> PathBuf {
    super::skills_dir(app_data).join(".hutch")
}

pub fn stage_dir(app_data: &Path, stage: &str) -> PathBuf {
    root(app_data).join("stage").join(stage)
}

pub fn version_dir(app_data: &Path, id: &str, digest: &str) -> PathBuf {
    root(app_data).join("versions").join(id).join(digest)
}

pub fn journal_dir(app_data: &Path) -> PathBuf {
    root(app_data).join("journal")
}

fn path(app_data: &Path) -> PathBuf {
    super::skills_dir(app_data).join("managed.json")
}

fn version_json(version: &Version) -> Json {
    Json::object(vec![
        ("digest", Json::string(&version.digest)),
        ("commit", Json::string(&version.commit)),
        ("installed_at", Json::string(&version.installed_at)),
    ])
}

fn version_from(value: &Json) -> Option<Version> {
    let text = |key: &str| value.get(key).and_then(Json::as_str).map(str::to_string);
    Some(Version {
        digest: text("digest")?,
        commit: text("commit")?,
        installed_at: text("installed_at")?,
    })
}

impl Entry {
    pub fn to_json(&self) -> Json {
        let files = self
            .files
            .iter()
            .map(|(path, sha)| (path.clone(), Json::string(sha)))
            .collect();
        Json::object(vec![
            ("id", Json::string(&self.id)),
            ("repo", Json::string(&self.repo)),
            ("reference", Json::string(&self.reference)),
            ("folder", Json::string(&self.folder)),
            ("current", version_json(&self.current)),
            ("files", Json::Object(files)),
            (
                "history",
                Json::Array(self.history.iter().map(version_json).collect()),
            ),
        ])
    }

    pub fn from_json(value: &Json) -> Option<Self> {
        let text = |key: &str| value.get(key).and_then(Json::as_str).map(str::to_string);
        let files = value
            .get("files")?
            .as_object()?
            .iter()
            .filter_map(|(path, sha)| sha.as_str().map(|s| (path.clone(), s.to_string())))
            .collect();
        let history = match value.get("history") {
            Some(Json::Array(items)) => items.iter().filter_map(version_from).collect(),
            _ => Vec::new(),
        };
        Some(Self {
            id: text("id")?,
            repo: text("repo")?,
            reference: text("reference")?,
            folder: text("folder")?,
            current: version_from(value.get("current")?)?,
            files,
            history,
        })
    }
}

pub fn load(app_data: &Path) -> Result<BTreeMap<String, Entry>, String> {
    let text = match std::fs::read_to_string(path(app_data)) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
        Err(error) => return Err(format!("cannot read managed skills: {error}")),
    };
    let value = json::parse(&text).map_err(|e| format!("managed skills record is corrupt: {e}"))?;
    let mut entries = BTreeMap::new();
    for item in value.get("skills").and_then(Json::as_array).unwrap_or(&[]) {
        let entry = Entry::from_json(item)
            .ok_or_else(|| "managed skills record has an unreadable entry".to_string())?;
        entries.insert(entry.id.clone(), entry);
    }
    Ok(entries)
}

pub fn save(app_data: &Path, entries: &BTreeMap<String, Entry>) -> Result<(), String> {
    let value = Json::object(vec![
        (
            "schema_version",
            Json::string(crate::versions::SKILL_MANAGED_VERSION),
        ),
        (
            "skills",
            Json::Array(entries.values().map(Entry::to_json).collect()),
        ),
    ]);
    crate::supervisor::paths::write_atomic(&path(app_data), &value.to_string())
        .map_err(|error| format!("cannot write managed skills: {error}"))
}

pub fn entry_from_json(value: &Json) -> Option<Entry> {
    Entry::from_json(value)
}
