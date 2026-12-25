//! Non-destructive timeline edit operations applied to a project document.

mod cut;
mod edit;
mod words;

use crate::json::Json;
use crate::media::util::{
    bad_request, error, optional_string, optional_u64, reject_unknown, set, string_field,
};
use crate::media::{RouteError, validate};

pub fn apply_op(doc: &Json, op: &Json) -> Result<Json, RouteError> {
    let op_type = string_field(op, "type", "op")?;
    let mut next = doc.clone();
    match op_type.as_str() {
        "trim_clip" => edit::op_trim_clip(&mut next, op)?,
        "split_clip" => edit::op_split_clip(&mut next, op)?,
        "delete_clip" => edit::op_delete_clip(&mut next, op)?,
        "insert_clip" => edit::op_insert_clip(&mut next, op)?,
        "reorder_clips" => edit::op_reorder_clips(&mut next, op)?,
        "set_reframe" => op_set_reframe(&mut next, op)?,
        "set_audio" => op_set_audio(&mut next, op)?,
        "set_captions" => op_set_captions(&mut next, op)?,
        "set_canvas" => op_set_canvas(&mut next, op)?,
        "set_markers" => op_set_markers(&mut next, op)?,
        "remove_silence" => op_remove_silence(&mut next, op)?,
        other => {
            return Err(bad_request(
                "invalid_operation",
                format!("unknown timeline operation {other}"),
            ));
        }
    }
    Ok(next)
}

fn op_set_reframe(doc: &mut Json, op: &Json) -> Result<(), RouteError> {
    reject_unknown(
        op,
        &[
            "type",
            "clip_id",
            "mode",
            "focus_x",
            "focus_y",
            "zoom",
            "keyframes",
        ],
        "op",
    )?;
    let clip_id = string_field(op, "clip_id", "op")?;
    let mode = optional_string(op, "mode", "op")?;
    let focus_x = op.get("focus_x").cloned();
    let focus_y = op.get("focus_y").cloned();
    let zoom = op.get("zoom").cloned();
    let keyframes = op.get("keyframes").cloned();
    if mode.is_none()
        && focus_x.is_none()
        && focus_y.is_none()
        && zoom.is_none()
        && keyframes.is_none()
    {
        return Err(bad_request(
            "invalid_operation",
            "set_reframe needs mode, focus_x, focus_y, zoom or keyframes",
        ));
    }
    let clip = clip_mut(doc, &clip_id).ok_or_else(|| clip_not_found(&clip_id))?;
    let existing_reframe = clip.get("reframe").cloned();
    let mut entries = build_reframe_entries(existing_reframe.as_ref(), mode, focus_x, focus_y)?;
    if let Some(value) = zoom {
        entries.push(("zoom".to_string(), numeric_or_null(value, "zoom")?));
    } else if let Some(prev) = existing_reframe
        .as_ref()
        .and_then(|value| value.get("zoom"))
        .cloned()
        && !matches!(prev, Json::Null)
    {
        entries.push(("zoom".to_string(), prev));
    }
    if let Some(value) = keyframes {
        entries.push(("keyframes".to_string(), value));
    } else if let Some(prev) = existing_reframe
        .as_ref()
        .and_then(|value| value.get("keyframes"))
        .cloned()
        && !matches!(prev, Json::Null)
    {
        entries.push(("keyframes".to_string(), prev));
    }
    set(clip, "reframe", Json::Object(entries));
    Ok(())
}

fn build_reframe_entries(
    existing: Option<&Json>,
    mode: Option<String>,
    focus_x: Option<Json>,
    focus_y: Option<Json>,
) -> Result<Vec<(String, Json)>, RouteError> {
    let current_mode = existing
        .and_then(|value| value.get("mode"))
        .and_then(Json::as_str)
        .unwrap_or("center")
        .to_string();
    let mut entries = vec![(
        "mode".to_string(),
        Json::string(mode.unwrap_or(current_mode)),
    )];
    for (key, value) in [("focus_x", focus_x), ("focus_y", focus_y)] {
        if let Some(val) = value {
            entries.push((key.to_string(), numeric_or_null(val, key)?));
        } else if let Some(prev) = existing.and_then(|v| v.get(key)).cloned()
            && !matches!(prev, Json::Null)
        {
            entries.push((key.to_string(), prev));
        }
    }
    Ok(entries)
}

