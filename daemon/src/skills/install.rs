//! Installing a skill from a source, in two steps the person sees. `stage`
//! fetches the files at one commit, checks them without running anything,
//! writes them to a staging folder and answers a review: what the skill
//! says it does, its scripts, what it asks for, connectors it needs that are
//! missing, flags, and for an update the diff. `commit` installs exactly the
//! staged files (the digest must match the review) by renames recorded in the
//! journal, switched off until the person enables it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::json::{self, Json};

use super::audit::{self, Report};
use super::journal::Journal;
use super::managed::{self, Entry, Version};
use super::model::Skill;
use super::source::{self, Fetched, Spec};

#[derive(Debug)]
pub struct Refused {
    pub status: u16,
    pub code: &'static str,
    pub message: String,
    pub details: Option<Json>,
}

impl Refused {
    pub fn new(status: u16, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            status,
            code,
            message: message.into(),
            details: None,
        }
    }
}

/// Files of a skill folder: `(relative path, bytes)`.
pub type Files = Vec<(String, Vec<u8>)>;

pub fn token() -> Result<String, Refused> {
    crate::subscription::encoding::random_token(12)
        .map(|t| t.replace(['-', '_'], "x"))
        .map_err(|e| Refused::new(500, "entropy_unavailable", e))
}

/// Fetch, check and stage `folder` of `spec`.
pub fn stage(app_data: &Path, spec: &Spec, folder: &str) -> Result<Json, Refused> {
    let stage = token()?;
    let work = managed::stage_dir(app_data, &stage);
    let result = stage_into(app_data, spec, folder, &stage, &work);
    let _ = std::fs::remove_dir_all(work.join("source.git"));
    if result.is_err() {
        let _ = std::fs::remove_dir_all(&work);
    }
    result
}

fn stage_into(
    app_data: &Path,
    spec: &Spec,
    folder: &str,
    stage: &str,
    work: &Path,
) -> Result<Json, Refused> {
    let fetched = source::fetch(spec, work).map_err(|e| Refused::new(502, "fetch_failed", e))?;
    stage_fetched(app_data, &fetched, folder, stage, work)
}

/// Everything after the fetch: read, check, write, load and review.
pub fn stage_fetched(
    app_data: &Path,
    fetched: &Fetched,
    folder: &str,
    stage: &str,
    work: &Path,
) -> Result<Json, Refused> {
    let spec = &fetched.spec;
    let (id, files) = read_folder(fetched, folder)?;
    let dir = work.join("files").join(&id);
    write_files(&dir, &files)?;
    let skill = super::loader::load_folder(app_data, &id, &dir)
        .map_err(|e| Refused::new(422, "invalid_skill", e))?;
    let record = Entry {
        id: id.clone(),
        repo: spec.repo.clone(),
        reference: spec.reference.clone(),
        folder: folder.to_string(),
        current: Version {
            digest: skill.digest.clone(),
            commit: fetched.commit.clone(),
            installed_at: String::new(),
        },
        files: skill
            .files
            .iter()
            .map(|f| (f.path.clone(), f.sha256.clone()))
            .collect(),
        history: Vec::new(),
    };
    let flags = audit_flags(&files);
    let mut review = super::review::build(app_data, &skill, &record, stage, &flags, &files);
    let signer = super::signers::verify(app_data, fetched);
    super::signers::mark(&mut review, signer.as_deref());
    crate::supervisor::paths::write_atomic(&work.join("stage.json"), &record.to_json().to_string())
        .map_err(|e| Refused::new(500, "write_failed", e.to_string()))?;
    Ok(review)
}

fn audit_flags(files: &[(String, Vec<u8>)]) -> Vec<audit::Finding> {
    let mut report = Report::default();
    audit::check_files(&mut report, files);
    report.flags
}

/// The folder's files, checked: `(skill id, [(relative path, bytes)])`.
fn read_folder(fetched: &Fetched, folder: &str) -> Result<(String, Files), Refused> {
    let prefix = if folder == "." {
        String::new()
    } else {
        format!("{}/", folder.trim_end_matches('/'))
    };
    let tree = fetched
        .tree(prefix.trim_end_matches('/'))
        .map_err(|e| Refused::new(502, "fetch_failed", e))?;
    let id = match folder {
        "." => spec_name(&fetched.spec.repo),
        _ => folder.rsplit('/').next().unwrap_or(folder).to_string(),
    };
    super::validate_skill_id(&id).map_err(|e| Refused::new(422, "invalid_skill", e))?;
    if tree.is_empty() {
        let message = format!("the commit has nothing at {folder}");
        return Err(Refused::new(404, "no_skill_there", message));
    }
    let (report, files) = collect(fetched, &tree, &prefix);
    if !report.refusals.is_empty() {
        return Err(refusal(&report));
    }
    Ok((id, files))
}

fn collect(fetched: &Fetched, tree: &[source::TreeEntry], prefix: &str) -> (Report, Files) {
    let mut report = Report::default();
    let mut files = Vec::new();
    for entry in tree {
        let relative = entry
            .path
            .strip_prefix(prefix)
            .unwrap_or(&entry.path)
            .to_string();
        audit::check_entry(&mut report, &relative, &entry.mode);
        if !report.refusals.is_empty() || files.len() > super::limits::MAX_FILES {
            continue;
        }
        match fetched.blob(&entry.object) {
            Ok(bytes) => files.push((relative, bytes)),
            Err(error) => report.refusals.push(audit::Finding {
                file: relative,
                line: None,
                reason: error,
            }),
        }
    }
    audit::check_files(&mut report, &files);
    (report, files)
}

