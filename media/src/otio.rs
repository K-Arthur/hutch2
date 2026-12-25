//! OTIO-compatible `.otio` JSON mapping for the supported edit subset.

mod import;

use serde_json::{Value, json};

use crate::error::{EngineError, invalid};
use crate::probe::parse_rational;
use crate::project::{Asset, Clip, Marker, Project, Track};

pub use import::import_otio;

const OTIO_RATE_FALLBACK: f64 = 30.0;

pub fn export_project(project: &Project) -> Result<Value, EngineError> {
    let rate = parse_rational(&project.canvas.fps).unwrap_or(OTIO_RATE_FALLBACK);
    let children = export_tracks(project, rate)?;
    let markers = export_markers(project, rate);
    let stack = json!({
        "OTIO_SCHEMA": "Stack.1",
        "name": "tracks",
        "children": children,
        "markers": markers,
        "metadata": {},
    });
    let outputs: Vec<Value> = project.outputs.iter().map(|output| json!(output)).collect();
    Ok(json!({
        "OTIO_SCHEMA": "Timeline.1",
        "name": project.name.clone().unwrap_or_else(|| project.project_id.clone()),
        "global_start_time": rational_time(0, rate),
        "tracks": stack,
        "metadata": {"hutch": {
            "project_id": project.project_id,
            "schema_version": project.schema_version,
            "revision": project.revision,
            "name": project.name,
            "canvas": project.canvas,
            "markers": markers,
            "outputs": outputs,
            "project_metadata": project.metadata,
        }},
    }))
}

fn export_tracks(project: &Project, rate: f64) -> Result<Vec<Value>, EngineError> {
    let mut children = Vec::new();
    let mut video_index = 0usize;
    for track in &project.tracks {
        if track.kind == "video" {
            video_index += 1;
        }
        children.push(export_track(project, track, video_index, rate)?);
    }
    Ok(children)
}

fn export_track(
    project: &Project,
    track: &Track,
    video_index: usize,
    rate: f64,
) -> Result<Value, EngineError> {
    let otio_kind = if track.kind == "audio" {
        "Audio"
    } else {
        "Video"
    };
    let mut children = Vec::new();
    let mut cursor = 0u64;
    for clip in &track.clips {
        if track.kind != "video" || video_index <= 1 {
            if clip.timeline_in_us > cursor {
                let gap = clip.timeline_in_us - cursor;
                children.push(json!({
                    "OTIO_SCHEMA": "Gap.1",
                    "name": "",
                    "source_range": time_range(0, gap, rate),
                    "metadata": {},
                }));
                cursor = clip.timeline_in_us;
            }
            cursor = cursor.max(clip.timeline_out_us());
        }
        let asset = project
            .assets
            .get(&clip.asset)
            .ok_or_else(|| invalid("invalid_project", format!("clip {} asset missing", clip.id)))?;
        children.push(clip_item(clip, asset, rate));
    }
    Ok(json!({
        "OTIO_SCHEMA": "Track.1",
        "name": track.id,
        "kind": otio_kind,
        "children": children,
        "metadata": {"hutch": track_metadata(track)},
    }))
}

fn export_markers(project: &Project, rate: f64) -> Vec<Value> {
    project
        .markers
        .iter()
        .map(|marker: &Marker| {
            json!({
                "OTIO_SCHEMA": "Marker.2",
                "name": marker.label,
                "marked_range": time_range(marker.at_us, 0, rate),
                "metadata": {"hutch": {"at_us": marker.at_us}},
            })
        })
        .collect()
}

fn track_metadata(track: &Track) -> Value {
    json!({
        "id": track.id,
        "kind": track.kind,
        "role": track.role,
        "duck": track.duck,
        "burn": track.burn,
        "cues": track.cues.iter().map(|cue| json!(cue)).collect::<Vec<_>>(),
    })
}

fn clip_item(clip: &Clip, asset: &Asset, rate: f64) -> Value {
    let effects = clip_effects(clip, rate);
    json!({
        "OTIO_SCHEMA": "Clip.1",
        "name": clip.id,
        "source_range": time_range(clip.source_in_us, clip.source_duration_us(), rate),
        "media_reference": {
            "OTIO_SCHEMA": "ExternalReference.1",
            "target_url": asset.path,
            "available_range": time_range(0, asset.duration_us, rate),
            "metadata": {"hutch": asset},
        },
        "effects": effects,
        "metadata": {"hutch": clip_metadata(clip)},
    })
}

fn clip_effects(clip: &Clip, rate: f64) -> Vec<Value> {
    let Some(reframe) = &clip.reframe else {
        return Vec::new();
    };
    if !reframe.has_zoom_or_keyframes() {
        return Vec::new();
    }
    let keyframes: Vec<Value> = reframe
        .keyframes
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .map(|kf| {
            json!({
                "time": rational_time(kf.at_us, rate),
                "focus_x": kf.focus_x,
                "focus_y": kf.focus_y,
                "zoom": kf.zoom,
            })
        })
        .collect();
    vec![json!({
        "OTIO_SCHEMA": "Effect.1",
        "name": "Punch-in Transform",
        "effect_name": "Transform",
        "metadata": {
            "hutch": {
                "mode": reframe.mode,
                "focus_x": reframe.focus_x.unwrap_or(0.5),
                "focus_y": reframe.focus_y.unwrap_or(0.5),
                "zoom": reframe.zoom.unwrap_or(1.0),
                "keyframes": keyframes,
            }
        },
    })]
}

fn clip_metadata(clip: &Clip) -> Value {
    json!({
        "id": clip.id,
        "asset": clip.asset,
        "source_in_us": clip.source_in_us,
        "source_out_us": clip.source_out_us,
        "timeline_in_us": clip.timeline_in_us,
        "speed": clip.speed,
        "reframe": clip.reframe,
        "overlay": clip.overlay,
        "gain_db": clip.gain_db,
        "loudness_target_lufs": clip.loudness_target_lufs,
    })
}

fn rational_time(us: u64, rate: f64) -> Value {
    let value = ((us as f64 / 1_000_000.0) * rate * 1_000_000.0).round() / 1_000_000.0;
    json!({"OTIO_SCHEMA": "RationalTime.1", "rate": rate, "value": value})
}

fn time_range(start_us: u64, duration_us: u64, rate: f64) -> Value {
    json!({
        "OTIO_SCHEMA": "TimeRange.1",
        "start_time": rational_time(start_us, rate),
        "duration": rational_time(duration_us, rate),
    })
}
