//! Non-destructive generative B-roll / jump-cut rescue insertion into Hutch
//! Edit Projects with automatic canvas/frame-rate/audio-level matching.

use std::fs;
use std::path::{Path, PathBuf};

use crate::json::Json;
use crate::media::util::{bad_request, error, optional_string, optional_u64, set};
use crate::media::{MediaService, RouteError, project};
use crate::sha256::sha256_file;

use super::record_output_provenance;

pub struct GeneratedBrollInsert<'a> {
    pub project_id: &'a str,
    pub job: &'a Json,
    pub options: &'a Json,
}

impl MediaService {
    /// Insert a completed generative video clip into a project's B-roll or
    /// jump-cut rescue slot, matching canvas framing/fps and audio targets and
    /// tagging both the asset and project metadata with `synthetic_media: true`.
    pub fn insert_generated_broll(
        &self,
        req: GeneratedBrollInsert<'_>,
    ) -> Result<Json, RouteError> {
        let _guard = crate::media::lock(&self.project_lock);
        let workspace = self.workspace_root()?;
        let current = project::load_project(&self.app_data, req.project_id)?;
        let (job_id, src_path) = validate_job_source(req.job)?;
        let rel_path = copy_into_workspace(&workspace, &src_path, job_id)?;
        let sha256 = sha256_file(&workspace.join(&rel_path)).map_err(|err| {
            error(
                500,
                "asset_hash_failed",
                format!("cannot hash b-roll: {err}"),
            )
        })?;
        let provenance = normalize_job_provenance(req.job)?;
        let target_lufs = active_target_lufs(&self.app_data, &workspace);
        let (next, meta) = build_broll_update(
            &current,
            req.job,
            req.options,
            job_id,
            &rel_path,
            &sha256,
            &provenance,
            target_lufs,
        )?;
        let saved = project::save_updated_project(&self.app_data, req.project_id, &current, next)?;
        let _ = record_output_provenance(
            &self.app_data,
            &rel_path,
            req.project_id,
            Json::Array(vec![provenance]),
        );
        Ok(broll_response(saved, meta, rel_path, target_lufs))
    }
}

fn validate_job_source(job: &Json) -> Result<(&str, PathBuf), RouteError> {
    let job_id = job
        .get("job_id")
        .and_then(Json::as_str)
        .ok_or_else(|| bad_request("videogen_job_invalid", "job_id missing"))?;
    let src_path = job
        .get("asset_path")
        .and_then(Json::as_str)
        .map(PathBuf::from)
        .ok_or_else(|| bad_request("videogen_asset_missing", "job has no downloaded clip"))?;
    if !src_path.is_file() {
        return Err(error(
            404,
            "videogen_asset_missing",
            "generated video file is missing from cache",
        ));
    }
    Ok((job_id, src_path))
}

struct BrollMeta {
    asset_id: String,
    clip_id: String,
    track_id: String,
    fps: String,
    gain_db: f64,
}

#[allow(clippy::too_many_arguments)]
fn build_broll_update(
    current: &Json,
    job: &Json,
    options: &Json,
    job_id: &str,
    rel_path: &str,
    sha256: &str,
    provenance: &Json,
    target_lufs: f64,
) -> Result<(Json, BrollMeta), RouteError> {
    let (width, height, duration_us, fps) = resolve_clip_specs(job, current);
    let mut next = current.clone();
    let asset_id = unique_asset_id(&next, job_id);
    let asset = broll_asset_json(
        rel_path,
        sha256,
        duration_us,
        width,
        height,
        &fps,
        provenance,
    );
    insert_asset(&mut next, &asset_id, asset);
    let track_id = resolve_broll_track(&mut next, options)?;
    let is_rescue = optional_string(options, "slot_kind", "insert")?
        .is_some_and(|kind| kind == "jump_cut_rescue");
    let timeline_in_us = optional_u64(options, "timeline_in_us", "insert")?
        .unwrap_or_else(|| project::media_duration_us(current));
    let clip_id = unique_clip_id(&next, job_id);
    let gain_db = if is_rescue { 0.0 } else { -18.0 };
    let clip = broll_clip_json(
        &clip_id,
        &asset_id,
        duration_us,
        timeline_in_us,
        gain_db,
        target_lufs,
        provenance,
    );
    append_clip(&mut next, &track_id, clip)?;
    stamp_project_synthetic_metadata(&mut next, &clip_id, provenance);
    Ok((
        next,
        BrollMeta {
            asset_id,
            clip_id,
            track_id,
            fps,
            gain_db,
        },
    ))
}

