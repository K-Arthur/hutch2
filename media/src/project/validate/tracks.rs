//! Track, clip and caption cue validation for the edit project schema.

use std::collections::BTreeSet;

use serde_json::Value;

use super::super::{Clip, MAX_CANVAS_DIM, MAX_TIMELINE_US, Overlay, Project, Reframe, Track};
use crate::captions::Cue;
use crate::error::{EngineResult, invalid};

use super::valid_id;

pub(super) fn validate_tracks(project: &Project) -> EngineResult<()> {
    if project.tracks.len() > 16 {
        return Err(invalid("invalid_project", "project has too many tracks"));
    }
    let mut state = TrackState::default();
    let mut video_index = 0usize;
    for track in &project.tracks {
        validate_track(track, project, &mut state, video_index)?;
        if track.kind == "video" {
            video_index += 1;
        }
        if state.total_clips > 512 || state.total_cues > 1000 {
            return Err(invalid(
                "invalid_project",
                "timeline exceeds clip or cue limits",
            ));
        }
    }
    Ok(())
}

#[derive(Default)]
struct TrackState {
    track_ids: BTreeSet<String>,
    clip_ids: BTreeSet<String>,
    cue_ids: BTreeSet<String>,
    total_clips: usize,
    total_cues: usize,
}

fn validate_track(
    track: &Track,
    project: &Project,
    state: &mut TrackState,
    video_index: usize,
) -> EngineResult<()> {
    if !valid_id(&track.id) || !state.track_ids.insert(track.id.clone()) {
        return Err(invalid(
            "invalid_project",
            format!("track id {} is invalid or duplicated", track.id),
        ));
    }
    if track.kind == "subtitle" {
        state.total_cues += validate_subtitle_track(track, &mut state.cue_ids)?;
        return Ok(());
    }
    if !matches!(track.kind.as_str(), "video" | "audio") {
        return Err(invalid(
            "invalid_project",
            format!("track {} has unknown kind {}", track.id, track.kind),
        ));
    }
    if !track.cues.is_empty() {
        return Err(invalid(
            "invalid_project",
            format!("track {} cannot contain cues", track.id),
        ));
    }
    validate_role(track)?;
    if track.kind == "video" {
        validate_video_track(track, project, &mut state.clip_ids, video_index)?;
    } else {
        validate_audio_track(track, project, &mut state.clip_ids)?;
    }
    state.total_clips += track.clips.len();
    Ok(())
}

fn validate_role(track: &Track) -> EngineResult<()> {
    if let Some(role) = &track.role
        && !matches!(role.as_str(), "voice" | "music" | "other")
    {
        return Err(invalid(
            "invalid_project",
            format!("track {} has unknown role {role}", track.id),
        ));
    }
    if track.duck && track.role.as_deref() != Some("music") {
        return Err(invalid(
            "invalid_project",
            format!("track {} duck requires role music", track.id),
        ));
    }
    Ok(())
}

fn validate_subtitle_track(track: &Track, cue_ids: &mut BTreeSet<String>) -> EngineResult<usize> {
    if !track.clips.is_empty() {
        return Err(invalid(
            "invalid_project",
            format!("subtitle track {} cannot contain clips", track.id),
        ));
    }
    if track.role.is_some() || track.duck {
        return Err(invalid(
            "invalid_project",
            format!("subtitle track {} cannot carry audio role/duck", track.id),
        ));
    }
    if track.cues.len() > 1000 {
        return Err(invalid(
            "invalid_project",
            format!("subtitle track {} has too many cues", track.id),
        ));
    }
    let mut previous_start = 0u64;
    for cue in &track.cues {
        validate_cue(cue, cue_ids, &mut previous_start)?;
    }
    Ok(track.cues.len())
}

fn validate_video_track(
    track: &Track,
    project: &Project,
    clip_ids: &mut BTreeSet<String>,
    video_index: usize,
) -> EngineResult<()> {
    if track.clips.len() > 256 {
        return Err(invalid(
            "invalid_project",
            format!("video track {} has too many clips", track.id),
        ));
    }
    let mut previous_end = 0u64;
    let mut sorted: Vec<&Clip> = track.clips.iter().collect();
    sorted.sort_by_key(|clip| clip.timeline_in_us);
    for clip in sorted {
        validate_clip(clip, track, project, clip_ids)?;
        if video_index == 0 {
            if clip.overlay.is_some() {
                return Err(invalid(
                    "invalid_project",
                    format!(
                        "clip {} on base video track cannot carry overlay placement",
                        clip.id
                    ),
                ));
            }
            if clip.timeline_in_us < previous_end {
                return Err(invalid(
                    "invalid_project",
                    format!("base video clips overlap at {}", clip.id),
                ));
            }
            previous_end = clip.timeline_out_us();
        }
    }
    Ok(())
}

