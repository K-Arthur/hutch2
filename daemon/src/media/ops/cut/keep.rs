//! Kept-interval remapping used by silence removal.

use std::collections::BTreeSet;

use crate::json::Json;
use crate::media::util::set;

use super::{clip_id, clip_timing, sort_clips, unique_id};

pub(super) fn apply_keep_intervals(doc: &mut Json, kept: &[(u64, u64)]) {
    let mapped = map_kept(kept);
    let mut used = super::collect_clip_ids(doc);
    let Some(tracks) = super::doc_object_mut_tracks(doc) else {
        return;
    };
    for track in tracks.iter_mut() {
        rewrite_kept_track(track, &mapped, &mut used);
    }
}

fn map_kept(kept: &[(u64, u64)]) -> Vec<(u64, u64, u64)> {
    let mut mapped = Vec::new();
    let mut new_cursor = 0u64;
    for (start, end) in kept {
        let length = end.saturating_sub(*start);
        if length == 0 {
            continue;
        }
        mapped.push((*start, *end, new_cursor));
        new_cursor += length;
    }
    mapped
}

fn rewrite_kept_track(track: &mut Json, mapped: &[(u64, u64, u64)], used: &mut BTreeSet<String>) {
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
        rebuilt.extend(keep_clip_segments(clip, mapped, used));
    }
    sort_clips(&mut rebuilt);
    set(track, "clips", Json::Array(rebuilt));
}

fn keep_clip_segments(
    clip: Json,
    mapped: &[(u64, u64, u64)],
    used: &mut BTreeSet<String>,
) -> Vec<Json> {
    let (timeline_in, source_in, clip_out) = clip_timing(&clip);
    let mut rebuilt = Vec::new();
    let mut emitted = 0usize;
    for (old_start, old_end, new_start) in mapped {
        let inter_start = timeline_in.max(*old_start);
        let inter_end = clip_out.min(*old_end);
        if inter_end <= inter_start {
            continue;
        }
        let mut segment = clip.clone();
        if emitted > 0 {
            let base = format!("{}_p{}", clip_id(&clip), emitted + 1);
            set(&mut segment, "id", Json::string(unique_id(base, used)));
        } else {
            used.insert(clip_id(&clip));
        }
        set(
            &mut segment,
            "timeline_in_us",
            Json::from(new_start + (inter_start - *old_start)),
        );
        set(
            &mut segment,
            "source_in_us",
            Json::from(source_in + (inter_start - timeline_in)),
        );
        set(
            &mut segment,
            "source_out_us",
            Json::from(source_in + (inter_end - timeline_in)),
        );
        rebuilt.push(segment);
        emitted += 1;
    }
    rebuilt
}
