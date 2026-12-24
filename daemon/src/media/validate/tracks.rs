//! Track, clip and caption cue validation for edit project documents.

use std::collections::BTreeSet;

use crate::json::Json;
use crate::media::validate::{MAX_CANVAS_DIM, MAX_TIMELINE_US, invalid, reject, valid_id};

pub(super) fn validate_tracks(tracks: &[Json], assets: &Json) -> Result<(), (u16, String, String)> {
    if tracks.len() > 16 {
        return Err(invalid("project has too many tracks"));
    }
    let mut state = TrackState::default();
    for track in tracks {
        validate_track(track, assets, &mut state)?;
    }
    if state.total_cues > 1000 {
        return Err(invalid("project has too many cues"));
    }
    Ok(())
}

#[derive(Default)]
struct TrackState {
    track_ids: BTreeSet<String>,
    clip_ids: BTreeSet<String>,
    cue_ids: BTreeSet<String>,
    video_index: usize,
    total_clips: usize,
    total_cues: usize,
}

fn validate_track(
    track: &Json,
    assets: &Json,
    state: &mut TrackState,
) -> Result<(), (u16, String, String)> {
    reject(track, TRACK_KEYS, "track")?;
    let id = track
        .get("id")
        .and_then(Json::as_str)
        .ok_or_else(|| invalid("track.id is required"))?;
    if !valid_id(id) || !state.track_ids.insert(id.to_string()) {
        return Err(invalid(format!("track id {id} is invalid or duplicated")));
    }
    let kind = track
        .get("kind")
        .and_then(Json::as_str)
        .ok_or_else(|| invalid(format!("track {id} kind is required")))?;
    validate_role(track, id)?;
    if kind == "subtitle" {
        state.total_cues += validate_subtitle_track(track, id, &mut state.cue_ids)?;
        return Ok(());
    }
    if !matches!(kind, "video" | "audio") {
        return Err(invalid(format!("track {id} has unknown kind {kind}")));
    }
    validate_track_clips(track, id, kind, assets, state)
}

fn validate_track_clips(
    track: &Json,
    id: &str,
    kind: &str,
    assets: &Json,
    state: &mut TrackState,
) -> Result<(), (u16, String, String)> {
    if track
        .get("cues")
        .and_then(Json::as_array)
        .is_some_and(|cues| !cues.is_empty())
    {
        return Err(invalid(format!("track {id} cannot contain cues")));
    }
    let clips = track
        .get("clips")
        .and_then(Json::as_array)
        .ok_or_else(|| invalid(format!("track {id} clips must be an array")))?;
    if clips.len() > 256 {
        return Err(invalid(format!("track {id} has too many clips")));
    }
    let mut previous_end = 0u64;
    let mut sorted: Vec<&Json> = clips.iter().collect();
    sorted.sort_by_key(|clip| {
        clip.get("timeline_in_us")
            .and_then(Json::as_u64)
            .unwrap_or(0)
    });
    for clip in sorted {
        validate_clip(clip, id, kind, assets, &mut state.clip_ids)?;
        if kind == "video" && state.video_index == 0 {
            previous_end = validate_base_clip(clip, previous_end)?;
        }
    }
    if kind == "video" {
        state.video_index += 1;
    }
    state.total_clips += clips.len();
    if state.total_clips > 512 {
        return Err(invalid("project has too many clips"));
    }
    Ok(())
}

fn validate_base_clip(clip: &Json, previous_end: u64) -> Result<u64, (u16, String, String)> {
    let start = clip
        .get("timeline_in_us")
        .and_then(Json::as_u64)
        .unwrap_or(0);
    let source_in = clip.get("source_in_us").and_then(Json::as_u64).unwrap_or(0);
    let source_out = clip
        .get("source_out_us")
        .and_then(Json::as_u64)
        .unwrap_or(0);
    if start < previous_end {
        return Err(invalid("base video clips overlap"));
    }
    Ok(start + source_out.saturating_sub(source_in))
}

fn validate_role(track: &Json, id: &str) -> Result<(), (u16, String, String)> {
    let role = track.get("role").and_then(Json::as_str);
    if let Some(role) = role
        && !matches!(role, "voice" | "music" | "other")
    {
        return Err(invalid(format!("track {id} has unknown role {role}")));
    }
    let duck = match track.get("duck") {
        None | Some(Json::Null) => false,
        Some(Json::Bool(value)) => *value,
        Some(_) => return Err(invalid(format!("track {id} duck must be boolean"))),
    };
    if duck && role != Some("music") {
        return Err(invalid(format!("track {id} duck requires role music")));
    }
    Ok(())
}

