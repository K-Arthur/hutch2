//! MiniMax speech and music helpers.

use crate::json::Json;

use super::AdapterContext;
use super::http::{decode_hex, json_request};
use super::{ProviderOutput, SubmitOutcome};
use crate::media::generation::error::GenError;
use crate::media::generation::types::GenerationRequest;

fn base<'a>(ctx: &'a AdapterContext<'_>) -> &'a str {
    super::minimax::base(ctx)
}

fn headers(ctx: &AdapterContext<'_>) -> Vec<(String, String)> {
    super::minimax::headers(ctx)
}

fn audio_output(reply: &Json) -> Result<ProviderOutput, GenError> {
    let data = reply.get("data").unwrap_or(reply);
    let audio = data.get("audio").and_then(Json::as_str).ok_or_else(|| {
        GenError::new(
            502,
            "generation_missing_output",
            "MiniMax returned no audio",
        )
    })?;
    if audio.starts_with("http://") || audio.starts_with("https://") {
        return Ok(ProviderOutput {
            download_url: Some(audio.to_string()),
            mime_hint: Some("audio/mpeg".to_string()),
            usage: reply.get("extra_info").cloned().unwrap_or(Json::Null),
            ..ProviderOutput::default()
        });
    }
    let bytes = decode_hex(audio)?;
    Ok(ProviderOutput {
        inline_bytes: Some(bytes),
        mime_hint: Some("audio/mpeg".to_string()),
        usage: reply.get("extra_info").cloned().unwrap_or(Json::Null),
        ..ProviderOutput::default()
    })
}

pub(super) fn speech(
    request: &GenerationRequest,
    ctx: &AdapterContext<'_>,
) -> Result<SubmitOutcome, GenError> {
    if request.prompt.trim().is_empty() {
        return Err(GenError::invalid(
            "text_required",
            "speech needs non-empty text",
        ));
    }
    let model = request
        .model
        .as_deref()
        .ok_or_else(|| GenError::invalid("model_required", "model is required"))?;
    let voice = request.voice.as_deref().unwrap_or("female-shaonv");
    let mut fields = vec![
        ("model", Json::string(model)),
        ("text", Json::string(&request.prompt)),
        ("stream", Json::from(false)),
        (
            "voice_setting",
            Json::object(vec![
                ("voice_id", Json::string(voice)),
                ("speed", Json::from(1.0)),
                ("vol", Json::from(1.0)),
                ("pitch", Json::from(0)),
            ]),
        ),
        (
            "audio_setting",
            Json::object(vec![
                ("sample_rate", Json::from(24_000)),
                ("bitrate", Json::from(128_000)),
                ("format", Json::string("mp3")),
            ]),
        ),
    ];
    if let Some(language) = request.language.as_deref() {
        fields.push(("language_boost", Json::string(language)));
    }
    let url = format!("{}/t2a_v2", base(ctx));
    let (_, _, reply) = json_request(ctx, "POST", &url, headers(ctx), Some(&Json::object(fields)))?;
    if let Some(base_resp) = reply.get("base_resp")
        && base_resp
            .get("status_code")
            .and_then(Json::as_u64)
            .is_some_and(|code| code != 0)
    {
        return Err(GenError::new(
            502,
            "provider_generation_failed",
            base_resp
                .get("status_msg")
                .and_then(Json::as_str)
                .unwrap_or("MiniMax speech failed"),
        ));
    }
    Ok(SubmitOutcome::Completed(audio_output(&reply)?))
}

pub(super) fn music(
    request: &GenerationRequest,
    ctx: &AdapterContext<'_>,
) -> Result<SubmitOutcome, GenError> {
    if request.prompt.trim().is_empty() {
        return Err(GenError::invalid(
            "prompt_required",
            "music generation needs a prompt",
        ));
    }
    let model = request
        .model
        .as_deref()
        .ok_or_else(|| GenError::invalid("model_required", "model is required"))?;
    let mut fields = vec![
        ("model", Json::string(model)),
        ("prompt", Json::string(&request.prompt)),
        ("stream", Json::from(false)),
    ];
    if let Some(vocal) = &request.vocal {
        fields.push(("lyrics", Json::string(vocal)));
    }
    let url = format!("{}/music_generation", base(ctx));
    let (_, _, reply) = json_request(ctx, "POST", &url, headers(ctx), Some(&Json::object(fields)))?;
    let mut output = audio_output(&reply)?;
    output.duration_s = request.duration_s.map(|seconds| seconds as f64);
    Ok(SubmitOutcome::Completed(output))
}
