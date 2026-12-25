//! Keyframe-aware lossless stream-copy trim planning.

use std::path::Path;

use crate::encode::EncoderChoice;
use crate::error::EngineResult;
use crate::probe::{self, aligned_to_keyframe};
use crate::project::{Asset, Clip};
use crate::verify::Expect;

use super::{PlanInputs, RenderPlan, global_args};

const KEYFRAME_TOLERANCE_US: u64 = 2_000;
const STREAM_COPY_TOLERANCE_US: u64 = 250_000;

struct CopyTarget {
    clip: Clip,
    asset: Asset,
    source: String,
}

pub(super) fn try_stream_copy(inputs: &PlanInputs<'_>) -> EngineResult<Option<RenderPlan>> {
    let Some(target) = eligible(inputs) else {
        return Ok(None);
    };
    let aligned = start_aligned(inputs, &target);
    if inputs.spec.options.stream_copy != "always" && !aligned {
        return Ok(None);
    }
    Ok(Some(build_copy_plan(inputs, &target)))
}

fn eligible(inputs: &PlanInputs<'_>) -> Option<CopyTarget> {
    let project = &inputs.spec.project;
    if inputs.controls.force_transcode
        || inputs.spec.kind != "final"
        || inputs.spec.options.stream_copy == "never"
        || inputs.captions.burn
        || !inputs.captions.artifacts.is_empty()
        || inputs.loudnorm_lufs.is_some()
    {
        return None;
    }
    let video_tracks = project.video_tracks();
    if video_tracks.len() != 1
        || !project
            .audio_tracks()
            .iter()
            .all(|track| track.clips.is_empty())
    {
        return None;
    }
    let base = video_tracks[0].1;
    if base.clips.len() != 1 {
        return None;
    }
    let clip = base.clips[0].clone();
    let asset = project.assets.get(&clip.asset).cloned()?;
    if asset.kind != "video"
        || !asset.has_audio()
        || asset.vfr == Some(true)
        || asset.needs_sdr_convert()
        || asset.width != Some(inputs.width)
        || asset.height != Some(inputs.height)
        || clip.gain_db().abs() > 0.001
        || clip.loudness_target_lufs.is_some()
        || clip.overlay.is_some()
        || clip
            .reframe
            .as_ref()
            .is_some_and(|r| r.has_zoom_or_keyframes())
    {
        return None;
    }
    let source = inputs.spec.asset_paths.get(&clip.asset)?.clone();
    Some(CopyTarget {
        clip,
        asset,
        source,
    })
}

fn start_aligned(inputs: &PlanInputs<'_>, target: &CopyTarget) -> bool {
    if target.clip.source_in_us == 0 {
        return true;
    }
    let keys = probe::keyframes(
        inputs.ffprobe,
        Path::new(&target.source),
        std::time::Duration::from_secs(15),
    )
    .unwrap_or_default();
    aligned_to_keyframe(&keys, target.clip.source_in_us, KEYFRAME_TOLERANCE_US)
}

fn build_copy_plan(inputs: &PlanInputs<'_>, target: &CopyTarget) -> RenderPlan {
    let duration_us = target.clip.source_duration_us();
    let args = copy_args(inputs, target, duration_us);
    let expect = Expect {
        width: Some(inputs.width),
        height: Some(inputs.height),
        require_video: true,
        require_audio: true,
        duration_us: Some(duration_us),
        duration_tolerance_us: STREAM_COPY_TOLERANCE_US,
        loudness_lufs: None,
        loudness_tolerance_lu: 3.0,
        grabs_us: vec![0, duration_us / 2],
        min_size_bytes: 64,
    };
    let summary = serde_json::json!({
        "project_id": inputs.spec.project.project_id,
        "revision": inputs.spec.project.revision,
        "kind": inputs.spec.kind,
        "mode": "stream_copy",
        "clip_id": target.clip.id,
        "total_us": duration_us,
        "asset_width": target.asset.width,
        "asset_height": target.asset.height,
    });
    RenderPlan {
        args,
        mode: "stream_copy".to_string(),
        encoder: EncoderChoice {
            name: "copy".to_string(),
            kind: "stream_copy".to_string(),
            vaapi: false,
        },
        output_width: inputs.width,
        output_height: inputs.height,
        total_us: duration_us,
        expect,
        writes: Vec::new(),
        artifacts: Vec::new(),
        burn_captions: false,
        captions_mode: inputs.captions.mode.clone(),
        loudnorm_lufs: None,
        summary,
    }
}

fn copy_args(inputs: &PlanInputs<'_>, target: &CopyTarget, duration_us: u64) -> Vec<String> {
    let mut args = global_args();
    args.extend([
        "-ss".to_string(),
        format!("{:.6}", target.clip.source_in_us as f64 / 1_000_000.0),
        "-protocol_whitelist".to_string(),
        "file".to_string(),
        "-i".to_string(),
        target.source.clone(),
        "-t".to_string(),
        format!("{:.6}", duration_us as f64 / 1_000_000.0),
        "-map".to_string(),
        "0:v:0".to_string(),
        "-map".to_string(),
        "0:a:0?".to_string(),
        "-c".to_string(),
        "copy".to_string(),
        "-map_metadata".to_string(),
        "-1".to_string(),
        "-avoid_negative_ts".to_string(),
        "make_zero".to_string(),
        "-movflags".to_string(),
        "+faststart".to_string(),
        inputs.spec.output_path.clone(),
    ]);
    args
}
