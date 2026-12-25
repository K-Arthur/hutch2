//! Strict validation for the versioned edit project document.

mod tracks;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path};

use serde_json::Value;

use super::{
    Asset, Canvas, MAX_CANVAS_DIM, MAX_TIMELINE_US, Marker, OutputPreset, Project, SCHEMA_VERSION,
};
use crate::error::{EngineResult, invalid};
use crate::probe::parse_rational;
use crate::proc::file_exists_file;

pub fn validate_project(
    project: &Project,
    asset_paths: &BTreeMap<String, String>,
) -> EngineResult<()> {
    if project.schema_version != SCHEMA_VERSION {
        return Err(invalid(
            "invalid_project",
            format!(
                "schema_version must be {SCHEMA_VERSION}, got {}",
                project.schema_version
            ),
        ));
    }
    require_id("project_id", &project.project_id)?;
    if project.revision == 0 {
        return Err(invalid("invalid_project", "revision must be >= 1"));
    }
    if let Some(name) = &project.name
        && (name.chars().count() > 120 || name.contains('\0'))
    {
        return Err(invalid("invalid_project", "name is too long or malformed"));
    }
    validate_canvas(&project.canvas)?;
    validate_assets(project, asset_paths)?;
    tracks::validate_tracks(project)?;
    validate_markers_outputs(project)?;
    Ok(())
}

