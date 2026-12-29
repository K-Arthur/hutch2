//! Changes to an installed managed skill: checking its source for an update,
//! rolling back to the version before, removing it, and finishing or undoing
//! an operation that was interrupted. Each refuses a folder Hutch did not
//! install.

use std::path::Path;

use crate::json::Json;

use super::install::{self, Refused};
use super::journal::{self, Journal};
use super::managed::{self, Entry};
use super::source::Spec;

fn installed(app_data: &Path, id: &str) -> Result<Entry, Refused> {
    super::validate_skill_id(id).map_err(|e| Refused::new(400, "bad_request", e))?;
    let entries = managed::load(app_data).map_err(|e| Refused::new(500, "state_failed", e))?;
    match entries.get(id) {
        Some(entry) => Ok(entry.clone()),
        None if super::skill_dir(app_data, id).exists() || super::skill_exists(app_data, id) => {
            Err(Refused::new(
                409,
                "not_managed",
                format!("{id} was not installed by Hutch; it is left as it is"),
            ))
        }
        None => Err(Refused::new(
            404,
            "unknown_skill",
            format!("unknown skill {id}"),
        )),
    }
}

fn idle(app_data: &Path) -> Result<(), Refused> {
    let open = journal::pending(app_data).map_err(|e| Refused::new(500, "state_failed", e))?;
    if open.is_empty() {
        Ok(())
    } else {
        Err(Refused::new(
            409,
            "recovery_needed",
            "an earlier skill change did not finish; recover it first",
        ))
    }
}

/// Fetch the installed skill's source again and stage what it holds now. The
/// answer is a review with `action` `update` and a diff, or
/// `already_installed` when nothing changed.
pub fn check_update(app_data: &Path, id: &str) -> Result<Json, Refused> {
    let entry = installed(app_data, id)?;
    let spec = Spec {
        repo: entry.repo.clone(),
        reference: entry.reference.clone(),
    };
    install::stage(app_data, &spec, &entry.folder)
}

/// Put back the version installed before this one.
pub fn rollback(app_data: &Path, id: &str) -> Result<Json, Refused> {
    idle(app_data)?;
    let mut entry = installed(app_data, id)?;
    let previous = entry.history.first().cloned().ok_or_else(|| {
        Refused::new(
            409,
            "nothing_to_roll_back",
            format!("{id} has no earlier version"),
        )
    })?;
    let kept = managed::version_dir(app_data, id, &previous.digest);
    if !kept.is_dir() {
        return Err(Refused::new(
            409,
            "nothing_to_roll_back",
            "the earlier version's files are gone",
        ));
    }
    let live = super::skill_dir(app_data, id);
    let parked = managed::version_dir(app_data, id, &entry.current.digest);
    let skill = super::loader::load_folder(app_data, id, &kept)
        .map_err(|e| Refused::new(422, "invalid_skill", e))?;
    entry.files = skill
        .files
        .iter()
        .map(|f| (f.path.clone(), f.sha256.clone()))
        .collect();
    entry.history.remove(0);
    entry.history.insert(0, entry.current.clone());
    entry.current = previous;
    let moves = vec![(live.clone(), parked), (kept, live)];
    let journal = Journal {
        op: install::token()?,
        kind: "roll_back".into(),
        id: id.into(),
        moves,
        done: 0,
        record: Some(entry.clone()),
    };
    journal
        .run(app_data)
        .map_err(|e| Refused::new(500, "roll_back_interrupted", e))?;
    Ok(Json::object(vec![
        ("id", Json::string(id)),
        ("rolled_back_to", Json::string(&entry.current.digest)),
        ("commit", Json::string(&entry.current.commit)),
    ]))
}

/// Remove an installed skill and the versions kept for it.
pub fn remove(app_data: &Path, id: &str) -> Result<Json, Refused> {
    idle(app_data)?;
    installed(app_data, id)?;
    let trash = managed::root(app_data)
        .join("trash")
        .join(format!("{id}-{}", install::token()?));
    let moves = vec![(super::skill_dir(app_data, id), trash.clone())];
    let journal = Journal {
        op: install::token()?,
        kind: "remove".into(),
        id: id.into(),
        moves,
        done: 0,
        record: None,
    };
    journal
        .run(app_data)
        .map_err(|e| Refused::new(500, "remove_interrupted", e))?;
    let _ = std::fs::remove_dir_all(&trash);
    let _ = std::fs::remove_dir_all(managed::root(app_data).join("versions").join(id));
    let _ = super::discovery::set_enabled(app_data, id, true);
    Ok(Json::object(vec![
        ("id", Json::string(id)),
        ("removed", Json::from(true)),
    ]))
}

pub fn pending(app_data: &Path) -> Result<Json, Refused> {
    let open = journal::pending(app_data).map_err(|e| Refused::new(500, "state_failed", e))?;
    Ok(Json::Array(open.iter().map(journal::summary).collect()))
}

/// `finish` the interrupted operation or `undo` it.
pub fn recover(app_data: &Path, op: &str, action: &str) -> Result<Json, Refused> {
    let open = journal::pending(app_data).map_err(|e| Refused::new(500, "state_failed", e))?;
    let journal = open.into_iter().find(|j| j.op == op).ok_or_else(|| {
        Refused::new(
            404,
            "unknown_operation",
            format!("no unfinished operation {op}"),
        )
    })?;
    let result = match action {
        "finish" => journal.run(app_data),
        "undo" => journal.undo(app_data),
        other => {
            return Err(Refused::new(
                400,
                "bad_request",
                format!("action must be finish or undo, not {other}"),
            ));
        }
    };
    result.map_err(|e| Refused::new(500, "recovery_failed", e))?;
    Ok(Json::object(vec![
        ("op", Json::string(op)),
        ("recovered", Json::string(action)),
    ]))
}

/// Installed managed skills, with whether their files still match.
pub fn list(app_data: &Path) -> Result<Json, Refused> {
    let entries = managed::load(app_data).map_err(|e| Refused::new(500, "state_failed", e))?;
    let rows = entries.values().map(|entry| {
        let on_disk =
            super::loader::load_folder(app_data, &entry.id, &super::skill_dir(app_data, &entry.id))
                .map(|skill| skill.digest)
                .ok();
        Json::object(vec![
            ("id", Json::string(&entry.id)),
            ("repo", Json::string(&entry.repo)),
            ("commit", Json::string(&entry.current.commit)),
            ("digest", Json::string(&entry.current.digest)),
            (
                "modified_outside_hutch",
                Json::from(on_disk.as_deref() != Some(entry.current.digest.as_str())),
            ),
            ("versions_kept", Json::from(entry.history.len())),
            (
                "shadowed_by",
                Json::Array(
                    super::review::shadowed_by(app_data, &entry.id)
                        .iter()
                        .map(Json::string)
                        .collect(),
                ),
            ),
        ])
    });
    Ok(Json::Array(rows.collect()))
}
