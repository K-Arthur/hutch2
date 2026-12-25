//! Project document storage, revisions and undo under `<app-data>/studio/`.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::json::{self, Json};
use crate::media::util::{bad_request, error as route_error, set};
use crate::media::{RouteError, ops, validate};
use crate::supervisor::paths;

static PROJECT_COUNTER: AtomicU64 = AtomicU64::new(1);

pub fn studio_root(app_data: &Path) -> PathBuf {
    app_data.join("studio").join("projects")
}

pub fn project_dir(app_data: &Path, project_id: &str) -> PathBuf {
    studio_root(app_data).join(project_id)
}

pub fn project_file(app_data: &Path, project_id: &str) -> PathBuf {
    project_dir(app_data, project_id).join("project.json")
}

fn revision_file(app_data: &Path, project_id: &str, revision: u64) -> PathBuf {
    project_dir(app_data, project_id)
        .join("revisions")
        .join(format!("{revision}.json"))
}

pub fn generate_project_id() -> String {
    let counter = PROJECT_COUNTER.fetch_add(1, Ordering::SeqCst);
    format!("prj_{}_{}", crate::time::unix_millis(), counter)
}

pub fn load_project(app_data: &Path, project_id: &str) -> Result<Json, RouteError> {
    if !validate::valid_id(project_id) {
        return Err(route_error(
            400,
            "invalid_project_id",
            "project id is malformed",
        ));
    }
    let path = project_file(app_data, project_id);
    let text = std::fs::read_to_string(&path).map_err(|_| {
        route_error(
            404,
            "project_not_found",
            format!("project {project_id} does not exist"),
        )
    })?;
    let doc = json::parse(&text).map_err(|error| {
        route_error(
            500,
            "project_corrupt",
            format!("project {project_id}: {error}"),
        )
    })?;
    validate::validate_project(&doc, "project")
        .map_err(|(_, code, message)| (500, code, format!("project {project_id}: {message}")))?;
    Ok(doc)
}

pub fn list_projects(app_data: &Path) -> Result<Json, RouteError> {
    let root = studio_root(app_data);
    let entries = match std::fs::read_dir(&root) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(Json::Array(Vec::new()));
        }
        Err(error) => {
            return Err(route_error(
                500,
                "projects_unreadable",
                format!("cannot read projects directory: {error}"),
            ));
        }
    };
    let mut summaries = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if !validate::valid_id(&name) {
            continue;
        }
        let path = entry.path().join("project.json");
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let Ok(doc) = json::parse(&text) else {
            continue;
        };
        summaries.push(Json::object(vec![
            ("project_id", Json::string(name)),
            ("name", doc.get("name").cloned().unwrap_or(Json::Null)),
            (
                "revision",
                doc.get("revision").cloned().unwrap_or(Json::from(1)),
            ),
            (
                "track_count",
                Json::from(
                    doc.get("tracks")
                        .and_then(Json::as_array)
                        .map(<[Json]>::len)
                        .unwrap_or(0),
                ),
            ),
            ("duration_us", Json::from(media_duration_us(&doc))),
        ]));
    }
    summaries.sort_by(|left, right| {
        left.get("project_id")
            .and_then(Json::as_str)
            .cmp(&right.get("project_id").and_then(Json::as_str))
    });
    Ok(Json::Array(summaries))
}

pub fn create_project(app_data: &Path, doc: &Json) -> Result<Json, RouteError> {
    let project_id = doc
        .get("project_id")
        .and_then(Json::as_str)
        .ok_or_else(|| bad_request("invalid_project", "project_id is required"))?;
    if !validate::valid_id(project_id) {
        return Err(bad_request("invalid_project", "project_id is malformed"));
    }
    validate::validate_project(doc, "project")?;
    let dir = project_dir(app_data, project_id);
    let path = project_file(app_data, project_id);
    if path.exists() {
        return Err(route_error(
            409,
            "project_exists",
            format!("project {project_id} already exists"),
        ));
    }
    std::fs::create_dir_all(dir.join("revisions")).map_err(|error| {
        route_error(
            500,
            "project_write_failed",
            format!("cannot create project directory: {error}"),
        )
    })?;
    write_snapshot(app_data, project_id, doc, 1)?;
    paths::write_atomic(&path, &format!("{doc}\n")).map_err(|error| {
        route_error(
            500,
            "project_write_failed",
            format!("cannot write project: {error}"),
        )
    })?;
    Ok(doc.clone())
}

fn write_snapshot(
    app_data: &Path,
    project_id: &str,
    doc: &Json,
    revision: u64,
) -> Result<(), RouteError> {
    let path = revision_file(app_data, project_id, revision);
    paths::write_atomic(&path, &format!("{doc}\n")).map_err(|error| {
        route_error(
            500,
            "project_write_failed",
            format!("cannot write revision snapshot: {error}"),
        )
    })
}

