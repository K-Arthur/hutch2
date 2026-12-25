//! Transcode filtergraph, encoder and verification planning.

use crate::encode::{self, EncoderChoice};
use crate::error::EngineResult;
use crate::verify::Expect;

use super::filter::{self, GraphPlan, GraphRequest};
use super::{PlanInputs, RenderPlan, global_args};

const TRANSCODE_TOLERANCE_US: u64 = 150_000;

pub(super) fn build_transcode_plan(inputs: &PlanInputs<'_>) -> EngineResult<RenderPlan> {
    let encoder = choose_encoder(inputs)?;
    let graph = build_filter_graph(inputs, &encoder)?;
    let args = transcode_args(inputs, &encoder, &graph);
    let expect = transcode_expect(inputs);
    Ok(RenderPlan {
        args,
        mode: "transcode".to_string(),
        encoder: encoder.clone(),
        output_width: inputs.width,
        output_height: inputs.height,
        total_us: inputs.total_us,
        expect,
        writes: inputs.captions.writes.clone(),
        artifacts: inputs.captions.artifacts.clone(),
        burn_captions: inputs.captions.burn,
        captions_mode: inputs.captions.mode.clone(),
        loudnorm_lufs: inputs.loudnorm_lufs,
        summary: transcode_summary(inputs, &encoder),
    })
}

fn choose_encoder(inputs: &PlanInputs<'_>) -> EngineResult<EncoderChoice> {
    encode::require_audio_encoder(inputs.cap)?;
    let hw_mode = if inputs.controls.force_cpu {
        "cpu"
    } else {
        inputs.spec.options.hw.as_str()
    };
    encode::choose_encoder(inputs.cap, hw_mode, &inputs.spec.kind)
}

fn build_filter_graph(inputs: &PlanInputs<'_>, encoder: &EncoderChoice) -> EngineResult<GraphPlan> {
    let request = GraphRequest {
        project: &inputs.spec.project,
        asset_paths: &inputs.spec.asset_paths,
        width: inputs.width,
        height: inputs.height,
        total_us: inputs.total_us,
        loudnorm_lufs: inputs.loudnorm_lufs,
        burn_captions: inputs.captions.burn,
        vaapi: encoder.vaapi,
    };
    filter::build_graph(&request)
}

fn transcode_args(
    inputs: &PlanInputs<'_>,
    encoder: &EncoderChoice,
    graph: &GraphPlan,
) -> Vec<String> {
    let mut args = global_args();
    if encoder.vaapi {
        args.push("-vaapi_device".to_string());
        args.push(vaapi_device());
    }
    for input in &graph.inputs {
        args.extend(input.clone());
    }
    args.extend([
        "-filter_complex".to_string(),
        graph.filter_complex.clone(),
        "-map".to_string(),
        format!("[{}]", graph.video_label),
        "-map".to_string(),
        format!("[{}]", graph.audio_label),
    ]);
    args.extend(encode::video_encoder_args(encoder, &inputs.spec.kind));
    if inputs.spec.project.has_vfr_asset() {
        args.extend(["-fps_mode".to_string(), "cfr".to_string()]);
    }
    args.extend(encode::audio_encoder_args(&inputs.spec.kind));
    args.extend([
        "-map_metadata".to_string(),
        "-1".to_string(),
        "-movflags".to_string(),
        "+faststart".to_string(),
        inputs.spec.output_path.clone(),
    ]);
    args
}

fn transcode_expect(inputs: &PlanInputs<'_>) -> Expect {
    Expect {
        width: Some(inputs.width),
        height: Some(inputs.height),
        require_video: true,
        require_audio: true,
        duration_us: Some(inputs.total_us),
        duration_tolerance_us: TRANSCODE_TOLERANCE_US,
        loudness_lufs: inputs.loudnorm_lufs,
        loudness_tolerance_lu: 3.0,
        grabs_us: if inputs.spec.options.verify == Some(false) {
            Vec::new()
        } else {
            vec![0, inputs.total_us / 2]
        },
        min_size_bytes: 64,
    }
}

fn transcode_summary(inputs: &PlanInputs<'_>, encoder: &EncoderChoice) -> serde_json::Value {
    serde_json::json!({
        "project_id": inputs.spec.project.project_id,
        "revision": inputs.spec.project.revision,
        "kind": inputs.spec.kind,
        "mode": "transcode",
        "encoder": encoder.name,
        "encoder_type": encoder.kind,
        "width": inputs.width,
        "height": inputs.height,
        "total_us": inputs.total_us,
        "captions": inputs.captions.mode,
        "loudnorm_lufs": inputs.loudnorm_lufs,
    })
}

fn vaapi_device() -> String {
    std::env::var("HUTCH_MEDIA_VAAPI_DEVICE")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| "/dev/dri/renderD128".to_string())
}