fn refusal(report: &Report) -> Refused {
    let mut refused = Refused::new(
        422,
        "refused",
        "the skill was refused; nothing was installed",
    );
    let list = report
        .refusals
        .iter()
        .map(audit::Finding::to_json)
        .collect();
    refused.details = Some(Json::object(vec![("refusals", Json::Array(list))]));
    refused
}

fn spec_name(repo: &str) -> String {
    let last = repo
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or(repo);
    last.trim_end_matches(".git").to_string()
}

/// Write staged files with ordinary permissions: nothing staged is ever
/// marked executable, whatever its mode upstream.
fn write_files(dir: &Path, files: &[(String, Vec<u8>)]) -> Result<(), Refused> {
    for (relative, bytes) in files {
        let path = dir.join(relative);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| Refused::new(500, "write_failed", e.to_string()))?;
        }
        std::fs::write(&path, bytes)
            .map_err(|e| Refused::new(500, "write_failed", e.to_string()))?;
    }
    Ok(())
}

pub fn load_stage(app_data: &Path, stage: &str) -> Result<(Entry, PathBuf), Refused> {
    let valid = !stage.is_empty() && stage.chars().all(|c| c.is_ascii_alphanumeric());
    let work = managed::stage_dir(app_data, stage);
    let text = std::fs::read_to_string(work.join("stage.json"))
        .ok()
        .filter(|_| valid)
        .ok_or_else(|| Refused::new(404, "unknown_stage", format!("no staged skill {stage}")))?;
    let value =
        json::parse(&text).map_err(|e| Refused::new(500, "stage_corrupt", e.to_string()))?;
    let entry = Entry::from_json(&value)
        .ok_or_else(|| Refused::new(500, "stage_corrupt", "unreadable stage"))?;
    Ok((entry, work))
}

/// Install the staged files. A managed skill becomes the update; a folder
/// Hutch did not install is never replaced.
pub fn commit(app_data: &Path, stage: &str, digest: &str) -> Result<Json, Refused> {
    let (mut entry, work) = load_stage(app_data, stage)?;
    let staged = work.join("files").join(&entry.id);
    let skill: Skill = super::loader::load_folder(app_data, &entry.id, &staged)
        .map_err(|e| Refused::new(422, "invalid_skill", e))?;
    if skill.digest != digest || skill.digest != entry.current.digest {
        return Err(Refused::new(
            409,
            "digest_mismatch",
            "the staged files are not the reviewed ones",
        ));
    }
    let target = super::skill_dir(app_data, &entry.id);
    let existing = managed::load(app_data).map_err(|e| Refused::new(500, "state_failed", e))?;
    let previous = existing.get(&entry.id);
    if target.exists() && previous.is_none() {
        let message = format!(
            "{} is a folder Hutch did not install; it is left as it is",
            entry.id
        );
        return Err(Refused::new(409, "not_managed", message));
    }
    let mut moves = moves_for(app_data, &mut entry, previous, &target)?;
    moves.push((staged, target));
    entry.current.installed_at = crate::time::now_rfc3339();
    let op = token()?;
    let kind = if previous.is_some() {
        "update"
    } else {
        "install"
    };
    let journal = Journal {
        op,
        kind: kind.to_string(),
        id: entry.id.clone(),
        moves,
        done: 0,
        record: Some(entry.clone()),
    };
    journal
        .run(app_data)
        .map_err(|e| Refused::new(500, "install_interrupted", e))?;
    let _ = std::fs::remove_dir_all(&work);
    Ok(committed(app_data, &entry, kind))
}

fn committed(app_data: &Path, entry: &Entry, kind: &str) -> Json {
    Json::object(vec![
        ("id", Json::string(&entry.id)),
        ("installed", Json::from(true)),
        ("kind", Json::string(kind)),
        ("digest", Json::string(&entry.current.digest)),
        ("commit", Json::string(&entry.current.commit)),
        (
            "enabled",
            Json::from(super::discovery::is_enabled(app_data, &entry.id).unwrap_or(false)),
        ),
    ])
}

/// The move that parks the installed version (for an update) and the
/// history the record keeps; a new install starts switched off.
fn moves_for(
    app_data: &Path,
    entry: &mut Entry,
    previous: Option<&Entry>,
    target: &Path,
) -> Result<Vec<(PathBuf, PathBuf)>, Refused> {
    let mut moves = Vec::new();
    if let Some(previous) = previous {
        if previous.current.digest == entry.current.digest {
            return Err(Refused::new(
                409,
                "already_installed",
                "this version is already installed",
            ));
        }
        moves.push((
            target.to_path_buf(),
            managed::version_dir(app_data, &entry.id, &previous.current.digest),
        ));
        entry.history = std::iter::once(previous.current.clone())
            .chain(previous.history.clone())
            .take(5)
            .collect();
    } else {
        super::discovery::set_enabled(app_data, &entry.id, false)
            .map_err(|e| Refused::new(500, "state_failed", e))?;
    }
    Ok(moves)
}

pub fn discard(app_data: &Path, stage: &str) -> Result<Json, Refused> {
    let (_, work) = load_stage(app_data, stage)?;
    std::fs::remove_dir_all(&work)
        .map_err(|e| Refused::new(500, "remove_failed", e.to_string()))?;
    Ok(Json::object(vec![("discarded", Json::from(true))]))
}

/// Staged file contents for a diff: `path -> (sha256, bytes)`.
pub fn file_set(
    dir: &Path,
    files: &BTreeMap<String, String>,
) -> BTreeMap<String, (String, Vec<u8>)> {
    files
        .iter()
        .map(|(path, sha)| {
            (
                path.clone(),
                (
                    sha.clone(),
                    std::fs::read(dir.join(path)).unwrap_or_default(),
                ),
            )
        })
        .collect()
}

#[cfg(test)]
#[path = "install_tests.rs"]
mod tests;