fn op_set_markers(doc: &mut Json, op: &Json) -> Result<(), RouteError> {
    reject_unknown(op, &["type", "markers"], "op")?;
    let markers = op
        .get("markers")
        .and_then(Json::as_array)
        .ok_or_else(|| bad_request("invalid_operation", "set_markers needs markers array"))?;
    set(doc, "markers", Json::Array(markers.to_vec()));
    Ok(())
}

pub(super) fn numeric_or_null(value: Json, field: &str) -> Result<Json, RouteError> {
    match value {
        Json::Null => Ok(Json::Null),
        Json::Int(_) | Json::Float(_) => Ok(value),
        _ => Err(bad_request(
            "invalid_operation",
            format!("{field} must be a number or null"),
        )),
    }
}

fn op_set_audio(doc: &mut Json, op: &Json) -> Result<(), RouteError> {
    reject_unknown(
        op,
        &["type", "clip_id", "gain_db", "loudness_target_lufs"],
        "op",
    )?;
    let clip_id = string_field(op, "clip_id", "op")?;
    let gain = op.get("gain_db").cloned();
    let loudness = op.get("loudness_target_lufs").cloned();
    if gain.is_none() && loudness.is_none() {
        return Err(bad_request(
            "invalid_operation",
            "set_audio needs gain_db or loudness_target_lufs",
        ));
    }
    let clip = clip_mut(doc, &clip_id).ok_or_else(|| clip_not_found(&clip_id))?;
    if let Some(value) = gain {
        set(clip, "gain_db", numeric_or_null(value, "gain_db")?);
    }
    if let Some(value) = loudness {
        set(
            clip,
            "loudness_target_lufs",
            numeric_or_null(value, "loudness_target_lufs")?,
        );
    }
    Ok(())
}

fn op_set_captions(doc: &mut Json, op: &Json) -> Result<(), RouteError> {
    reject_unknown(op, &["type", "track_id", "cues", "words"], "op")?;
    let track_id = optional_string(op, "track_id", "op")?.unwrap_or_else(|| "s1".to_string());
    if !validate::valid_id(&track_id) {
        return Err(bad_request("invalid_operation", "track_id is malformed"));
    }
    let cues_value = op.get("cues");
    let words_value = op.get("words");
    if cues_value.is_some() == words_value.is_some() {
        return Err(bad_request(
            "invalid_operation",
            "set_captions needs exactly one of cues or words",
        ));
    }
    let cues = match (cues_value, words_value) {
        (Some(cues), None) => words::normalize_cues(cues)?,
        (None, Some(words)) => words::words_to_cues(words)?,
        _ => unreachable!(),
    };
    if let Some(index) = find_track(doc, &track_id) {
        let kind = tracks(doc)
            .and_then(|tracks| tracks.get(index))
            .and_then(|track| track.get("kind"))
            .and_then(Json::as_str)
            .unwrap_or("");
        if kind != "subtitle" {
            return Err(bad_request(
                "invalid_operation",
                format!("track {track_id} is not a subtitle track"),
            ));
        }
        let track = tracks_mut(doc)
            .and_then(|tracks| tracks.get_mut(index))
            .ok_or_else(|| track_not_found(&track_id))?;
        set(track, "cues", Json::Array(cues));
        return Ok(());
    }
    let track = Json::object(vec![
        ("id", Json::string(track_id)),
        ("kind", Json::string("subtitle")),
        ("clips", Json::Array(Vec::new())),
        ("cues", Json::Array(cues)),
    ]);
    if let Some(tracks) = tracks_mut(doc) {
        tracks.push(track);
    }
    Ok(())
}

fn op_set_canvas(doc: &mut Json, op: &Json) -> Result<(), RouteError> {
    reject_unknown(op, &["type", "width", "height", "fps"], "op")?;
    let width = optional_u64(op, "width", "op")?;
    let height = optional_u64(op, "height", "op")?;
    let fps = optional_string(op, "fps", "op")?;
    if width.is_none() && height.is_none() && fps.is_none() {
        return Err(bad_request(
            "invalid_operation",
            "set_canvas needs width, height or fps",
        ));
    }
    let canvas = doc
        .get_mut("canvas")
        .ok_or_else(|| bad_request("invalid_project", "canvas missing"))?;
    if let Some(width) = width {
        set(
            canvas,
            "width",
            Json::from(u32::try_from(width).unwrap_or(u32::MAX)),
        );
    }
    if let Some(height) = height {
        set(
            canvas,
            "height",
            Json::from(u32::try_from(height).unwrap_or(u32::MAX)),
        );
    }
    if let Some(fps) = fps {
        set(canvas, "fps", Json::string(fps));
    }
    Ok(())
}

