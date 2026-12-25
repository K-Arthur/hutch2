//! Synthetic media provenance index (`<app-data>/media/provenance.json`) and
//! non-destructive generative B-roll / jump-cut rescue insertion.

mod insert;
pub use insert::GeneratedBrollInsert;

use std::fs;
use std::path::{Path, PathBuf};

use crate::json::{self, Json};
use crate::supervisor::paths::write_atomic;

pub fn provenance_index_path(app_data: &Path) -> PathBuf {
    app_data.join("media").join("provenance.json")
}

pub fn load_index(app_data: &Path) -> Json {
    let path = provenance_index_path(app_data);
    let Ok(text) = fs::read_to_string(&path) else {
        return Json::object(vec![("entries", Json::object(vec![]))]);
    };
    json::parse(&text).unwrap_or_else(|_| Json::object(vec![("entries", Json::object(vec![]))]))
}

pub fn record_output_provenance(
    app_data: &Path,
    rel_path: &str,
    project_id: &str,
    sources: Json,
) -> Result<(), String> {
    let normalized = rel_path.replace('\\', "/");
    let mut doc = load_index(app_data);
    let entry = Json::object(vec![
        ("synthetic_media", Json::from(true)),
        ("project_id", Json::string(project_id)),
        ("sources", sources),
        ("recorded_at", Json::string(crate::time::now_rfc3339())),
    ]);
    if let Json::Object(ref mut root) = doc {
        if let Some((_, Json::Object(entries))) = root.iter_mut().find(|(k, _)| k == "entries") {
            entries.retain(|(k, _)| k != &normalized);
            entries.push((normalized, entry));
        } else {
            root.push((
                "entries".to_string(),
                Json::Object(vec![(normalized, entry)]),
            ));
        }
    }
    write_atomic(&provenance_index_path(app_data), &format!("{doc}\n"))
        .map_err(|err| format!("cannot write provenance index: {err}"))
}

pub fn lookup_path_provenance(app_data: &Path, rel_path: &str) -> Option<Json> {
    let normalized = rel_path.replace('\\', "/");
    let doc = load_index(app_data);
    doc.get("entries")
        .and_then(|entries| entries.get(&normalized))
        .filter(|entry| entry.get("synthetic_media").and_then(Json::as_bool) == Some(true))
        .cloned()
}

pub fn project_contains_synthetic_media(doc: &Json) -> bool {
    if doc
        .get("metadata")
        .and_then(|m| m.get("synthetic_media"))
        .and_then(Json::as_bool)
        == Some(true)
    {
        return true;
    }
    for track in doc
        .get("tracks")
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
    {
        for clip in track
            .get("clips")
            .and_then(Json::as_array)
            .into_iter()
            .flatten()
        {
            if clip.get("synthetic_media").and_then(Json::as_bool) == Some(true)
                || clip
                    .get("provenance")
                    .and_then(|p| p.get("synthetic_media"))
                    .and_then(Json::as_bool)
                    == Some(true)
            {
                return true;
            }
            if let Some(asset_id) = clip.get("asset").and_then(Json::as_str)
                && doc
                    .get("assets")
                    .and_then(|a| a.get(asset_id))
                    .and_then(|a| a.get("provenance"))
                    .and_then(|p| p.get("synthetic_media"))
                    .and_then(Json::as_bool)
                    == Some(true)
            {
                return true;
            }
        }
    }
    false
}

pub fn project_synthetic_sources(doc: &Json) -> Vec<Json> {
    let mut out = Vec::new();
    for track in doc
        .get("tracks")
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
    {
        for clip in track
            .get("clips")
            .and_then(Json::as_array)
            .into_iter()
            .flatten()
        {
            push_if_synthetic(&mut out, clip.get("provenance"));
            if let Some(asset_id) = clip.get("asset").and_then(Json::as_str) {
                let prov = doc
                    .get("assets")
                    .and_then(|a| a.get(asset_id))
                    .and_then(|a| a.get("provenance"));
                push_if_synthetic(&mut out, prov);
            }
        }
    }
    out
}

fn push_if_synthetic(out: &mut Vec<Json>, candidate: Option<&Json>) {
    if let Some(prov) = candidate
        && prov.get("synthetic_media").and_then(Json::as_bool) == Some(true)
    {
        out.push(prov.clone());
    }
}
