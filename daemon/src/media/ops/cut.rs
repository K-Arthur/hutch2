//! Ripple cut and silence-removal timeline mapping for edit operations.

use std::collections::BTreeSet;

use crate::json::Json;
use crate::media::RouteError;

mod keep;
use crate::media::util::{bad_request, set};

pub fn ripple_remove_range(doc: &mut Json, start_us: u64, end_us: u64) -> Result<(), RouteError> {
    if end_us <= start_us {
        return Err(bad_request("invalid_operation", "ripple range is empty"));
    }
    let range = RippleRange {
        start_us,
        end_us,
        shifted: end_us - start_us,
    };
    let mut used = collect_clip_ids(doc);
    let Some(tracks) = doc_object_mut_tracks(doc) else {
        return Err(bad_request("invalid_project", "tracks missing"));
    };
    for track in tracks.iter_mut() {
        ripple_track(track, &range, &mut used);
    }
    Ok(())
}

struct RippleRange {
    start_us: u64,
    end_us: u64,
    shifted: u64,
}

fn ripple_track(track: &mut Json, range: &RippleRange, used: &mut BTreeSet<String>) {
    if track.get("kind").and_then(Json::as_str) == Some("subtitle") {
        return;
    }
    let Some(clips) = track
        .get("clips")
        .and_then(Json::as_array)
        .map(<[Json]>::to_vec)
    else {
        return;
    };
    let mut rebuilt = Vec::new();
    for clip in clips {
        rebuilt.extend(ripple_clip(clip, range, used));
    }
    sort_clips(&mut rebuilt);
    set(track, "clips", Json::Array(rebuilt));
}

fn ripple_clip(clip: Json, range: &RippleRange, used: &mut BTreeSet<String>) -> Vec<Json> {
    let (timeline_in, source_in, clip_out) = clip_timing(&clip);
    if clip_out <= range.start_us || timeline_in >= range.end_us {
        return vec![ripple_keep(clip, timeline_in, range)];
    }
    let mut rebuilt = Vec::new();
    if timeline_in < range.start_us {
        let mut prefix = clip.clone();
        set(
            &mut prefix,
            "source_out_us",
            Json::from(source_in + (range.start_us - timeline_in)),
        );
        rebuilt.push(prefix.clone());
        if clip_out > range.end_us {
            let base = clip_id(&prefix);
            rebuilt.push(ripple_suffix(
                clip,
                &base,
                true,
                timeline_in,
                source_in,
                range,
                used,
            ));
        }
    } else if clip_out > range.end_us {
        let base = clip_id(&clip);
        rebuilt.push(ripple_suffix(
            clip,
            &base,
            false,
            timeline_in,
            source_in,
            range,
            used,
        ));
    }
    rebuilt
}

pub(super) fn clip_timing(clip: &Json) -> (u64, u64, u64) {
    let timeline_in = clip
        .get("timeline_in_us")
        .and_then(Json::as_u64)
        .unwrap_or(0);
    let source_in = clip.get("source_in_us").and_then(Json::as_u64).unwrap_or(0);
    let source_out = clip
        .get("source_out_us")
        .and_then(Json::as_u64)
        .unwrap_or(source_in);
    (
        timeline_in,
        source_in,
        timeline_in.saturating_add(source_out.saturating_sub(source_in)),
    )
}

fn ripple_keep(mut clip: Json, timeline_in: u64, range: &RippleRange) -> Json {
    if timeline_in >= range.end_us {
        set(
            &mut clip,
            "timeline_in_us",
            Json::from(timeline_in - range.shifted),
        );
    }
    clip
}

pub(super) fn sort_clips(clips: &mut [Json]) {
    clips.sort_by_key(|clip| {
        clip.get("timeline_in_us")
            .and_then(Json::as_u64)
            .unwrap_or(0)
    });
}

#[allow(clippy::too_many_arguments)]
fn ripple_suffix(
    mut suffix: Json,
    base_id: &str,
    rename: bool,
    timeline_in: u64,
    source_in: u64,
    range: &RippleRange,
    used: &mut BTreeSet<String>,
) -> Json {
    if rename {
        let new_id = unique_id(format!("{base_id}_b"), used);
        set(&mut suffix, "id", Json::string(new_id));
    }
    set(
        &mut suffix,
        "source_in_us",
        Json::from(source_in + (range.end_us - timeline_in)),
    );
    set(&mut suffix, "timeline_in_us", Json::from(range.start_us));
    suffix
}