fn validate_subtitle_track(
    track: &Json,
    id: &str,
    cue_ids: &mut BTreeSet<String>,
) -> Result<usize, (u16, String, String)> {
    if track
        .get("clips")
        .and_then(Json::as_array)
        .is_some_and(|clips| !clips.is_empty())
    {
        return Err(invalid(format!("subtitle track {id} cannot contain clips")));
    }
    if track.get("role").is_some() || track.get("duck").and_then(Json::as_bool) == Some(true) {
        return Err(invalid(format!(
            "subtitle track {id} cannot carry role or duck"
        )));
    }
    let cues = match track.get("cues") {
        None => return Ok(0),
        Some(value) => value
            .as_array()
            .ok_or_else(|| invalid(format!("subtitle track {id} cues must be an array")))?,
    };
    if cues.len() > 1000 {
        return Err(invalid(format!("subtitle track {id} has too many cues")));
    }
    let mut previous_start = 0u64;
    for cue in cues {
        validate_cue(cue, cue_ids, &mut previous_start)?;
    }
    Ok(cues.len())
}

fn validate_cue(
    cue: &Json,
    cue_ids: &mut BTreeSet<String>,
    previous_start: &mut u64,
) -> Result<(), (u16, String, String)> {
    reject(cue, CUE_KEYS, "cue")?;
    let id = cue.get("id").and_then(Json::as_str).unwrap_or("");
    if !valid_id(id) || !cue_ids.insert(id.to_string()) {
        return Err(invalid(format!("cue id {id} is invalid or duplicated")));
    }
    let start = cue.get("start_us").and_then(Json::as_u64).unwrap_or(0);
    let end = cue.get("end_us").and_then(Json::as_u64).unwrap_or(0);
    if start >= end || end > MAX_TIMELINE_US || start < *previous_start {
        return Err(invalid(format!("cue {id} timing is invalid or unordered")));
    }
    *previous_start = start;
    let text = cue.get("text").and_then(Json::as_str).unwrap_or("");
    if text.trim().is_empty() || text.chars().count() > 400 || text.contains('\0') {
        return Err(invalid(format!("cue {id} text is empty or too long")));
    }
    if let Some(words) = cue.get("words")
        && !matches!(words, Json::Null)
    {
        let items = words
            .as_array()
            .ok_or_else(|| invalid("cue words must be an array"))?;
        if items.len() > 64 {
            return Err(invalid(format!("cue {id} has too many words")));
        }
        let mut last_start = 0u64;
        for word in items {
            reject(word, WORD_KEYS, "word")?;
            let text = word.get("text").and_then(Json::as_str).unwrap_or("");
            let w_start = word.get("start_us").and_then(Json::as_u64).unwrap_or(0);
            let w_end = word.get("end_us").and_then(Json::as_u64).unwrap_or(0);
            if text.trim().is_empty() || w_start > w_end || w_start < last_start {
                return Err(invalid(format!("cue {id} word timing is invalid")));
            }
            if w_end > end.saturating_add(100_000) || w_start < start.saturating_sub(100_000) {
                return Err(invalid(format!("cue {id} word is outside cue bounds")));
            }
            last_start = w_start;
        }
    }
    Ok(())
}

fn validate_clip(
    clip: &Json,
    track_id: &str,
    kind: &str,
    assets: &Json,
    clip_ids: &mut BTreeSet<String>,
) -> Result<(), (u16, String, String)> {
    reject(clip, CLIP_KEYS, "clip")?;
    let id = clip.get("id").and_then(Json::as_str).unwrap_or("");
    if !valid_id(id) || !clip_ids.insert(id.to_string()) {
        return Err(invalid(format!("clip id {id} is invalid or duplicated")));
    }
    let asset_id = clip.get("asset").and_then(Json::as_str).unwrap_or("");
    let asset = assets
        .get(asset_id)
        .ok_or_else(|| invalid(format!("clip {id} references unknown asset {asset_id}")))?;
    let asset_kind = asset.get("kind").and_then(Json::as_str).unwrap_or("");
    if kind == "video" && asset_kind != "video" {
        return Err(invalid(format!("clip {id} needs a video asset")));
    }
    if kind == "audio"
        && asset_kind == "video"
        && asset.get("has_audio").and_then(Json::as_bool) != Some(true)
    {
        return Err(invalid(format!("clip {id} asset has no audio")));
    }
    let source_in = clip
        .get("source_in_us")
        .and_then(Json::as_u64)
        .unwrap_or(u64::MAX);
    let source_out = clip
        .get("source_out_us")
        .and_then(Json::as_u64)
        .unwrap_or(0);
    let timeline_in = clip
        .get("timeline_in_us")
        .and_then(Json::as_u64)
        .unwrap_or(u64::MAX);
    if source_in >= source_out || timeline_in > MAX_TIMELINE_US {
        return Err(invalid(format!("clip {id} ranges are invalid")));
    }
    let duration = asset.get("duration_us").and_then(Json::as_u64).unwrap_or(0);
    if source_out > duration.saturating_add(10_000) {
        return Err(invalid(format!(
            "clip {id} exceeds asset {asset_id} duration"
        )));
    }
    if let Some(speed) = clip.get("speed")
        && !matches!(speed, Json::Null)
        && speed.as_str() != Some("1/1")
    {
        return Err((
            400,
            "unsupported_speed".to_string(),
            format!("clip {id} speed is unsupported"),
        ));
    }
    validate_clip_extras(clip, id, kind, track_id)?;
    Ok(())
}

