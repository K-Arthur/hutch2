//! Timeline edit operations: trim, split, ripple delete, insert and reorder.

use std::collections::BTreeSet;

use crate::json::Json;
use crate::media::util::{bad_request, optional_u64, reject_unknown, set, string_field, u64_field};
use crate::media::{RouteError, validate};

use super::cut;
use super::{
    clip_mut, clip_not_found, find_track, locate_clip, optional_bool, track_max_end,
    track_mut_field, track_not_found, tracks, tracks_mut,
};

pub(super) fn op_trim_clip(doc: &mut Json, op: &Json) -> Result<(), RouteError> {
    reject_unknown(
        op,
        &["type", "clip_id", "source_in_us", "source_out_us"],
        "op",
    )?;
    let clip_id = string_field(op, "clip_id", "op")?;
    let new_in = optional_u64(op, "source_in_us", "op")?;
    let new_out = optional_u64(op, "source_out_us", "op")?;
    if new_in.is_none() && new_out.is_none() {
        return Err(bad_request(
            "invalid_operation",
            "trim_clip needs source_in_us or source_out_us",
        ));
    }
    let clip = clip_mut(doc, &clip_id).ok_or_else(|| clip_not_found(&clip_id))?;
    let old_in = u64_field(clip, "source_in_us", "clip")?;
    let old_out = u64_field(clip, "source_out_us", "clip")?;
    let final_in = new_in.unwrap_or(old_in);
    let final_out = new_out.unwrap_or(old_out);
    if final_in >= final_out {
        return Err(bad_request(
            "invalid_operation",
            "trimmed clip would have an empty source range",
        ));
    }
    set(clip, "source_in_us", Json::from(final_in));
    set(clip, "source_out_us", Json::from(final_out));
    Ok(())
}

pub(super) fn op_split_clip(doc: &mut Json, op: &Json) -> Result<(), RouteError> {
    reject_unknown(op, &["type", "clip_id", "at_us"], "op")?;
    let clip_id = string_field(op, "clip_id", "op")?;
    let at_us = u64_field(op, "at_us", "op")?;
    let (track_index, clip_index) =
        locate_clip(doc, &clip_id).ok_or_else(|| clip_not_found(&clip_id))?;
    let clip = tracks(doc)
        .and_then(|tracks| tracks.get(track_index))
        .and_then(|track| track.get("clips"))
        .and_then(Json::as_array)
        .and_then(|clips| clips.get(clip_index))
        .cloned()
        .ok_or_else(|| clip_not_found(&clip_id))?;
    let timeline_in = u64_field(&clip, "timeline_in_us", "clip")?;
    let source_in = u64_field(&clip, "source_in_us", "clip")?;
    let source_out = u64_field(&clip, "source_out_us", "clip")?;
    let clip_end = timeline_in + (source_out - source_in);
    if at_us <= timeline_in || at_us >= clip_end {
        return Err(bad_request(
            "invalid_operation",
            "split point must be inside the clip's timeline range",
        ));
    }
    let offset = at_us - timeline_in;
    let mut used = cut::collect_clip_ids(doc);
    let mut first = clip.clone();
    set(&mut first, "source_out_us", Json::from(source_in + offset));
    let mut second = clip;
    let second_id = cut::unique_id(format!("{clip_id}_b"), &mut used);
    set(&mut second, "id", Json::string(second_id));
    set(&mut second, "source_in_us", Json::from(source_in + offset));
    set(&mut second, "timeline_in_us", Json::from(at_us));
    let track = tracks_mut(doc)
        .and_then(|tracks| tracks.get_mut(track_index))
        .ok_or_else(|| clip_not_found(&clip_id))?;
    if let Some(Json::Array(clips)) = track_mut_field(track, "clips") {
        clips[clip_index] = first;
        clips.insert(clip_index + 1, second);
    }
    Ok(())
}