pub fn apply_project_op(
    app_data: &Path,
    project_id: &str,
    op: &Json,
    expected_revision: Option<u64>,
) -> Result<Json, RouteError> {
    let current = load_project(app_data, project_id)?;
    check_revision(&current, expected_revision)?;
    let next = ops::apply_op(&current, op)?;
    persist_next(app_data, project_id, &current, next)
}

pub fn undo_project(
    app_data: &Path,
    project_id: &str,
    expected_revision: Option<u64>,
) -> Result<Json, RouteError> {
    let current = load_project(app_data, project_id)?;
    check_revision(&current, expected_revision)?;
    let revision = current.get("revision").and_then(Json::as_u64).unwrap_or(1);
    if revision <= 1 {
        return Err(route_error(
            409,
            "nothing_to_undo",
            "project has no earlier revision",
        ));
    }
    let previous_path = revision_file(app_data, project_id, revision - 1);
    let text = std::fs::read_to_string(&previous_path).map_err(|_| {
        route_error(
            409,
            "nothing_to_undo",
            "the previous project revision is not available",
        )
    })?;
    let previous = json::parse(&text).map_err(|error| {
        route_error(
            500,
            "project_corrupt",
            format!("revision {} is corrupt: {error}", revision - 1),
        )
    })?;
    let mut restored = previous;
    set(&mut restored, "project_id", Json::string(project_id));
    set(&mut restored, "revision", Json::from(revision + 1));
    persist_next(app_data, project_id, &current, restored)
}

pub(crate) fn save_updated_project(
    app_data: &Path,
    project_id: &str,
    current: &Json,
    next: Json,
) -> Result<Json, RouteError> {
    persist_next(app_data, project_id, current, next)
}

fn persist_next(
    app_data: &Path,
    project_id: &str,
    current: &Json,
    mut next: Json,
) -> Result<Json, RouteError> {
    let current_revision = current.get("revision").and_then(Json::as_u64).unwrap_or(1);
    let next_revision = current_revision + 1;
    set(&mut next, "project_id", Json::string(project_id));
    set(&mut next, "revision", Json::from(next_revision));
    validate::validate_project(&next, "project")
        .map_err(|(status, _, message)| (status, "invalid_operation".to_string(), message))?;
    let old_snapshot = revision_file(app_data, project_id, current_revision);
    if !old_snapshot.exists() {
        write_snapshot(app_data, project_id, current, current_revision)?;
    }
    write_snapshot(app_data, project_id, &next, next_revision)?;
    let path = project_file(app_data, project_id);
    paths::write_atomic(&path, &format!("{next}\n")).map_err(|error| {
        route_error(
            500,
            "project_write_failed",
            format!("cannot write project: {error}"),
        )
    })?;
    let _ = prune_history(app_data, project_id, next_revision, 64);
    Ok(next)
}

fn prune_history(
    app_data: &Path,
    project_id: &str,
    current_revision: u64,
    keep: u64,
) -> std::io::Result<()> {
    if current_revision <= keep + 1 {
        return Ok(());
    }
    let directory = project_dir(app_data, project_id).join("revisions");
    for entry in std::fs::read_dir(directory)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().to_string();
        let Ok(revision) = name.trim_end_matches(".json").parse::<u64>() else {
            continue;
        };
        if revision < current_revision - keep {
            let _ = std::fs::remove_file(entry.path());
        }
    }
    Ok(())
}

fn check_revision(doc: &Json, expected: Option<u64>) -> Result<(), RouteError> {
    let current = doc.get("revision").and_then(Json::as_u64).unwrap_or(0);
    if let Some(expected) = expected
        && expected != current
    {
        return Err((
            409,
            "revision_conflict".to_string(),
            format!("expected revision {expected} but current revision is {current}"),
        ));
    }
    Ok(())
}

pub fn media_duration_us(doc: &Json) -> u64 {
    let Some(tracks) = doc.get("tracks").and_then(Json::as_array) else {
        return 0;
    };
    let mut duration = 0u64;
    for track in tracks {
        if track.get("kind").and_then(Json::as_str) == Some("subtitle") {
            continue;
        }
        if let Some(clips) = track.get("clips").and_then(Json::as_array) {
            for clip in clips {
                let timeline_in = clip
                    .get("timeline_in_us")
                    .and_then(Json::as_u64)
                    .unwrap_or(0);
                let source_in = clip.get("source_in_us").and_then(Json::as_u64).unwrap_or(0);
                let source_out = clip
                    .get("source_out_us")
                    .and_then(Json::as_u64)
                    .unwrap_or(0);
                duration = duration.max(timeline_in + source_out.saturating_sub(source_in));
            }
        }
    }
    duration
}
