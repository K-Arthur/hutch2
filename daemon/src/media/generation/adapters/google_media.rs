//! Google video, speech and transcription operations.

use crate::json::Json;

use super::AdapterContext;
use super::google::{
    base, first_part, generate_content, headers, model_path, part_inline, reply_text,
};
use super::http::{json_request, pcm_to_wav};
use super::{ProviderOutput, RemoteHandle, SubmitOutcome};
use crate::media::generation::error::GenError;
use crate::media::generation::types::{GenerationRequest, Operation};

pub(super) fn video_submit(
    request: &GenerationRequest,
    ctx: &AdapterContext<'_>,
) -> Result<SubmitOutcome, GenError> {
    let model = request
        .model
        .as_deref()
        .ok_or_else(|| GenError::invalid("model_required", "model is required"))?;
    let body = Json::object(vec![
        (
            "instances",
            Json::Array(vec![Json::object(veo_instance(request)?)]),
        ),
        ("parameters", Json::object(veo_parameters(request))),
    ]);
    let url = format!("{}/{}:predictLongRunning", base(ctx), model_path(model));
    let (_, _, reply) = json_request(ctx, "POST", &url, headers(ctx), Some(&body))?;
    let name = reply.get("name").and_then(Json::as_str).ok_or_else(|| {
        GenError::new(
            502,
            "provider_invalid_response",
            "Veo response has no operation name",
        )
    })?;
    Ok(SubmitOutcome::Pending(RemoteHandle {
        remote_id: name.to_string(),
        status_url: Some(format!("{}/{}", base(ctx), name)),
        cancel_url: Some(format!("{}/{}", base(ctx), name)),
        state: Json::object(vec![("provider_state", Json::string("submitted"))]),
    }))
}

fn veo_instance(request: &GenerationRequest) -> Result<Vec<(&'static str, Json)>, GenError> {
    let mut instance = vec![("prompt", Json::string(&request.prompt))];
    if request.operation == Operation::VideoImageToVideo {
        let image = request
            .input_image
            .as_ref()
            .or(request.first_frame.as_ref())
            .ok_or_else(|| {
                GenError::invalid(
                    "image_required",
                    "Google image-to-video needs input_image or first_frame",
                )
            })?;
        instance.push((
            "image",
            Json::object(vec![
                (
                    "bytesBase64Encoded",
                    Json::string(crate::provider::image::encode_base64(&image.bytes)),
                ),
                ("mimeType", Json::string(&image.mime)),
            ]),
        ));
    }
    Ok(instance)
}

fn veo_parameters(request: &GenerationRequest) -> Vec<(&'static str, Json)> {
    let mut parameters = Vec::new();
    if let Some(ratio) = &request.aspect_ratio {
        parameters.push(("aspectRatio", Json::string(ratio)));
    }
    if let Some(duration) = request.duration_s {
        parameters.push(("durationSeconds", Json::from(duration)));
    }
    if let Some(resolution) = &request.resolution {
        parameters.push(("resolution", Json::string(resolution)));
    }
    parameters
}

pub(super) fn video_uri(response: &Json) -> Option<String> {
    if let Some(samples) = response
        .get("generateVideoResponse")
        .and_then(|inner| inner.get("generatedSamples"))
        .and_then(Json::as_array)
    {
        for sample in samples {
            if let Some(uri) = sample
                .get("video")
                .and_then(|video| video.get("uri"))
                .and_then(Json::as_str)
            {
                return Some(uri.to_string());
            }
        }
    }
    if let Some(generated) = response.get("generatedVideos").and_then(Json::as_array) {
        for item in generated {
            if let Some(uri) = item
                .get("video")
                .and_then(|video| video.get("uri"))
                .and_then(Json::as_str)
            {
                return Some(uri.to_string());
            }
        }
    }
    response
        .get("videos")
        .and_then(Json::as_array)
        .and_then(|items| items.first())
        .and_then(|video| video.get("uri").or_else(|| video.get("gcsUri")))
        .and_then(Json::as_str)
        .map(str::to_string)
}

pub(super) fn video_bytes(response: &Json) -> Option<Vec<u8>> {
    let data = response
        .get("videos")
        .and_then(Json::as_array)
        .and_then(|items| items.first())
        .and_then(|video| video.get("bytesBase64Encoded"))
        .and_then(Json::as_str)?;
    crate::provider::image::decode_base64(data).ok()
}

pub(super) fn video_understand(
    request: &GenerationRequest,
    ctx: &AdapterContext<'_>,
) -> Result<SubmitOutcome, GenError> {
    let model = request
        .model
        .as_deref()
        .ok_or_else(|| GenError::invalid("model_required", "model is required"))?;
    let input = request.input_video.as_ref().ok_or_else(|| {
        GenError::invalid(
            "input_video_required",
            "Google video understanding needs input_video",
        )
    })?;
    if input.bytes.len() > 15 * 1024 * 1024 {
        return Err(GenError::invalid(
            "input_too_large",
            "inline video understanding is capped at 15 MiB; Files API upload is not wired",
        ));
    }
    let prompt = if request.prompt.is_empty() {
        "Describe this video."
    } else {
        request.prompt.as_str()
    };
    let body = Json::object(vec![(
        "contents",
        Json::Array(vec![Json::object(vec![(
            "parts",
            Json::Array(vec![
                Json::object(vec![("text", Json::string(prompt))]),
                Json::object(vec![(
                    "inlineData",
                    Json::object(vec![
                        ("mimeType", Json::string(&input.mime)),
                        (
                            "data",
                            Json::string(crate::provider::image::encode_base64(&input.bytes)),
                        ),
                    ]),
                )]),
            ]),
        )])]),
    )]);
    let reply = generate_content(ctx, model, &body)?;
    let text = reply_text(&reply);
    if text.trim().is_empty() {
        return Err(GenError::new(
            502,
            "generation_missing_output",
            "Gemini returned no video understanding text",
        ));
    }
    Ok(SubmitOutcome::Completed(ProviderOutput::from_text(text)))
}