pub fn base_duration_us(doc: &Json) -> u64 {
    let Some(tracks) = doc.get("tracks").and_then(Json::as_array) else {
        return 0;
    };
    let video_end = tracks
        .iter()
        .find(|track| track.get("kind").and_then(Json::as_str) == Some("video"))
        .map(max_clip_end)
        .unwrap_or(0);
    if video_end > 0 {
        return video_end;
    }
    tracks
        .iter()
        .filter(|track| track.get("kind").and_then(Json::as_str) != Some("subtitle"))
        .map(max_clip_end)
        .max()
        .unwrap_or(0)
}

fn max_clip_end(track: &Json) -> u64 {
    track
        .get("clips")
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

pub fn parse_silences(value: &Json) -> Result<Vec<(u64, u64)>, RouteError> {
    let items = value
        .as_array()
        .ok_or_else(|| bad_request("invalid_operation", "silences must be an array"))?;
    if items.len() > 512 {
        return Err(bad_request("invalid_operation", "too many silences"));
    }
    let mut out = Vec::new();
    for item in items {
        let start = item.get("start_us").and_then(Json::as_u64).ok_or_else(|| {
            bad_request("invalid_operation", "silence.start_us must be an integer")
        })?;
        let end = item
            .get("end_us")
            .and_then(Json::as_u64)
            .ok_or_else(|| bad_request("invalid_operation", "silence.end_us must be an integer"))?;
        if start >= end {
            return Err(bad_request("invalid_operation", "silence range is empty"));
        }
        out.push((start, end));
    }
    out.sort();
    Ok(out)
}

pub fn remove_silence_intervals(
    doc: &mut Json,
    silences: &[(u64, u64)],
    margin_us: u64,
) -> Result<(), RouteError> {
    let duration = base_duration_us(doc);
    if duration == 0 {
        return Err(bad_request(
            "invalid_operation",
            "timeline has no media duration",
        ));
    }
    let mut cuts: Vec<(u64, u64)> = Vec::new();
    for (start, end) in silences {
        let cut_start = start.saturating_add(margin_us).min(duration);
        let cut_end = end.saturating_sub(margin_us).min(duration);
        if cut_end > cut_start {
            cuts.push((cut_start, cut_end));
        }
    }
    cuts.sort();
    let mut merged: Vec<(u64, u64)> = Vec::new();
    for (start, end) in cuts {
        if let Some(last) = merged.last_mut()
            && start <= last.1
        {
            last.1 = last.1.max(end);
            continue;
        }
        merged.push((start, end));
    }
    let mut kept = Vec::new();
    let mut cursor = 0u64;
    for (start, end) in &merged {
        if *start > cursor {
            kept.push((cursor, *start));
        }
        cursor = (*end).max(cursor);
    }
    if cursor < duration {
        kept.push((cursor, duration));
    }
    if kept.is_empty() || kept.iter().all(|(start, end)| end <= start) {
        return Err(bad_request(
            "invalid_operation",
            "removing these silences leaves no content",
        ));
    }
    keep::apply_keep_intervals(doc, &kept);
    Ok(())
}

fn doc_object_mut_tracks(doc: &mut Json) -> Option<&mut Vec<Json>> {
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

pub fn collect_clip_ids(doc: &Json) -> BTreeSet<String> {
    let mut ids = BTreeSet::new();
    if let Some(tracks) = doc.get("tracks").and_then(Json::as_array) {
        for track in tracks {
            if let Some(clips) = track.get("clips").and_then(Json::as_array) {
                for clip in clips {
                    if let Some(id) = clip.get("id").and_then(Json::as_str) {
                        ids.insert(id.to_string());
                    }
                }
            }
        }
    }
    ids
}

pub fn unique_id(base: String, used: &mut BTreeSet<String>) -> String {
    if used.insert(base.clone()) {
        return base;
    }
    for suffix in 2..=99_999 {
        let candidate = format!("{base}_{suffix}");
        if used.insert(candidate.clone()) {
            return candidate;
        }
    }
    format!("{base}_{}", used.len() + 1)
}

pub(super) fn clip_id(clip: &Json) -> String {
    clip.get("id")
        .and_then(Json::as_str)
        .unwrap_or("clip")
        .to_string()
}
