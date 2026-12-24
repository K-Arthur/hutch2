//! Hardware encoder detection and deterministic software fallback choices.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::{EngineError, EngineResult, invalid};
use crate::pin::Capabilities;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EncoderChoice {
    pub name: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub vaapi: bool,
}

impl EncoderChoice {
    pub fn is_hardware(&self) -> bool {
        self.kind == "hardware"
    }
}

pub fn hardware_candidates(cap: &Capabilities) -> Vec<&'static str> {
    let has_encoder = |name: &str| cap.encoders.iter().any(|item| item == name);
    let mut out = Vec::new();
    if has_encoder("h264_nvenc") && cap.hwaccels.iter().any(|item| item == "cuda") {
        out.push("nvenc");
    }
    if has_encoder("h264_qsv") && cap.hwaccels.iter().any(|item| item == "qsv") {
        out.push("qsv");
    }
    if has_encoder("h264_videotoolbox") {
        out.push("videotoolbox");
    }
    if has_encoder("h264_vaapi") && vaapi_device_available() {
        out.push("vaapi");
    }
    out
}

fn vaapi_device_available() -> bool {
    if let Some(path) = std::env::var_os("HUTCH_MEDIA_VAAPI_DEVICE") {
        return Path::new(&path).exists();
    }
    Path::new("/dev/dri/renderD128").exists()
}

pub fn cpu_candidates(cap: &Capabilities) -> Vec<&'static str> {
    let mut out = Vec::new();
    for candidate in ["libx264", "libopenh264", "mpeg4"] {
        if cap.encoders.iter().any(|item| item == candidate) {
            out.push(candidate);
        }
    }
    out
}

pub fn choose_encoder(
    cap: &Capabilities,
    mode: &str,
    render_kind: &str,
) -> EngineResult<EncoderChoice> {
    let mode = mode.trim();
    let requested = match mode {
        "auto" => None,
        "none" | "cpu" => Some("cpu"),
        "nvenc" | "qsv" | "vaapi" | "videotoolbox" => Some(mode),
        other => {
            return Err(invalid(
                "invalid_render_options",
                format!("unsupported hw mode {other}"),
            ));
        }
    };
    let selected = match requested {
        None => hardware_candidates(cap)
            .first()
            .map(|name| (*name).to_string())
            .or_else(|| Some("cpu".to_string())),
        Some("cpu") => Some("cpu".to_string()),
        Some(name) => {
            if !hardware_candidates(cap).contains(&name) {
                return Err(invalid(
                    "encoder_unavailable",
                    format!("hardware encoder {name} is not available on this build"),
                ));
            }
            Some(name.to_string())
        }
    };
    let Some(selected) = selected else {
        return Err(invalid("encoder_unavailable", "no encoder selected"));
    };
    if selected == "cpu" {
        return cpu_choice(cap, render_kind);
    }
    let encoder = match selected.as_str() {
        "nvenc" => "h264_nvenc",
        "qsv" => "h264_qsv",
        "vaapi" => "h264_vaapi",
        "videotoolbox" => "h264_videotoolbox",
        _ => unreachable!(),
    };
    Ok(EncoderChoice {
        name: encoder.to_string(),
        kind: "hardware".to_string(),
        vaapi: selected == "vaapi",
    })
}

fn cpu_choice(cap: &Capabilities, _render_kind: &str) -> EngineResult<EncoderChoice> {
    let Some(name) = cpu_candidates(cap).into_iter().next() else {
        return Err(EngineError::new(
            "encoder_unavailable",
            "no usable CPU H.264/MPEG-4 encoder was reported by FFmpeg",
        ));
    };
    Ok(EncoderChoice {
        name: name.to_string(),
        kind: "software".to_string(),
        vaapi: false,
    })
}

pub fn require_audio_encoder(cap: &Capabilities) -> EngineResult<()> {
    if cap.encoders.iter().any(|item| item == "aac") {
        Ok(())
    } else {
        Err(EngineError::new(
            "encoder_unavailable",
            "FFmpeg build has no AAC encoder",
        ))
    }
}

pub fn video_encoder_args(choice: &EncoderChoice, render_kind: &str) -> Vec<String> {
    let preview = render_kind != "final";
    let mut args = vec!["-c:v".to_string(), choice.name.clone()];
    match choice.name.as_str() {
        "h264_nvenc" => push_pairs(
            &mut args,
            &[
                ("preset", preset(preview, "p1", "p4")),
                ("cq", quality(preview, "34", "23")),
                ("b:v", "0".to_string()),
            ],
        ),
        "h264_qsv" => push_pairs(
            &mut args,
            &[
                ("preset", preset(preview, "veryfast", "medium")),
                ("global_quality", quality(preview, "34", "23")),
            ],
        ),
        "h264_vaapi" => push_pairs(&mut args, &[("qp", quality(preview, "34", "23"))]),
        "h264_videotoolbox" => push_pairs(&mut args, &[("b:v", preset(preview, "2M", "5M"))]),
        "libx264" => push_pairs(
            &mut args,
            &[
                ("preset", preset(preview, "ultrafast", "veryfast")),
                ("crf", quality(preview, "34", "23")),
            ],
        ),
        "libopenh264" => push_pairs(&mut args, &[("b:v", preset(preview, "800k", "3M"))]),
        "mpeg4" => push_pairs(&mut args, &[("q:v", quality(preview, "9", "5"))]),
        _ => {}
    }
    if !choice.vaapi {
        push_pairs(&mut args, &[("pix_fmt", "yuv420p".to_string())]);
    }
    args
}

fn preset(preview: bool, preview_value: &str, final_value: &str) -> String {
    if preview {
        preview_value.to_string()
    } else {
        final_value.to_string()
    }
}

fn quality(preview: bool, preview_value: &str, final_value: &str) -> String {
    preset(preview, preview_value, final_value)
}

fn push_pairs(args: &mut Vec<String>, pairs: &[(&str, String)]) {
    for (flag, value) in pairs {
        args.push(format!("-{flag}"));
        args.push(value.clone());
    }
}

pub fn audio_encoder_args(render_kind: &str) -> Vec<String> {
    let bitrate = if render_kind == "final" {
        "128k"
    } else {
        "96k"
    };
    vec![
        "-c:a".to_string(),
        "aac".to_string(),
        "-b:a".to_string(),
        bitrate.to_string(),
        "-ar".to_string(),
        "48000".to_string(),
        "-ac".to_string(),
        "2".to_string(),
    ]
}

pub fn summarize_capabilities(cap: &Capabilities) -> serde_json::Value {
    serde_json::json!({
        "ffmpeg": cap.ffmpeg,
        "ffprobe": cap.ffprobe,
        "pin": cap.pin,
        "encoders": cap.encoders,
        "hwaccels": cap.hwaccels,
        "hardware_candidates": hardware_candidates(cap),
        "cpu_candidates": cpu_candidates(cap),
        "audio_encoder": cap.encoders.iter().any(|item| item == "aac"),
        "child_priority": {
            "nice": crate::proc::child_niceness(),
            "applied": crate::proc::child_niceness_applied(),
        },
    })
}
