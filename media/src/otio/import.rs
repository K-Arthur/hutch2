//! OTIO subset import into the Hutch edit project schema.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use crate::captions::Cue;
use crate::error::{EngineResult, invalid};
use crate::probe::parse_rational;
use crate::project::{Asset, Canvas, Clip, Marker, OutputPreset, Project, SCHEMA_VERSION};

const OTIO_RATE_FALLBACK: f64 = 30.0;

pub fn import_otio(value: &Value, fallback_id: &str) -> EngineResult<Project> {
    let schema = value
        .get("OTIO_SCHEMA")
        .and_then(Value::as_str)
        .unwrap_or("");
    if !schema.starts_with("Timeline.") {
        return Err(invalid("invalid_otio", "document is not an OTIO Timeline"));
    }
    let hutch = value
        .get("metadata")
        .and_then(|meta| meta.get("hutch"))
        .cloned()
        .unwrap_or(Value::Null);
    let project_id = hutch
        .get("project_id")
        .and_then(Value::as_str)
        .map(sanitize_id)
        .filter(|id| !id.is_empty())
        .unwrap_or_else(|| sanitize_id(fallback_id));
    let canvas = parse_canvas(&hutch);
    let rate = parse_rational(&canvas.fps).unwrap_or(OTIO_RATE_FALLBACK);
    let track_items = value
        .get("tracks")
        .and_then(|tracks| tracks.get("children"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let (tracks, assets) = import_tracks(&track_items, rate)?;
    Ok(Project {
        schema_version: SCHEMA_VERSION.to_string(),
        project_id: if project_id.is_empty() {
            sanitize_id(fallback_id)
        } else {
            project_id
        },
        name: hutch
            .get("name")
            .and_then(Value::as_str)
            .map(str::to_string),
        revision: hutch
            .get("revision")
            .and_then(Value::as_u64)
            .unwrap_or(1)
            .max(1),
        canvas,
        assets,
        tracks,
        markers: import_markers(&hutch),
        outputs: import_outputs(&hutch),
        metadata: BTreeMap::new(),
    })
}

fn import_tracks(
    items: &[Value],
    rate: f64,
) -> EngineResult<(Vec<ProjectTrack>, BTreeMap<String, Asset>)> {
    let mut assets = BTreeMap::new();
    let mut used_ids = BTreeSet::new();
    let mut tracks = Vec::new();
    for (index, item) in items.iter().enumerate() {
        tracks.push(import_track(item, index, rate, &mut assets, &mut used_ids));
    }
    Ok((tracks, assets))
}

type ProjectTrack = crate::project::Track;

fn import_track(
    item: &Value,
    index: usize,
    rate: f64,
    assets: &mut BTreeMap<String, Asset>,
    used_ids: &mut BTreeSet<String>,
) -> ProjectTrack {
    let hutch = item
        .get("metadata")
        .and_then(|meta| meta.get("hutch"))
        .cloned()
        .unwrap_or(Value::Null);
    let kind = hutch
        .get("kind")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| match item.get("kind").and_then(Value::as_str) {
            Some("Audio") => "audio".to_string(),
            _ => "video".to_string(),
        });
    let id = unique_id(
        hutch
            .get("id")
            .and_then(Value::as_str)
            .map(sanitize_id)
            .unwrap_or_else(|| format!("track_{index}")),
        used_ids,
    );
    let cues = import_cues(&hutch);
    let children = item
        .get("children")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let clips = import_children(&children, index, rate, assets, used_ids, &kind);
    ProjectTrack {
        id,
        kind: kind.clone(),
        role: hutch
            .get("role")
            .and_then(Value::as_str)
            .map(str::to_string),
        duck: hutch.get("duck").and_then(Value::as_bool).unwrap_or(false),
        clips,
        cues,
        burn: hutch.get("burn").and_then(Value::as_bool),
    }
}

fn import_cues(hutch: &Value) -> Vec<Cue> {
    serde_json::from_value::<Vec<Cue>>(
        hutch
            .get("cues")
            .cloned()
            .unwrap_or(Value::Array(Vec::new())),
    )
    .unwrap_or_default()
}

fn import_children(
    children: &[Value],
    track_index: usize,
    rate: f64,
    assets: &mut BTreeMap<String, Asset>,
    used_ids: &mut BTreeSet<String>,
    kind: &str,
) -> Vec<Clip> {
    let mut clips = Vec::new();
    let mut cursor = 0u64;
    for (child_index, child) in children.iter().enumerate() {
        let schema = child
            .get("OTIO_SCHEMA")
            .and_then(Value::as_str)
            .unwrap_or("");
        if schema.starts_with("Gap.") {
            cursor += range_duration_us(child.get("source_range"), rate);
            continue;
        }
        if !schema.starts_with("Clip.") {
            continue;
        }
        if let Some(clip) = import_clip(
            child,
            track_index,
            child_index,
            rate,
            assets,
            used_ids,
            kind,
            cursor,
        ) {
            cursor = clip.timeline_out_us();
            clips.push(clip);
        }
    }
    clips
}

#[allow(clippy::too_many_arguments)]
fn import_clip(
    child: &Value,
    track_index: usize,
    child_index: usize,
    rate: f64,
    assets: &mut BTreeMap<String, Asset>,
    used_ids: &mut BTreeSet<String>,
    kind: &str,
    cursor: u64,
) -> Option<Clip> {
    let clip_hutch = child
        .get("metadata")
        .and_then(|meta| meta.get("hutch"))
        .cloned()
        .unwrap_or(Value::Null);
    if let Ok(mut clip) = serde_json::from_value::<Clip>(clip_hutch) {
        if clip.timeline_in_us == 0 && cursor > 0 {
            clip.timeline_in_us = cursor;
        }
        ensure_asset(&clip.asset, child, assets, kind == "audio");
        return Some(clip);
    }
    let media = child.get("media_reference").cloned().unwrap_or(Value::Null);
    let target = media
        .get("target_url")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let asset_id = format!("asset_{track_index}_{child_index}");
    let available = range_duration_us(media.get("available_range"), rate);
    let source_range = child.get("source_range");
    let source_start = range_start_us(source_range, rate);
    let duration = range_duration_us(source_range, rate).max(1);
    let asset = asset_from_media(&target, available.max(source_start + duration));
    assets.insert(asset_id.clone(), asset);
    Some(Clip {
        id: unique_id(
            child
                .get("name")
                .and_then(Value::as_str)
                .map(sanitize_id)
                .unwrap_or_else(|| format!("clip_{track_index}_{child_index}")),
            used_ids,
        ),
        asset: asset_id,
        source_in_us: source_start,
        source_out_us: source_start + duration,
        timeline_in_us: cursor,
        speed: None,
        reframe: None,
        overlay: None,
        gain_db: None,
        loudness_target_lufs: None,
        synthetic_media: None,
        provenance: None,
    })
}

fn import_markers(hutch: &Value) -> Vec<Marker> {
    let Some(items) = hutch.get("markers").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut markers = Vec::new();
    for (index, item) in items.iter().enumerate() {
        let raw = item.get("name").and_then(Value::as_str).unwrap_or("marker");
        let label: String = raw.chars().take(120).collect();
        let at_us = item
            .get("metadata")
            .and_then(|meta| meta.get("hutch"))
            .and_then(|meta| meta.get("at_us"))
            .and_then(Value::as_u64)
            .unwrap_or(index as u64 * 1_000_000);
        markers.push(Marker {
            at_us,
            label: if label.trim().is_empty() {
                "marker".to_string()
            } else {
                label
            },
        });
    }
    markers
}

fn import_outputs(hutch: &Value) -> Vec<OutputPreset> {
    let Some(items) = hutch.get("outputs").and_then(Value::as_array) else {
        return Vec::new();
    };
    items
        .iter()
        .take(16)
        .filter_map(|item| serde_json::from_value::<OutputPreset>(item.clone()).ok())
        .collect()
}

fn parse_canvas(hutch: &Value) -> Canvas {
    if let Ok(canvas) =
        serde_json::from_value::<Canvas>(hutch.get("canvas").cloned().unwrap_or(Value::Null))
    {
        return canvas;
    }
    Canvas {
        width: 1920,
        height: 1080,
        fps: "30/1".to_string(),
        color: None,
    }
}

fn ensure_asset(id: &str, clip: &Value, assets: &mut BTreeMap<String, Asset>, audio: bool) {
    if assets.contains_key(id) {
        return;
    }
    let media = clip.get("media_reference").cloned().unwrap_or(Value::Null);
    if let Ok(asset) = serde_json::from_value::<Asset>(
        media
            .get("metadata")
            .and_then(|meta| meta.get("hutch"))
            .cloned()
            .unwrap_or(Value::Null),
    ) {
        assets.insert(id.to_string(), asset);
        return;
    }
    let target = media
        .get("target_url")
        .and_then(Value::as_str)
        .unwrap_or("");
    let mut asset = asset_from_media(target, 1_000_000);
    asset.kind = if audio {
        "audio".to_string()
    } else {
        "video".to_string()
    };
    asset.has_audio = Some(audio);
    assets.insert(id.to_string(), asset);
}

fn asset_from_media(target: &str, duration_us: u64) -> Asset {
    Asset {
        kind: "video".to_string(),
        path: target.trim_start_matches("./").to_string(),
        sha256: None,
        duration_us: duration_us.max(1),
        codecs: Vec::new(),
        width: Some(1920),
        height: Some(1080),
        has_audio: Some(true),
        fps: None,
        vfr: None,
        hdr: None,
        pix_fmt: None,
        provenance: None,
    }
}

fn range_start_us(range: Option<&Value>, rate: f64) -> u64 {
    range
        .and_then(|range| range.get("start_time"))
        .and_then(|time| time_value_us(time, rate))
        .unwrap_or(0)
}

fn range_duration_us(range: Option<&Value>, rate: f64) -> u64 {
    range
        .and_then(|range| range.get("duration"))
        .and_then(|time| time_value_us(time, rate))
        .unwrap_or(0)
}

fn time_value_us(time: &Value, fallback_rate: f64) -> Option<u64> {
    let value = time.get("value").and_then(Value::as_f64)?;
    let rate = time
        .get("rate")
        .and_then(Value::as_f64)
        .filter(|rate| *rate > 0.0)
        .unwrap_or(fallback_rate);
    if !value.is_finite() || value < 0.0 || rate <= 0.0 {
        return None;
    }
    Some(((value / rate) * 1_000_000.0).round() as u64)
}

fn sanitize_id(value: &str) -> String {
    value
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
                ch
            } else {
                '_'
            }
        })
        .take(64)
        .collect()
}

fn unique_id(candidate: String, used: &mut BTreeSet<String>) -> String {
    let base = if candidate.is_empty() {
        "item".to_string()
    } else {
        candidate
    };
    if used.insert(base.clone()) {
        return base;
    }
    for suffix in 1..=9999 {
        let next = format!("{base}_{suffix}");
        if used.insert(next.clone()) {
            return next;
        }
    }
    base
}
