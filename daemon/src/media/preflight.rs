//! Fast, cached `video_tool_preflight` check verifying FFmpeg, HW encoder,
//! Whisper/STT, and optional Remotion/sync tools with graceful fallbacks.

use std::path::Path;
use std::time::{Duration, Instant};

use crate::json::Json;
use crate::media::{MediaService, RouteError};

const PREFLIGHT_TTL: Duration = Duration::from_secs(60);

impl MediaService {
    pub fn video_tool_preflight(&self, refresh: bool) -> Result<Json, RouteError> {
        if !refresh {
            let guard = crate::media::lock(&self.preflight_cache);
            if let Some((saved_at, cached)) = guard.as_ref()
                && saved_at.elapsed() < PREFLIGHT_TTL
            {
                let mut hit = cached.clone();
                crate::media::util::set(&mut hit, "cached", Json::from(true));
                return Ok(hit);
            }
        }
        let started = Instant::now();
        let config = self.config()?;
        let cap_result = self.capabilities();
        let (ffmpeg_json, hw_json, mut warnings, mut fallbacks) = match &cap_result {
            Ok(cap) => build_ffmpeg_status(cap),
            Err((_, code, message)) => (
                Json::object(vec![
                    ("available", Json::from(false)),
                    ("code", Json::string(code)),
                    ("message", Json::string(message)),
                ]),
                Json::object(vec![
                    ("available", Json::from(false)),
                    ("selected", Json::string("none")),
                    ("fallback", Json::string("none")),
                ]),
                vec![Json::string(format!("ffmpeg unavailable: {message}"))],
                vec![Json::string("install pinned FFmpeg n9.1")],
            ),
        };
        let stt_json = check_stt(config, &mut warnings, &mut fallbacks);
        let optional_json = check_optional_tools();
        let ok = cap_result.is_ok();
        let result = Json::object(vec![
            ("ok", Json::from(ok)),
            ("cached", Json::from(false)),
            ("checked_at", Json::string(crate::time::now_rfc3339())),
            (
                "elapsed_ms",
                Json::from(started.elapsed().as_millis() as u64),
            ),
            ("ffmpeg", ffmpeg_json),
            ("hw_encoder", hw_json),
            ("stt", stt_json),
            ("optional_tools", optional_json),
            ("warnings", Json::Array(warnings)),
            ("fallbacks", Json::Array(fallbacks)),
        ]);
        *crate::media::lock(&self.preflight_cache) = Some((Instant::now(), result.clone()));
        Ok(result)
    }
}

fn build_ffmpeg_status(cap: &Json) -> (Json, Json, Vec<Json>, Vec<Json>) {
    let mut warnings = Vec::new();
    let mut fallbacks = Vec::new();
    let hw_candidates = cap
        .get("hardware_candidates")
        .cloned()
        .unwrap_or(Json::Array(Vec::new()));
    let cpu_candidates = cap
        .get("cpu_candidates")
        .cloned()
        .unwrap_or(Json::Array(Vec::new()));
    let hw_list = hw_candidates.as_array().unwrap_or(&[]);
    let cpu_list = cpu_candidates.as_array().unwrap_or(&[]);
    let hw_available = !hw_list.is_empty();
    let selected_hw = hw_list
        .first()
        .and_then(Json::as_str)
        .unwrap_or("cpu")
        .to_string();
    let cpu_fallback = cpu_list
        .first()
        .and_then(Json::as_str)
        .unwrap_or("none")
        .to_string();
    if !hw_available {
        warnings.push(Json::string("no hardware encoder detected; using CPU"));
        fallbacks.push(Json::string(format!("hw_encoder -> {cpu_fallback}")));
    }
    let ffmpeg = Json::object(vec![
        ("available", Json::from(true)),
        ("pin", cap.get("pin").cloned().unwrap_or(Json::Null)),
        (
            "version",
            cap.get("ffmpeg")
                .and_then(|f| f.get("version"))
                .cloned()
                .unwrap_or(Json::Null),
        ),
    ]);
    let hw = Json::object(vec![
        ("available", Json::from(hw_available)),
        ("selected", Json::string(selected_hw)),
        ("hardware_candidates", hw_candidates),
        ("cpu_fallback", Json::string(cpu_fallback)),
    ]);
    (ffmpeg, hw, warnings, fallbacks)
}

fn check_stt(
    config: &crate::media::config::MediaConfig,
    warnings: &mut Vec<Json>,
    fallbacks: &mut Vec<Json>,
) -> Json {
    let bin_ok = config
        .whisper_bin
        .as_deref()
        .is_some_and(|p| Path::new(p).is_file());
    let model_ok = config
        .whisper_model
        .as_deref()
        .is_some_and(|p| Path::new(p).is_file());
    let available = bin_ok && model_ok;
    if !available {
        warnings.push(Json::string(
            "whisper.cpp binary/model not configured; using caller-supplied word timestamps",
        ));
        fallbacks.push(Json::string("whisper_stt -> caller_supplied_words"));
    }
    Json::object(vec![
        ("engine", Json::string("whisper.cpp")),
        ("available", Json::from(available)),
        ("bin_configured", Json::from(bin_ok)),
        ("model_configured", Json::from(model_ok)),
        ("fallback", Json::string("caller_supplied_words")),
    ])
}

fn check_optional_tools() -> Json {
    let remotion_found = find_on_path("remotion").is_some();
    let c2patool_found = find_on_path("c2patool").is_some();
    Json::object(vec![
        (
            "remotion",
            Json::object(vec![
                ("present", Json::from(remotion_found)),
                ("policy", Json::string("not_used_by_policy")),
                ("fallback", Json::string("ffmpeg_libass")),
            ]),
        ),
        (
            "c2patool",
            Json::object(vec![
                ("present", Json::from(c2patool_found)),
                ("fallback", Json::string("json_provenance_metadata")),
            ]),
        ),
        (
            "audio_sync",
            Json::object(vec![
                ("available", Json::from(true)),
                ("engine", Json::string("builtin_rust_ncc")),
            ]),
        ),
        (
            "vfr_normalizer",
            Json::object(vec![
                ("available", Json::from(true)),
                ("engine", Json::string("builtin_ffmpeg_cfr")),
            ]),
        ),
        (
            "nle_exporters",
            Json::Array(
                ["otio", "fcpxml", "xmeml"]
                    .into_iter()
                    .map(Json::string)
                    .collect(),
            ),
        ),
    ])
}

fn find_on_path(binary: &str) -> Option<std::path::PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(binary);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}
