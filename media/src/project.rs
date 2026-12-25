//! Non-destructive Hutch Edit Project schema (`schema_version` 1.0.0).
//! Times are integer microseconds; sources are immutable asset references.

mod validate;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::captions::Cue;
use crate::error::EngineResult;

pub use validate::validate_project;

pub const SCHEMA_VERSION: &str = "1.0.0";
pub const MAX_CANVAS_DIM: u32 = 8192;
pub const MAX_TIMELINE_US: u64 = 24 * 3_600 * 1_000_000;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Project {
    pub schema_version: String,
    pub project_id: String,
    #[serde(default)]
    pub name: Option<String>,
    pub revision: u64,
    pub canvas: Canvas,
    pub assets: BTreeMap<String, Asset>,
    pub tracks: Vec<Track>,
    #[serde(default)]
    pub markers: Vec<Marker>,
    #[serde(default)]
    pub outputs: Vec<OutputPreset>,
    #[serde(default)]
    pub metadata: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Canvas {
    pub width: u32,
    pub height: u32,
    pub fps: String,
    #[serde(default)]
    pub color: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct AssetProvenance {
    pub synthetic_media: bool,
    pub provider: String,
    pub model: String,
    pub prompt_hash: String,
    #[serde(default)]
    pub mode: Option<String>,
    #[serde(default)]
    pub resolution: Option<String>,
    #[serde(default)]
    pub draft_job_id: Option<String>,
    #[serde(default)]
    pub seed: Option<u64>,
    #[serde(default)]
    pub generated_at: Option<String>,
    #[serde(default)]
    pub c2pa_present: Option<bool>,
    #[serde(default)]
    pub c2pa_sha256: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Asset {
    pub kind: String,
    pub path: String,
    #[serde(default)]
    pub sha256: Option<String>,
    pub duration_us: u64,
    #[serde(default)]
    pub codecs: Vec<String>,
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub height: Option<u32>,
    #[serde(default)]
    pub has_audio: Option<bool>,
    #[serde(default)]
    pub fps: Option<String>,
    #[serde(default)]
    pub vfr: Option<bool>,
    #[serde(default)]
    pub hdr: Option<bool>,
    #[serde(default)]
    pub pix_fmt: Option<String>,
    #[serde(default)]
    pub provenance: Option<AssetProvenance>,
}

impl Asset {
    pub fn has_audio(&self) -> bool {
        self.has_audio.unwrap_or(false)
    }

    /// True when the asset is HDR or not 8-bit `yuv420p`; transcode must
    /// tonemap/convert it instead of stream-copying it for social delivery.
    pub fn needs_sdr_convert(&self) -> bool {
        self.hdr == Some(true)
            || self
                .pix_fmt
                .as_deref()
                .is_some_and(|fmt| !matches!(fmt, "yuv420p" | "yuvj420p"))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Track {
    pub id: String,
    pub kind: String,
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default)]
    pub duck: bool,
    #[serde(default)]
    pub clips: Vec<Clip>,
    #[serde(default)]
    pub cues: Vec<Cue>,
    #[serde(default)]
    pub burn: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Clip {
    pub id: String,
    pub asset: String,
    pub source_in_us: u64,
    pub source_out_us: u64,
    pub timeline_in_us: u64,
    #[serde(default)]
    pub speed: Option<String>,
    #[serde(default)]
    pub reframe: Option<Reframe>,
    #[serde(default)]
    pub overlay: Option<Overlay>,
    #[serde(default)]
    pub gain_db: Option<f64>,
    #[serde(default)]
    pub loudness_target_lufs: Option<f64>,
    #[serde(default)]
    pub synthetic_media: Option<bool>,
    #[serde(default)]
    pub provenance: Option<AssetProvenance>,
}

impl Clip {
    pub fn source_duration_us(&self) -> u64 {
        self.source_out_us.saturating_sub(self.source_in_us)
    }

    pub fn timeline_out_us(&self) -> u64 {
        self.timeline_in_us
            .saturating_add(self.source_duration_us())
    }

    pub fn focus(&self) -> (f64, f64) {
        match &self.reframe {
            Some(reframe) => (
                reframe.focus_x.unwrap_or(0.5).clamp(0.0, 1.0),
                reframe.focus_y.unwrap_or(0.5).clamp(0.0, 1.0),
            ),
            None => (0.5, 0.5),
        }
    }

    pub fn zoom(&self) -> f64 {
        match &self.reframe {
            Some(reframe) => reframe
                .zoom
                .or_else(|| {
                    reframe
                        .keyframes
                        .as_ref()
                        .and_then(|frames| frames.first().map(|kf| kf.zoom))
                })
                .unwrap_or(1.0)
                .clamp(1.0, 4.0),
            None => 1.0,
        }
    }

    pub fn gain_db(&self) -> f64 {
        self.gain_db.unwrap_or(0.0)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReframeKeyframe {
    pub at_us: u64,
    #[serde(default = "default_center_focus")]
    pub focus_x: f64,
    #[serde(default = "default_center_focus")]
    pub focus_y: f64,
    #[serde(default = "default_zoom")]
    pub zoom: f64,
}

fn default_center_focus() -> f64 {
    0.5
}

fn default_zoom() -> f64 {
    1.0
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reframe {
    #[serde(default = "default_reframe_mode")]
    pub mode: String,
    #[serde(default)]
    pub focus_x: Option<f64>,
    #[serde(default)]
    pub focus_y: Option<f64>,
    #[serde(default)]
    pub zoom: Option<f64>,
    #[serde(default)]
    pub keyframes: Option<Vec<ReframeKeyframe>>,
}

impl Reframe {
    pub fn has_zoom_or_keyframes(&self) -> bool {
        self.zoom.is_some_and(|z| z > 1.001)
            || self.keyframes.as_ref().is_some_and(|kf| !kf.is_empty())
    }
}

fn default_reframe_mode() -> String {
    "center".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Overlay {
    #[serde(default)]
    pub x: Option<i64>,
    #[serde(default)]
    pub y: Option<i64>,
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub height: Option<u32>,
}

impl Overlay {
    pub fn position(&self) -> (i64, i64) {
        (self.x.unwrap_or(0), self.y.unwrap_or(0))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Marker {
    pub at_us: u64,
    pub label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OutputPreset {
    pub id: String,
    #[serde(default)]
    pub preset: Option<String>,
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub height: Option<u32>,
    #[serde(default)]
    pub codec: Option<String>,
    #[serde(default)]
    pub hw: Option<String>,
}

impl Project {
    pub fn video_tracks(&self) -> Vec<(usize, &Track)> {
        let mut index = 0;
        let mut out = Vec::new();
        for track in &self.tracks {
            if track.kind == "video" {
                out.push((index, track));
                index += 1;
            }
        }
        out
    }

    pub fn audio_tracks(&self) -> Vec<&Track> {
        self.tracks
            .iter()
            .filter(|track| track.kind == "audio")
            .collect()
    }

    pub fn subtitle_cues(&self) -> Vec<Cue> {
        let mut cues: Vec<Cue> = self
            .tracks
            .iter()
            .filter(|track| track.kind == "subtitle")
            .flat_map(|track| track.cues.iter().cloned())
            .collect();
        cues.sort_by_key(|cue| cue.start_us);
        cues
    }

    pub fn duration_us(&self) -> u64 {
        let mut duration = 0u64;
        for track in &self.tracks {
            if track.kind == "subtitle" {
                for cue in &track.cues {
                    duration = duration.max(cue.end_us);
                }
                continue;
            }
            for clip in &track.clips {
                duration = duration.max(clip.timeline_out_us());
            }
        }
        duration
    }

    pub fn has_vfr_asset(&self) -> bool {
        self.tracks
            .iter()
            .filter(|track| track.kind == "video")
            .flat_map(|track| track.clips.iter())
            .any(|clip| {
                self.assets
                    .get(&clip.asset)
                    .is_some_and(|asset| asset.vfr == Some(true))
            })
    }

    pub fn synthetic_sources(&self) -> Vec<AssetProvenance> {
        let mut out = Vec::new();
        for track in &self.tracks {
            for clip in &track.clips {
                if let Some(prov) = &clip.provenance
                    && prov.synthetic_media
                    && !out.contains(prov)
                {
                    out.push(prov.clone());
                }
                if let Some(asset) = self.assets.get(&clip.asset)
                    && let Some(prov) = &asset.provenance
                    && prov.synthetic_media
                    && !out.contains(prov)
                {
                    out.push(prov.clone());
                }
            }
        }
        out
    }

    pub fn contains_synthetic_media(&self) -> bool {
        if self
            .metadata
            .get("synthetic_media")
            .and_then(Value::as_bool)
            == Some(true)
        {
            return true;
        }
        for track in &self.tracks {
            for clip in &track.clips {
                if clip.synthetic_media == Some(true)
                    || clip.provenance.as_ref().is_some_and(|p| p.synthetic_media)
                {
                    return true;
                }
                if self
                    .assets
                    .get(&clip.asset)
                    .and_then(|a| a.provenance.as_ref())
                    .is_some_and(|p| p.synthetic_media)
                {
                    return true;
                }
            }
        }
        false
    }

    pub fn validates(&self, asset_paths: &BTreeMap<String, String>) -> EngineResult<()> {
        validate_project(self, asset_paths)
    }
}
