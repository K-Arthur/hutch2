//! Reframe, overlay and audio clip validation split from `validate/tracks.rs`.

use crate::json::Json;
use crate::media::validate::{MAX_CANVAS_DIM, MAX_TIMELINE_US, invalid, reject};

pub(super) fn validate_clip_extras(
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
    if let Some(flag) = clip.get("synthetic_media")
        && !matches!(flag, Json::Null | Json::Bool(_))
    {
        return Err(invalid(format!(
            "clip {id} synthetic_media must be boolean"
        )));
    }
    if let Some(prov) = clip.get("provenance").filter(|v| !matches!(v, Json::Null)) {
        crate::media::validate::validate_provenance_json(prov, &format!("clip {id}"))?;
    }
    validate_clip_audio(clip, id)
}

fn validate_reframe_json(reframe: &Json, id: &str) -> Result<(), (u16, String, String)> {
    reject(
        reframe,
        &["mode", "focus_x", "focus_y", "zoom", "keyframes"],
        "reframe",
    )?;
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
    if let Some(zoom) = reframe.get("zoom").filter(|v| !matches!(v, Json::Null)) {
        let z = zoom
            .as_f64()
            .ok_or_else(|| invalid(format!("clip {id} reframe zoom must be a number")))?;
        if !z.is_finite() || !(1.0..=4.0).contains(&z) {
            return Err(invalid(format!("clip {id} reframe zoom out of range")));
        }
    }
    if let Some(frames) = reframe
        .get("keyframes")
        .filter(|v| !matches!(v, Json::Null))
    {
        validate_reframe_keyframes_json(frames, id)?;
    }
    Ok(())
}

fn validate_reframe_keyframes_json(frames: &Json, id: &str) -> Result<(), (u16, String, String)> {
    let items = frames
        .as_array()
        .ok_or_else(|| invalid(format!("clip {id} keyframes must be an array")))?;
    if items.len() > 64 {
        return Err(invalid(format!("clip {id} has too many keyframes")));
    }
    let mut prev_at = 0u64;
    for (idx, item) in items.iter().enumerate() {
        reject(item, &["at_us", "focus_x", "focus_y", "zoom"], "keyframe")?;
        let at = item
            .get("at_us")
            .and_then(Json::as_u64)
            .ok_or_else(|| invalid(format!("clip {id} keyframe at_us required")))?;
        if at > MAX_TIMELINE_US || (idx > 0 && at < prev_at) {
            return Err(invalid(format!("clip {id} keyframe timing invalid")));
        }
        let zoom = item.get("zoom").and_then(Json::as_f64).unwrap_or(1.0);
        let fx = item.get("focus_x").and_then(Json::as_f64).unwrap_or(0.5);
        let fy = item.get("focus_y").and_then(Json::as_f64).unwrap_or(0.5);
        if !(1.0..=4.0).contains(&zoom) || !(0.0..=1.0).contains(&fx) || !(0.0..=1.0).contains(&fy)
        {
            return Err(invalid(format!("clip {id} keyframe value out of range")));
        }
        prev_at = at;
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