pub(super) fn op_delete_clip(doc: &mut Json, op: &Json) -> Result<(), RouteError> {
    reject_unknown(op, &["type", "clip_id", "ripple"], "op")?;
    let clip_id = string_field(op, "clip_id", "op")?;
    let ripple = optional_bool(op, "ripple", true)?;
    let (track_index, clip_index) =
        locate_clip(doc, &clip_id).ok_or_else(|| clip_not_found(&clip_id))?;
    let clip = tracks(doc)
        .and_then(|tracks| tracks.get(track_index))
        .and_then(|track| track.get("clips"))
        .and_then(Json::as_array)
        .and_then(|clips| clips.get(clip_index))
        .cloned()
        .ok_or_else(|| clip_not_found(&clip_id))?;
    if ripple {
        let timeline_in = u64_field(&clip, "timeline_in_us", "clip")?;
        let source_in = u64_field(&clip, "source_in_us", "clip")?;
        let source_out = u64_field(&clip, "source_out_us", "clip")?;
        let timeline_out = timeline_in + (source_out - source_in);
        cut::ripple_remove_range(doc, timeline_in, timeline_out)?;
        return Ok(());
    }
    let track = tracks_mut(doc)
        .and_then(|tracks| tracks.get_mut(track_index))
        .ok_or_else(|| clip_not_found(&clip_id))?;
    if let Some(Json::Array(clips)) = track_mut_field(track, "clips")
        && clip_index < clips.len()
    {
        clips.remove(clip_index);
    }
    Ok(())
}

pub(super) fn op_insert_clip(doc: &mut Json, op: &Json) -> Result<(), RouteError> {
    reject_unknown(op, &["type", "track_id", "clip", "ripple"], "op")?;
    let track_id = string_field(op, "track_id", "op")?;
    let ripple = optional_bool(op, "ripple", true)?;
    let raw_clip = op
        .get("clip")
        .ok_or_else(|| bad_request("invalid_operation", "insert_clip needs clip"))?;
    let mut clip = raw_clip.clone();
    check_insert_fields(&clip)?;
    let (source_in, source_out) = clip_source_range(&clip)?;
    let duration = source_out - source_in;
    let track_index = find_track(doc, &track_id).ok_or_else(|| track_not_found(&track_id))?;
    let track_end = track_max_end(doc, track_index);
    let timeline_in = optional_u64(&clip, "timeline_in_us", "clip")?.unwrap_or(track_end);
    let mut used = cut::collect_clip_ids(doc);
    let id = resolve_clip_id(&clip, &mut used)?;
    set(&mut clip, "id", Json::string(id));
    set(&mut clip, "timeline_in_us", Json::from(timeline_in));
    if ripple && timeline_in < track_end {
        shift_clips_from(doc, timeline_in, duration);
    }
    append_clip_to_track(doc, &track_id, track_index, clip)?;
    Ok(())
}

fn check_insert_fields(clip: &Json) -> Result<(), RouteError> {
    let allowed = [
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
        "synthetic_media",
        "provenance",
    ];
    let entries = clip
        .as_object()
        .ok_or_else(|| bad_request("invalid_operation", "clip must be an object"))?;
    for (key, _) in entries {
        if !allowed.contains(&key.as_str()) {
            return Err(bad_request(
                "invalid_operation",
                format!("clip: unknown field {key}"),
            ));
        }
    }
    Ok(())
}

fn clip_source_range(clip: &Json) -> Result<(u64, u64), RouteError> {
    let source_in = u64_field(clip, "source_in_us", "clip")?;
    let source_out = u64_field(clip, "source_out_us", "clip")?;
    if source_in >= source_out {
        return Err(bad_request(
            "invalid_operation",
            "clip source range is empty",
        ));
    }
    Ok((source_in, source_out))
}

fn append_clip_to_track(
    doc: &mut Json,
    track_id: &str,
    track_index: usize,
    clip: Json,
) -> Result<(), RouteError> {
    let track = tracks_mut(doc)
        .and_then(|tracks| tracks.get_mut(track_index))
        .ok_or_else(|| track_not_found(track_id))?;
    if let Some(Json::Array(clips)) = track_mut_field(track, "clips") {
        clips.push(clip);
        clips.sort_by_key(|item| {
            item.get("timeline_in_us")
                .and_then(Json::as_u64)
                .unwrap_or(0)
        });
    }
    Ok(())
}

