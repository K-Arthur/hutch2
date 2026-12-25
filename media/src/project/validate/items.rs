//! Reframe, overlay and subtitle cue validation helpers split from `tracks.rs`.

use std::collections::BTreeSet;

use crate::captions::Cue;
use crate::error::{EngineResult, invalid};
use crate::project::{Clip, MAX_CANVAS_DIM, MAX_TIMELINE_US, Overlay, Reframe, ReframeKeyframe};

use super::super::valid_id;

pub(super) fn validate_reframe(clip: &Clip, reframe: &Reframe) -> EngineResult<()> {
    if reframe.mode != "center" {
        return Err(invalid(
            "unsupported_reframe_mode",
            format!(
                "clip {} reframe mode {} is not supported",
                clip.id, reframe.mode
            ),
        ));
    }
    for focus in [reframe.focus_x, reframe.focus_y].into_iter().flatten() {
        if !focus.is_finite() || !(0.0..=1.0).contains(&focus) {
            return Err(invalid(
                "invalid_project",
                format!("clip {} reframe focus must be between 0 and 1", clip.id),
            ));
        }
    }
    if let Some(zoom) = reframe.zoom
        && (!zoom.is_finite() || !(1.0..=4.0).contains(&zoom))
    {
        return Err(invalid(
            "invalid_project",
            format!("clip {} reframe zoom must be between 1.0 and 4.0", clip.id),
        ));
    }
    if let Some(keyframes) = &reframe.keyframes {
        validate_reframe_keyframes(clip, keyframes)?;
    }
    Ok(())
}

fn validate_reframe_keyframes(clip: &Clip, keyframes: &[ReframeKeyframe]) -> EngineResult<()> {
    if keyframes.len() > 64 {
        return Err(invalid(
            "invalid_project",
            format!("clip {} has too many reframe keyframes", clip.id),
        ));
    }
    let mut prev_at = 0u64;
    for (idx, kf) in keyframes.iter().enumerate() {
        if kf.at_us > MAX_TIMELINE_US || (idx > 0 && kf.at_us < prev_at) {
            return Err(invalid(
                "invalid_project",
                format!("clip {} reframe keyframe timing is invalid", clip.id),
            ));
        }
        if !kf.focus_x.is_finite()
            || !(0.0..=1.0).contains(&kf.focus_x)
            || !kf.focus_y.is_finite()
            || !(0.0..=1.0).contains(&kf.focus_y)
            || !kf.zoom.is_finite()
            || !(1.0..=4.0).contains(&kf.zoom)
        {
            return Err(invalid(
                "invalid_project",
                format!("clip {} reframe keyframe values out of range", clip.id),
            ));
        }
        prev_at = kf.at_us;
    }
    Ok(())
}

pub(super) fn validate_overlay(clip: &Clip, overlay: &Overlay) -> EngineResult<()> {
    if matches!(
        (overlay.width, overlay.height),
        (Some(_), None) | (None, Some(_))
    ) {
        return Err(invalid(
            "invalid_project",
            format!(
                "clip {} overlay needs both width and height or neither",
                clip.id
            ),
        ));
    }
    for dim in [overlay.width, overlay.height].into_iter().flatten() {
        if !(2..=MAX_CANVAS_DIM).contains(&dim) || !dim.is_multiple_of(2) {
            return Err(invalid(
                "invalid_project",
                format!("clip {} overlay dimensions invalid", clip.id),
            ));
        }
    }
    for axis in [overlay.x, overlay.y].into_iter().flatten() {
        if !(-(MAX_CANVAS_DIM as i64)..=MAX_CANVAS_DIM as i64).contains(&axis) {
            return Err(invalid(
                "invalid_project",
                format!("clip {} overlay offset is out of range", clip.id),
            ));
        }
    }
    Ok(())
}

pub(super) fn validate_cue(
    cue: &Cue,
    cue_ids: &mut BTreeSet<String>,
    previous_start: &mut u64,
) -> EngineResult<()> {
    if !valid_id(&cue.id) || !cue_ids.insert(cue.id.clone()) {
        return Err(invalid(
            "invalid_project",
            format!("cue id {} is invalid or duplicated", cue.id),
        ));
    }
    if (cue.start_us >= cue.end_us)
        || cue.end_us > MAX_TIMELINE_US
        || cue.start_us < *previous_start
    {
        return Err(invalid(
            "invalid_project",
            format!("cue {} timing is invalid or unordered", cue.id),
        ));
    }
    *previous_start = cue.start_us;
    if cue.text.trim().is_empty() || cue.text.chars().count() > 400 || cue.text.contains('\0') {
        return Err(invalid(
            "invalid_project",
            format!("cue {} text is empty or too long", cue.id),
        ));
    }
    if cue.words.len() > 64 {
        return Err(invalid(
            "invalid_project",
            format!("cue {} has too many words", cue.id),
        ));
    }
    let mut last_start = 0u64;
    for word in &cue.words {
        if word.text.trim().is_empty()
            || word.start_us > word.end_us
            || word.start_us < last_start
            || word.end_us > cue.end_us.saturating_add(100_000)
            || word.start_us < cue.start_us.saturating_sub(100_000)
        {
            return Err(invalid(
                "invalid_project",
                format!("cue {} word timing is invalid", cue.id),
            ));
        }
        last_start = word.start_us;
    }
    Ok(())
}
