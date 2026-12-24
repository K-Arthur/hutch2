//! Compile a non-destructive edit project into exact FFmpeg argv plans.

mod captions;
mod filter;
mod stream_copy;
mod transcode;
mod validate;

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::captions::CaptionStyle;
use crate::encode::EncoderChoice;
use crate::error::{EngineResult, invalid};
use crate::pin::Capabilities;
use crate::project::{Clip, Project};
use crate::verify::Expect;

use self::captions::CaptionPlan;

const PROXY_WIDTH: u32 = 640;
const PREVIEW_WIDTH: u32 = 960;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RenderSpec {
    pub job_id: String,
    pub project: Project,
    pub asset_paths: BTreeMap<String, String>,
    pub output_path: String,
    pub temp_dir: String,
    #[serde(default = "default_kind")]
    pub kind: String,
    #[serde(default)]
    pub options: RenderOptions,
}

fn default_kind() -> String {
    "final".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RenderOptions {
    #[serde(default = "default_hw")]
    pub hw: String,
    #[serde(default = "default_stream_copy")]
    pub stream_copy: String,
    #[serde(default)]
    pub captions: Option<String>,
    #[serde(default)]
    pub caption_style: Option<CaptionStyle>,
    #[serde(default)]
    pub loudnorm_lufs: Option<f64>,
    #[serde(default)]
    pub timeout_ms: Option<u64>,
    #[serde(default)]
    pub no_progress_timeout_ms: Option<u64>,
    #[serde(default)]
    pub preview_max_width: Option<u32>,
    #[serde(default)]
    pub verify: Option<bool>,
}

fn default_hw() -> String {
    "auto".to_string()
}

fn default_stream_copy() -> String {
    "auto".to_string()
}

impl Default for RenderOptions {
    fn default() -> Self {
        Self {
            hw: default_hw(),
            stream_copy: default_stream_copy(),
            captions: None,
            caption_style: None,
            loudnorm_lufs: None,
            timeout_ms: None,
            no_progress_timeout_ms: None,
            preview_max_width: None,
            verify: None,
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct CompileControls {
    pub force_cpu: bool,
    pub force_transcode: bool,
}

#[derive(Debug, Clone)]
pub struct RenderPlan {
    pub args: Vec<String>,
    pub mode: String,
    pub encoder: EncoderChoice,
    pub output_width: u32,
    pub output_height: u32,
    pub total_us: u64,
    pub expect: Expect,
    pub writes: Vec<(std::path::PathBuf, String)>,
    pub artifacts: Vec<(String, String)>,
    pub burn_captions: bool,
    pub captions_mode: String,
    pub loudnorm_lufs: Option<f64>,
    pub summary: serde_json::Value,
}

pub(super) struct PlanInputs<'a> {
    pub(super) spec: &'a RenderSpec,
    pub(super) ffprobe: &'a Path,
    pub(super) cap: &'a Capabilities,
    pub(super) controls: CompileControls,
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) total_us: u64,
    pub(super) captions: CaptionPlan,
    pub(super) loudnorm_lufs: Option<f64>,
}

pub fn build_plan(
    spec: &RenderSpec,
    ffprobe: &Path,
    cap: &Capabilities,
    controls: CompileControls,
) -> EngineResult<RenderPlan> {
    validate::validate_spec(spec)?;
    let total_us = media_duration_us(&spec.project)?;
    let (width, height) = output_dimensions(spec)?;
    let loudnorm_lufs = resolve_loudnorm(spec)?;
    let captions = captions::plan_captions(spec, width, height)?;
    let inputs = PlanInputs {
        spec,
        ffprobe,
        cap,
        controls,
        width,
        height,
        total_us,
        captions,
        loudnorm_lufs,
    };
    if let Some(plan) = stream_copy::try_stream_copy(&inputs)? {
        return Ok(plan);
    }
    transcode::build_transcode_plan(&inputs)
}

fn media_duration_us(project: &Project) -> EngineResult<u64> {
    let Some((_, base)) = project.video_tracks().into_iter().next() else {
        return Err(invalid("empty_timeline", "project has no video track"));
    };
    let end = base
        .clips
        .iter()
        .map(Clip::timeline_out_us)
        .max()
        .unwrap_or(0);
    if end == 0 {
        return Err(invalid("empty_timeline", "base video track has no clips"));
    }
    Ok(end)
}

fn output_dimensions(spec: &RenderSpec) -> EngineResult<(u32, u32)> {
    let canvas = &spec.project.canvas;
    if spec.kind == "final" {
        return Ok((canvas.width, canvas.height));
    }
    let default_width = if spec.kind == "proxy" {
        PROXY_WIDTH
    } else {
        PREVIEW_WIDTH
    };
    let max_width = spec
        .options
        .preview_max_width
        .unwrap_or(default_width)
        .min(canvas.width);
    let width = even_floor(max_width.max(2));
    let height =
        (((canvas.height as f64) * (width as f64) / (canvas.width as f64)).round() as u32).max(2);
    Ok((width, even_up(height)))
}

fn even_floor(value: u32) -> u32 {
    value - (value % 2)
}

fn even_up(value: u32) -> u32 {
    if value.is_multiple_of(2) {
        value
    } else {
        value + 1
    }
}

fn resolve_loudnorm(spec: &RenderSpec) -> EngineResult<Option<f64>> {
    if let Some(target) = spec.options.loudnorm_lufs {
        return Ok(Some(target));
    }
    let mut target = None;
    for track in &spec.project.tracks {
        if track.kind != "audio" {
            continue;
        }
        for clip in &track.clips {
            if let Some(value) = clip.loudness_target_lufs {
                if !value.is_finite() || !(-60.0..=-5.0).contains(&value) {
                    return Err(invalid(
                        "invalid_project",
                        "clip loudness target must be between -60 and -5 LUFS",
                    ));
                }
                target.get_or_insert(value);
            }
        }
    }
    Ok(target)
}

pub(super) fn global_args() -> Vec<String> {
    [
        "-hide_banner",
        "-nostdin",
        "-y",
        "-loglevel",
        "error",
        "-nostats",
        "-progress",
        "pipe:1",
    ]
    .iter()
    .map(|item| (*item).to_string())
    .collect()
}