pub(super) fn speech(
    request: &GenerationRequest,
    ctx: &AdapterContext<'_>,
) -> Result<SubmitOutcome, GenError> {
    let model = request
        .model
        .as_deref()
        .ok_or_else(|| GenError::invalid("model_required", "model is required"))?;
    let voice = request.voice.as_deref().unwrap_or("Kore");
    let voice_name = voice.strip_prefix("prebuilt:").unwrap_or(voice);
    let body = speech_body(request, voice_name);
    let reply = generate_content(ctx, model, &body)?;
    let part = first_part(&reply).ok_or_else(|| {
        GenError::new(
            502,
            "generation_missing_output",
            "Gemini returned no audio part",
        )
    })?;
    let Some((mime, data)) = part_inline(part) else {
        return Err(GenError::new(
            502,
            "generation_missing_output",
            "Gemini returned no audio data",
        ));
    };
    let (bytes, mime_hint) = decode_speech_audio(&mime, &data)?;
    Ok(SubmitOutcome::Completed(ProviderOutput {
        inline_bytes: Some(bytes),
        mime_hint: Some(mime_hint),
        usage: reply.get("usageMetadata").cloned().unwrap_or(Json::Null),
        ..ProviderOutput::default()
    }))
}

fn speech_body(request: &GenerationRequest, voice_name: &str) -> Json {
    Json::object(vec![
        (
            "contents",
            Json::Array(vec![Json::object(vec![(
                "parts",
                Json::Array(vec![Json::object(vec![(
                    "text",
                    Json::string(&request.prompt),
                )])]),
            )])]),
        ),
        (
            "generationConfig",
            Json::object(vec![
                (
                    "responseModalities",
                    Json::Array(vec![Json::string("AUDIO")]),
                ),
                (
                    "speechConfig",
                    Json::object(vec![(
                        "voiceConfig",
                        Json::object(vec![(
                            "prebuiltVoiceConfig",
                            Json::object(vec![("voiceName", Json::string(voice_name))]),
                        )]),
                    )]),
                ),
            ]),
        ),
    ])
}

fn decode_speech_audio(mime: &str, data: &str) -> Result<(Vec<u8>, String), GenError> {
    let mut bytes = crate::provider::image::decode_base64(data).map_err(|_| {
        GenError::new(
            502,
            "provider_invalid_response",
            "Gemini returned invalid base64 audio",
        )
    })?;
    let mut mime_hint = mime.to_ascii_lowercase();
    if mime_hint.contains("l16") || mime_hint.contains("pcm") {
        let rate = mime_hint
            .split("rate=")
            .nth(1)
            .and_then(|rest| rest.split(';').next())
            .and_then(|value| value.trim().parse::<u32>().ok())
            .unwrap_or(24_000);
        bytes = pcm_to_wav(&bytes, rate, 1, 16);
        mime_hint = "audio/wav".to_string();
    }
    Ok((bytes, mime_hint))
}

pub(super) fn transcribe(
    request: &GenerationRequest,
    ctx: &AdapterContext<'_>,
) -> Result<SubmitOutcome, GenError> {
    let model = request
        .model
        .as_deref()
        .ok_or_else(|| GenError::invalid("model_required", "model is required"))?;
    let input = request
        .audio
        .as_ref()
        .ok_or_else(|| GenError::invalid("audio_required", "Google transcription needs audio"))?;
    let mut prompt = if request.prompt.is_empty() {
        "Transcribe the following audio accurately. Return only the transcript.".to_string()
    } else {
        request.prompt.clone()
    };
    if let Some(language) = &request.language {
        prompt.push_str(&format!(" Language hint: {language}."));
    }
    let body = Json::object(vec![(
        "contents",
        Json::Array(vec![Json::object(vec![(
            "parts",
            Json::Array(vec![
                Json::object(vec![("text", Json::string(prompt))]),
                Json::object(vec![(
                    "inlineData",
                    Json::object(vec![
                        ("mimeType", Json::string(&input.mime)),
                        (
                            "data",
                            Json::string(crate::provider::image::encode_base64(&input.bytes)),
                        ),
                    ]),
                )]),
            ]),
        )])]),
    )]);
    let reply = generate_content(ctx, model, &body)?;
    let text = reply_text(&reply);
    if text.trim().is_empty() {
        return Err(GenError::new(
            502,
            "generation_missing_output",
            "Gemini returned no transcript",
        ));
    }
    Ok(SubmitOutcome::Completed(ProviderOutput::from_text(
        text.trim().to_string(),
    )))
}