fn broll_asset_json(
    rel_path: &str,
    sha256: &str,
    duration_us: u64,
    width: u32,
    height: u32,
    fps: &str,
    provenance: &Json,
) -> Json {
    Json::object(vec![
        ("kind", Json::string("video")),
        ("path", Json::string(rel_path)),
        ("sha256", Json::string(sha256)),
        ("duration_us", Json::from(duration_us)),
        ("codecs", Json::Array(vec![Json::string("h264")])),
        ("width", Json::from(width)),
        ("height", Json::from(height)),
        ("has_audio", Json::from(false)),
        ("fps", Json::string(fps)),
        ("provenance", provenance.clone()),
    ])
}

fn broll_clip_json(
    clip_id: &str,
    asset_id: &str,
    duration_us: u64,
    timeline_in_us: u64,
    gain_db: f64,
    target_lufs: f64,
    provenance: &Json,
) -> Json {
    Json::object(vec![
        ("id", Json::string(clip_id)),
        ("asset", Json::string(asset_id)),
        ("source_in_us", Json::from(0u64)),
        ("source_out_us", Json::from(duration_us)),
        ("timeline_in_us", Json::from(timeline_in_us)),
        (
            "reframe",
            Json::object(vec![
                ("mode", Json::string("center")),
                ("focus_x", Json::from(0.5)),
                ("focus_y", Json::from(0.5)),
            ]),
        ),
        ("gain_db", Json::from(gain_db)),
        ("loudness_target_lufs", Json::from(target_lufs)),
        ("synthetic_media", Json::from(true)),
        ("provenance", provenance.clone()),
    ])
}

fn broll_response(saved: Json, meta: BrollMeta, rel_path: String, target_lufs: f64) -> Json {
    Json::object(vec![
        ("project", saved),
        ("inserted_asset_id", Json::string(meta.asset_id)),
        ("inserted_clip_id", Json::string(meta.clip_id)),
        ("track_id", Json::string(meta.track_id)),
        ("path", Json::string(rel_path)),
        ("synthetic_media", Json::from(true)),
        ("matched_fps", Json::string(meta.fps)),
        ("loudness_target_lufs", Json::from(target_lufs)),
        ("gain_db", Json::from(meta.gain_db)),
    ])
}

fn copy_into_workspace(workspace: &Path, src: &Path, job_id: &str) -> Result<String, RouteError> {
    let dir = workspace.join("footage").join("b-roll");
    fs::create_dir_all(&dir).map_err(|err| {
        error(
            500,
            "broll_copy_failed",
            format!("cannot create b-roll dir: {err}"),
        )
    })?;
    let safe_id: String = job_id
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_'))
        .collect();
    let rel = format!("footage/b-roll/gen-{safe_id}.mp4");
    fs::copy(src, workspace.join(&rel))
        .map_err(|err| error(500, "broll_copy_failed", format!("cannot copy clip: {err}")))?;
    Ok(rel)
}

fn normalize_job_provenance(job: &Json) -> Result<Json, RouteError> {
    let prov = job
        .get("provenance")
        .cloned()
        .ok_or_else(|| bad_request("videogen_provenance_missing", "job has no provenance"))?;
    if prov.get("synthetic_media").and_then(Json::as_bool) != Some(true) {
        return Err(bad_request(
            "videogen_provenance_invalid",
            "generated clip must carry synthetic_media: true",
        ));
    }
    Ok(prov)
}

fn resolve_clip_specs(job: &Json, project_doc: &Json) -> (u32, u32, u64, String) {
    let canvas = project_doc.get("canvas");
    let cw = canvas
        .and_then(|c| c.get("width"))
        .and_then(Json::as_u32)
        .unwrap_or(1920);
    let ch = canvas
        .and_then(|c| c.get("height"))
        .and_then(Json::as_u32)
        .unwrap_or(1080);
    let fps = canvas
        .and_then(|c| c.get("fps"))
        .and_then(Json::as_str)
        .unwrap_or("30/1")
        .to_string();
    let width = job.get("width").and_then(Json::as_u32).unwrap_or(cw);
    let height = job.get("height").and_then(Json::as_u32).unwrap_or(ch);
    let duration_s = job.get("duration_s").and_then(Json::as_f64).unwrap_or(5.0);
    let duration_us = ((duration_s.max(0.1) * 1_000_000.0).round() as u64).max(100_000);
    (width, height, duration_us, fps)
}