pub(super) fn shift_clips_from(doc: &mut Json, at_us: u64, duration: u64) {
    if let Some(tracks) = tracks_mut(doc) {
        for track in tracks.iter_mut() {
            if track.get("kind").and_then(Json::as_str) == Some("subtitle") {
                continue;
            }
            if let Some(Json::Array(clips)) = track_mut_field(track, "clips") {
                for clip in clips.iter_mut() {
                    let start = clip
                        .get("timeline_in_us")
                        .and_then(Json::as_u64)
                        .unwrap_or(0);
                    if start >= at_us {
                        set(clip, "timeline_in_us", Json::from(start + duration));
                    }
                }
            }
        }
    }
}

pub(super) fn op_reorder_clips(doc: &mut Json, op: &Json) -> Result<(), RouteError> {
    reject_unknown(op, &["type", "track_id", "order"], "op")?;
    let track_id = string_field(op, "track_id", "op")?;
    let order = parse_order(op)?;
    let track_index = find_track(doc, &track_id).ok_or_else(|| track_not_found(&track_id))?;
    let clips = tracks(doc)
        .and_then(|tracks| tracks.get(track_index))
        .and_then(|track| track.get("clips"))
        .and_then(Json::as_array)
        .ok_or_else(|| track_not_found(&track_id))?
        .to_vec();
    let reordered = repack_clips(&clips, &order)?;
    let track = tracks_mut(doc)
        .and_then(|tracks| tracks.get_mut(track_index))
        .ok_or_else(|| track_not_found(&track_id))?;
    if let Some(field) = track_mut_field(track, "clips") {
        *field = Json::Array(reordered);
    }
    Ok(())
}

fn parse_order(op: &Json) -> Result<Vec<String>, RouteError> {
    let items = op
        .get("order")
        .and_then(Json::as_array)
        .ok_or_else(|| bad_request("invalid_operation", "order must be an array"))?;
    items
        .iter()
        .map(|item| {
            item.as_str()
                .map(str::to_string)
                .ok_or_else(|| bad_request("invalid_operation", "order entries must be clip ids"))
        })
        .collect()
}

fn repack_clips(clips: &[Json], order: &[String]) -> Result<Vec<Json>, RouteError> {
    let existing: BTreeSet<String> = clips
        .iter()
        .filter_map(|clip| clip.get("id").and_then(Json::as_str).map(str::to_string))
        .collect();
    let requested: BTreeSet<String> = order.iter().cloned().collect();
    if order.len() != clips.len() || existing != requested {
        return Err(bad_request(
            "invalid_operation",
            "order must be a permutation of the track's clip ids",
        ));
    }
    let mut cursor = clips
        .iter()
        .map(|clip| {
            clip.get("timeline_in_us")
                .and_then(Json::as_u64)
                .unwrap_or(0)
        })
        .min()
        .unwrap_or(0);
    let mut reordered = Vec::new();
    for id in order {
        let mut clip = clips
            .iter()
            .find(|item| item.get("id").and_then(Json::as_str) == Some(id.as_str()))
            .cloned()
            .ok_or_else(|| bad_request("invalid_operation", "order references a missing clip"))?;
        let source_in = u64_field(&clip, "source_in_us", "clip")?;
        let source_out = u64_field(&clip, "source_out_us", "clip")?;
        set(&mut clip, "timeline_in_us", Json::from(cursor));
        cursor += source_out - source_in;
        reordered.push(clip);
    }
    Ok(reordered)
}

fn resolve_clip_id(clip: &Json, used: &mut BTreeSet<String>) -> Result<String, RouteError> {
    let existing = clip
        .get("id")
        .and_then(Json::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    match existing {
        Some(id) => {
            if !validate::valid_id(&id) || used.contains(&id) {
                return Err(bad_request(
                    "invalid_operation",
                    format!("clip id {id} is invalid or duplicated"),
                ));
            }
            Ok(id)
        }
        None => Ok(cut::unique_id(format!("clip_{}", used.len() + 1), used)),
    }
}