fn validate_audio_track(
    track: &Track,
    project: &Project,
    clip_ids: &mut BTreeSet<String>,
) -> EngineResult<()> {
    if track.clips.len() > 256 {
        return Err(invalid(
            "invalid_project",
            format!("audio track {} has too many clips", track.id),
        ));
    }
    for clip in &track.clips {
        validate_clip(clip, track, project, clip_ids)?;
        if clip.reframe.is_some() || clip.overlay.is_some() {
            return Err(invalid(
                "invalid_project",
                format!("audio clip {} cannot carry reframe or overlay", clip.id),
            ));
        }
        if !asset_supports_audio(project, &clip.asset) {
            return Err(invalid(
                "invalid_project",
                format!("audio clip {} references asset without audio", clip.id),
            ));
        }
    }
    Ok(())
}

fn asset_supports_audio(project: &Project, asset_id: &str) -> bool {
    project
        .assets
        .get(asset_id)
        .is_some_and(|asset| asset.kind == "audio" || (asset.kind == "video" && asset.has_audio()))
}

fn validate_clip(
    clip: &Clip,
    track: &Track,
    project: &Project,
    clip_ids: &mut BTreeSet<String>,
) -> EngineResult<()> {
    if !valid_id(&clip.id) || !clip_ids.insert(clip.id.clone()) {
        return Err(invalid(
            "invalid_project",
            format!("clip id {} is invalid or duplicated", clip.id),
        ));
    }
    let asset = project.assets.get(&clip.asset).ok_or_else(|| {
        invalid(
            "invalid_project",
            format!("clip {} references unknown asset {}", clip.id, clip.asset),
        )
    })?;
    if track.kind == "video" && asset.kind != "video" {
        return Err(invalid(
            "invalid_project",
            format!(
                "video clip {} references non-video asset {}",
                clip.id, clip.asset
            ),
        ));
    }
    if clip.source_in_us >= clip.source_out_us {
        return Err(invalid(
            "invalid_project",
            format!("clip {} has an empty source range", clip.id),
        ));
    }
    if clip.source_out_us > asset.duration_us.saturating_add(10_000) {
        return Err(invalid(
            "invalid_project",
            format!("clip {} source range exceeds asset duration", clip.id),
        ));
    }
    if clip.timeline_in_us > MAX_TIMELINE_US || clip.timeline_out_us() > MAX_TIMELINE_US {
        return Err(invalid(
            "invalid_project",
            format!("clip {} timeline is out of range", clip.id),
        ));
    }
    validate_clip_options(clip)
}

fn validate_clip_options(clip: &Clip) -> EngineResult<()> {
    if let Some(speed) = &clip.speed
        && speed != "1/1"
    {
        return Err(invalid(
            "unsupported_speed",
            format!("clip {} speed {speed} is not supported in Phase 1", clip.id),
        ));
    }
    if let Some(reframe) = &clip.reframe {
        validate_reframe(clip, reframe)?;
    }
    if let Some(overlay) = &clip.overlay {
        validate_overlay(clip, overlay)?;
    }
    if let Some(gain) = clip.gain_db
        && (!gain.is_finite() || !(-60.0..=24.0).contains(&gain))
    {
        return Err(invalid(
            "invalid_project",
            format!("clip {} gain_db must be between -60 and 24", clip.id),
        ));
    }
    if let Some(target) = clip.loudness_target_lufs
        && (!target.is_finite() || !(-60.0..=-5.0).contains(&target))
    {
        return Err(invalid(
            "invalid_project",
            format!(
                "clip {} loudness target must be between -60 and -5 LUFS",
                clip.id
            ),
        ));
    }
    Ok(())
}

fn validate_reframe(clip: &Clip, reframe: &Reframe) -> EngineResult<()> {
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
    Ok(())
}

fn validate_overlay(clip: &Clip, overlay: &Overlay) -> EngineResult<()> {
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

fn validate_cue(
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

#[allow(dead_code)]
fn _value_marker(_: &Value) {}