fn validate_clip_extras(
    clip: &Json,
    id: &str,
    kind: &str,
    _track_id: &str,
) -> Result<(), (u16, String, String)> {
    if let Some(reframe) = clip
        .get("reframe")
        .filter(|value| !matches!(value, Json::Null))
    {
        validate_reframe_json(reframe, id)?;
    }
    if let Some(overlay) = clip
        .get("overlay")
        .filter(|value| !matches!(value, Json::Null))
    {
        validate_overlay_json(overlay, id, kind)?;
    }
    validate_clip_audio(clip, id)
}

fn validate_reframe_json(reframe: &Json, id: &str) -> Result<(), (u16, String, String)> {
    reject(reframe, &["mode", "focus_x", "focus_y"], "reframe")?;
    if let Some(mode) = reframe.get("mode").and_then(Json::as_str)
        && mode != "center"
    {
        return Err((
            400,
            "unsupported_reframe_mode".to_string(),
            format!("clip {id} mode {mode} unsupported"),
        ));
    }
    for key in ["focus_x", "focus_y"] {
        if let Some(value) = reframe.get(key).and_then(Json::as_f64)
            && !(0.0..=1.0).contains(&value)
        {
            return Err(invalid(format!("clip {id} reframe focus out of range")));
        }
    }
    Ok(())
}

fn validate_overlay_json(
    overlay: &Json,
    id: &str,
    kind: &str,
) -> Result<(), (u16, String, String)> {
    if kind != "video" {
        return Err(invalid(format!("audio clip {id} cannot carry overlay")));
    }
    reject(overlay, &["x", "y", "width", "height"], "overlay")?;
    let width = overlay.get("width").and_then(Json::as_u32);
    let height = overlay.get("height").and_then(Json::as_u32);
    if width.is_some() != height.is_some() {
        return Err(invalid(format!(
            "clip {id} overlay needs width and height together"
        )));
    }
    for dim in [width, height].into_iter().flatten() {
        if !(2..=MAX_CANVAS_DIM).contains(&dim) || dim % 2 != 0 {
            return Err(invalid(format!("clip {id} overlay dimensions invalid")));
        }
    }
    Ok(())
}

fn validate_clip_audio(clip: &Json, id: &str) -> Result<(), (u16, String, String)> {
    if let Some(gain) = clip
        .get("gain_db")
        .filter(|value| !matches!(value, Json::Null))
    {
        let value = gain
            .as_f64()
            .ok_or_else(|| invalid("gain_db must be a number"))?;
        if !value.is_finite() || !(-60.0..=24.0).contains(&value) {
            return Err(invalid(format!("clip {id} gain_db out of range")));
        }
    }
    if let Some(target) = clip
        .get("loudness_target_lufs")
        .filter(|value| !matches!(value, Json::Null))
    {
        let value = target
            .as_f64()
            .ok_or_else(|| invalid("loudness target must be a number"))?;
        if !value.is_finite() || !(-60.0..=-5.0).contains(&value) {
            return Err(invalid(format!("clip {id} loudness target out of range")));
        }
    }
    Ok(())
}

const TRACK_KEYS: &[&str] = &["id", "kind", "role", "duck", "clips", "cues", "burn"];
const CLIP_KEYS: &[&str] = &[
    "id",
    "asset",
    "source_in_us",
    "source_out_us",
    "timeline_in_us",
    "speed",
    "reframe",
    "overlay",
    "gain_db",
    "loudness_target_lufs",
];
const CUE_KEYS: &[&str] = &["id", "start_us", "end_us", "text", "words"];
const WORD_KEYS: &[&str] = &["text", "start_us", "end_us"];