fn op_remove_silence(doc: &mut Json, op: &Json) -> Result<(), RouteError> {
    reject_unknown(
        op,
        &[
            "type",
            "track_id",
            "silences",
            "margin_us",
            "threshold_db",
            "min_silence_ms",
        ],
        "op",
    )?;
    let silences_raw = op
        .get("silences")
        .ok_or_else(|| bad_request("invalid_operation", "remove_silence needs silences"))?;
    let silences = cut::parse_silences(silences_raw)?;
    let margin_us = optional_u64(op, "margin_us", "op")?.unwrap_or(0);
    if margin_us > 500_000 {
        return Err(bad_request(
            "invalid_operation",
            "margin_us must be <= 500000",
        ));
    }
    cut::remove_silence_intervals(doc, &silences, margin_us)?;
    Ok(())
}

pub(super) fn optional_bool(value: &Json, key: &str, default: bool) -> Result<bool, RouteError> {
    match value.get(key) {
        None | Some(Json::Null) => Ok(default),
        Some(Json::Bool(flag)) => Ok(*flag),
        Some(_) => Err(bad_request(
            "invalid_field",
            format!("{key} must be a boolean"),
        )),
    }
}

pub(super) fn tracks(doc: &Json) -> Option<&[Json]> {
    doc.get("tracks").and_then(Json::as_array)
}

pub(super) fn tracks_mut(doc: &mut Json) -> Option<&mut Vec<Json>> {
    match doc {
        Json::Object(entries) => entries
            .iter_mut()
            .find(|(key, _)| key == "tracks")
            .and_then(|(_, value)| match value {
                Json::Array(items) => Some(items),
                _ => None,
            }),
        _ => None,
    }
}

fn track_mut_field<'a>(track: &'a mut Json, key: &str) -> Option<&'a mut Json> {
    match track {
        Json::Object(entries) => entries
            .iter_mut()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value),
        _ => None,
    }
}

pub(super) fn find_track(doc: &Json, track_id: &str) -> Option<usize> {
    tracks(doc)?
        .iter()
        .position(|track| track.get("id").and_then(Json::as_str) == Some(track_id))
}

pub(super) fn locate_clip(doc: &Json, clip_id: &str) -> Option<(usize, usize)> {
    for (track_index, track) in tracks(doc)?.iter().enumerate() {
        let clips = track.get("clips").and_then(Json::as_array)?;
        if let Some(clip_index) = clips
            .iter()
            .position(|clip| clip.get("id").and_then(Json::as_str) == Some(clip_id))
        {
            return Some((track_index, clip_index));
        }
    }
    None
}

fn clip_mut<'a>(doc: &'a mut Json, clip_id: &str) -> Option<&'a mut Json> {
    let (track_index, clip_index) = locate_clip(doc, clip_id)?;
    let tracks = tracks_mut(doc)?;
    let track = tracks.get_mut(track_index)?;
    let clips = track_mut_field(track, "clips")?;
    match clips {
        Json::Array(items) => items.get_mut(clip_index),
        _ => None,
    }
}

pub(super) fn track_max_end(doc: &Json, track_index: usize) -> u64 {
    tracks(doc)
        .and_then(|tracks| tracks.get(track_index))
        .and_then(|track| track.get("clips"))
        .and_then(Json::as_array)
        .map(|clips| {
            clips
                .iter()
                .map(|clip| {
                    let timeline_in = clip
                        .get("timeline_in_us")
                        .and_then(Json::as_u64)
                        .unwrap_or(0);
                    let source_in = clip.get("source_in_us").and_then(Json::as_u64).unwrap_or(0);
                    let source_out = clip
                        .get("source_out_us")
                        .and_then(Json::as_u64)
                        .unwrap_or(0);
                    timeline_in.saturating_add(source_out.saturating_sub(source_in))
                })
                .max()
                .unwrap_or(0)
        })
        .unwrap_or(0)
}

pub(super) fn clip_not_found(id: &str) -> RouteError {
    error(404, "clip_not_found", format!("clip {id} does not exist"))
}

pub(super) fn track_not_found(id: &str) -> RouteError {
    error(404, "track_not_found", format!("track {id} does not exist"))
}