fn active_target_lufs(app_data: &Path, workspace: &Path) -> f64 {
    crate::media::style::load_effective_profile(app_data, workspace, None)
        .and_then(|p| {
            p.get("audio_and_music")
                .and_then(|a| a.get("target_lufs"))
                .and_then(Json::as_f64)
        })
        .unwrap_or(-14.0)
}

fn unique_asset_id(doc: &Json, job_id: &str) -> String {
    let stem: String = job_id
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric() || *ch == '_')
        .take(24)
        .collect();
    let base = format!("gen_{stem}");
    let mut candidate = base.clone();
    let mut idx = 2usize;
    while doc.get("assets").and_then(|a| a.get(&candidate)).is_some() {
        candidate = format!("{base}_{idx}");
        idx += 1;
    }
    candidate
}

fn unique_clip_id(doc: &Json, job_id: &str) -> String {
    let stem: String = job_id
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric() || *ch == '_')
        .take(20)
        .collect();
    let base = format!("broll_{stem}");
    let mut candidate = base.clone();
    let mut idx = 2usize;
    let exists = |id: &str| {
        doc.get("tracks")
            .and_then(Json::as_array)
            .into_iter()
            .flatten()
            .flat_map(|t| {
                t.get("clips")
                    .and_then(Json::as_array)
                    .into_iter()
                    .flatten()
            })
            .any(|c| c.get("id").and_then(Json::as_str) == Some(id))
    };
    while exists(&candidate) {
        candidate = format!("{base}_{idx}");
        idx += 1;
    }
    candidate
}

fn insert_asset(doc: &mut Json, id: &str, asset: Json) {
    if let Some(assets) = doc.get_mut("assets") {
        set(assets, id, asset);
    }
}

fn resolve_broll_track(doc: &mut Json, options: &Json) -> Result<String, RouteError> {
    if let Some(track_id) = optional_string(options, "track_id", "insert")? {
        return Ok(track_id);
    }
    let existing = doc
        .get("tracks")
        .and_then(Json::as_array)
        .and_then(|tracks| {
            tracks.iter().find(|t| {
                t.get("kind").and_then(Json::as_str) == Some("video")
                    && t.get("role").and_then(Json::as_str) == Some("b_roll")
            })
        })
        .and_then(|t| t.get("id").and_then(Json::as_str))
        .map(str::to_string);
    if let Some(id) = existing {
        return Ok(id);
    }
    let id = "v2".to_string();
    if let Some(Json::Array(tracks)) = doc.get_mut("tracks") {
        tracks.push(Json::object(vec![
            ("id", Json::string(&id)),
            ("kind", Json::string("video")),
            ("role", Json::string("b_roll")),
            ("clips", Json::Array(Vec::new())),
        ]));
    }
    Ok(id)
}

fn append_clip(doc: &mut Json, track_id: &str, clip: Json) -> Result<(), RouteError> {
    let Some(Json::Array(tracks)) = doc.get_mut("tracks") else {
        return Err(bad_request("invalid_project", "tracks missing"));
    };
    let track = tracks
        .iter_mut()
        .find(|t| t.get("id").and_then(Json::as_str) == Some(track_id))
        .ok_or_else(|| error(404, "track_not_found", format!("track {track_id} missing")))?;
    if let Some(Json::Array(clips)) = track.get_mut("clips") {
        clips.push(clip);
        clips.sort_by_key(|c| c.get("timeline_in_us").and_then(Json::as_u64).unwrap_or(0));
    }
    Ok(())
}

fn stamp_project_synthetic_metadata(doc: &mut Json, clip_id: &str, provenance: &Json) {
    let mut metadata = doc
        .get("metadata")
        .filter(|m| m.as_object().is_some())
        .cloned()
        .unwrap_or_else(|| Json::object(vec![]));
    set(&mut metadata, "synthetic_media", Json::from(true));
    let mut segments = metadata
        .get("synthetic_segments")
        .and_then(Json::as_array)
        .map(<[Json]>::to_vec)
        .unwrap_or_default();
    segments.push(Json::object(vec![
        ("clip_id", Json::string(clip_id)),
        ("provenance", provenance.clone()),
    ]));
    set(&mut metadata, "synthetic_segments", Json::Array(segments));
    set(doc, "metadata", metadata);
}