fn validate_canvas(canvas: &Canvas) -> EngineResult<()> {
    if canvas.width < 2
        || canvas.height < 2
        || canvas.width > MAX_CANVAS_DIM
        || canvas.height > MAX_CANVAS_DIM
        || !canvas.width.is_multiple_of(2)
        || !canvas.height.is_multiple_of(2)
    {
        return Err(invalid(
            "invalid_project",
            format!(
                "canvas {}x{} must be even within 2..={MAX_CANVAS_DIM}",
                canvas.width, canvas.height
            ),
        ));
    }
    let fps = parse_rational(&canvas.fps)
        .ok_or_else(|| invalid("invalid_project", "canvas fps must be a rational like 30/1"))?;
    if !(1.0..=240.0).contains(&fps) {
        return Err(invalid(
            "invalid_project",
            "canvas fps must be between 1 and 240",
        ));
    }
    if let Some(color) = &canvas.color
        && (color.is_empty()
            || color.len() > 32
            || !color
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_'))
    {
        return Err(invalid("invalid_project", "canvas color is malformed"));
    }
    Ok(())
}

fn validate_assets(project: &Project, asset_paths: &BTreeMap<String, String>) -> EngineResult<()> {
    if project.assets.is_empty() {
        return Err(invalid("invalid_project", "project has no assets"));
    }
    if project.assets.len() > 256 {
        return Err(invalid("invalid_project", "project has too many assets"));
    }
    for (id, asset) in &project.assets {
        require_id("asset id", id)?;
        validate_asset(id, asset)?;
        let resolved = asset_paths.get(id).ok_or_else(|| {
            invalid(
                "invalid_render_spec",
                format!("asset {id} has no resolved path"),
            )
        })?;
        if resolved.trim().is_empty() || resolved.contains('\0') {
            return Err(invalid(
                "invalid_render_spec",
                format!("asset {id} resolved path is empty"),
            ));
        }
        if !file_exists_file(Path::new(resolved)) {
            return Err(invalid(
                "source_missing",
                format!("asset {id} file does not exist: {resolved}"),
            ));
        }
        if Path::new(resolved).file_name().is_none() {
            return Err(invalid(
                "invalid_render_spec",
                format!("asset {id} resolved path has no file name"),
            ));
        }
    }
    for key in asset_paths.keys() {
        if !project.assets.contains_key(key) {
            return Err(invalid(
                "invalid_render_spec",
                format!("asset path {key} is not in the project"),
            ));
        }
    }
    Ok(())
}

fn validate_asset(id: &str, asset: &Asset) -> EngineResult<()> {
    if !matches!(asset.kind.as_str(), "video" | "audio") {
        return Err(invalid(
            "invalid_project",
            format!("asset {id} has unknown kind {}", asset.kind),
        ));
    }
    if !is_safe_relative_path(&asset.path) {
        return Err(invalid(
            "path_outside_workspace",
            format!("asset {id} path must be a normalized relative path"),
        ));
    }
    if asset.duration_us == 0 || asset.duration_us > MAX_TIMELINE_US {
        return Err(invalid(
            "invalid_project",
            format!("asset {id} duration_us is out of range"),
        ));
    }
    for dim in [asset.width, asset.height].into_iter().flatten() {
        if dim == 0 || dim > MAX_CANVAS_DIM * 2 {
            return Err(invalid(
                "invalid_project",
                format!("asset {id} dimensions out of range"),
            ));
        }
    }
    if asset.kind == "video" && (asset.width.is_none() || asset.height.is_none()) {
        return Err(invalid(
            "invalid_project",
            format!("video asset {id} needs width and height"),
        ));
    }
    if let Some(sha) = &asset.sha256
        && (sha.len() != 64 || !sha.chars().all(|ch| ch.is_ascii_hexdigit()))
    {
        return Err(invalid(
            "invalid_project",
            format!("asset {id} sha256 is malformed"),
        ));
    }
    if let Some(fps) = &asset.fps
        && parse_rational(fps).is_none_or(|value| value <= 0.0)
    {
        return Err(invalid(
            "invalid_project",
            format!("asset {id} fps is malformed"),
        ));
    }
    if let Some(prov) = &asset.provenance {
        validate_provenance(prov, &format!("asset {id}"))?;
    }
    Ok(())
}

pub(super) fn validate_provenance(prov: &super::AssetProvenance, label: &str) -> EngineResult<()> {
    if prov.synthetic_media
        && (prov.provider.trim().is_empty()
            || prov.model.trim().is_empty()
            || prov.prompt_hash.trim().is_empty())
    {
        return Err(invalid(
            "invalid_provenance",
            format!("{label} synthetic provenance requires provider, model and prompt_hash"),
        ));
    }
    Ok(())
}

fn validate_markers_outputs(project: &Project) -> EngineResult<()> {
    if project.markers.len() > 256 {
        return Err(invalid("invalid_project", "too many markers"));
    }
    for marker in &project.markers {
        validate_marker(marker)?;
    }
    if project.outputs.len() > 16 {
        return Err(invalid("invalid_project", "too many output presets"));
    }
    let mut ids = BTreeSet::new();
    for output in &project.outputs {
        validate_output(output, &mut ids)?;
    }
    Ok(())
}

fn validate_marker(marker: &Marker) -> EngineResult<()> {
    if marker.label.trim().is_empty()
        || marker.label.chars().count() > 120
        || marker.at_us > MAX_TIMELINE_US
    {
        return Err(invalid("invalid_project", "marker is malformed"));
    }
    Ok(())
}

fn validate_output(output: &OutputPreset, ids: &mut BTreeSet<String>) -> EngineResult<()> {
    require_id("output id", &output.id)?;
    if !ids.insert(output.id.clone()) {
        return Err(invalid(
            "invalid_project",
            format!("duplicate output id {}", output.id),
        ));
    }
    for dim in [output.width, output.height].into_iter().flatten() {
        if !(2..=MAX_CANVAS_DIM).contains(&dim) || !dim.is_multiple_of(2) {
            return Err(invalid(
                "invalid_project",
                format!("output {} dimensions are invalid", output.id),
            ));
        }
    }
    Ok(())
}

fn require_id(label: &str, value: &str) -> EngineResult<()> {
    if valid_id(value) {
        Ok(())
    } else {
        Err(invalid(
            "invalid_project",
            format!("{label} {value:?} must use 1..=64 ASCII letters, digits, _ or -"),
        ))
    }
}

pub(super) fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
}

fn is_safe_relative_path(value: &str) -> bool {
    if value.is_empty() || value.len() > 512 || value.contains('\0') || value.contains("://") {
        return false;
    }
    let path = Path::new(value);
    if path.is_absolute() {
        return false;
    }
    let mut components = 0usize;
    for component in path.components() {
        match component {
            Component::Normal(_) => components += 1,
            _ => return false,
        }
    }
    components > 0 && components <= 16
}

#[allow(dead_code)]
fn _value_marker(_: &Value) {}
