//! OpenAI Sora video, speech and transcription operations.

use crate::json::Json;

use super::AdapterContext;
use super::http::{Multipart, json_request};
use super::openai::{base, headers, multipart_json};
use super::{ProviderOutput, RemoteHandle, SubmitOutcome};
use crate::media::generation::error::GenError;
use crate::media::generation::types::GenerationRequest;

pub(super) fn video_submit(
    request: &GenerationRequest,
    ctx: &AdapterContext<'_>,
    with_image: bool,
) -> Result<SubmitOutcome, GenError> {
    let model = request
        .model
        .as_deref()
        .ok_or_else(|| GenError::invalid("model_required", "model is required"))?;
    let seconds = request.duration_s.unwrap_or(4).to_string();
    let size = match request.aspect_ratio.as_deref() {
        Some("9:16") => Some("720x1280"),
        Some("16:9") => Some("1280x720"),
        _ => request.resolution.as_deref().and_then(|r| match r {
            "720p" => Some("1280x720"),
            "1080p" => Some("720x1280"),
            _ => None,
        }),
    };
    let url = format!("{}/videos", base(ctx));
    if with_image {
        let input = request
            .input_image
            .as_ref()
            .or(request.first_frame.as_ref())
            .ok_or_else(|| {
                GenError::invalid(
                    "image_required",
                    "OpenAI image-to-video needs input_image or first_frame",
                )
            })?;
        let mut multipart = Multipart::new()
            .field("model", model)
            .field("prompt", &request.prompt)
            .field("seconds", &seconds)
            .file(
                "input_reference",
                &format!("input.{}", input.extension),
                &input.mime,
                &input.bytes,
            );
        if let Some(size) = size {
            multipart = multipart.field("size", size);
        }
        let (content_type, bytes) = multipart.finish();
        let reply = multipart_json(ctx, "POST", &url, content_type, bytes)?;
        return video_handle(&reply, ctx);
    }
    let mut fields = vec![
        ("model", Json::string(model)),
        ("prompt", Json::string(&request.prompt)),
        ("seconds", Json::string(&seconds)),
    ];
    if let Some(size) = size {
        fields.push(("size", Json::string(size)));
    }
    let (_, _, reply) = json_request(ctx, "POST", &url, headers(ctx), Some(&Json::object(fields)))?;
    video_handle(&reply, ctx)
}

pub(super) fn video_handle(
    reply: &Json,
    ctx: &AdapterContext<'_>,
) -> Result<SubmitOutcome, GenError> {
    let id = reply
        .get("id")
        .and_then(Json::as_str)
        .ok_or_else(|| {
            GenError::new(
                502,
                "provider_invalid_response",
                "OpenAI video response has no id",
            )
        })?
        .to_string();
    let status_url = format!("{}/videos/{}", base(ctx), id);
    Ok(SubmitOutcome::Pending(RemoteHandle {
        remote_id: id.clone(),
        status_url: Some(status_url.clone()),
        cancel_url: Some(status_url),
        state: Json::object(vec![(
            "provider_state",
            Json::string(
                reply
                    .get("status")
                    .and_then(Json::as_str)
                    .unwrap_or("queued"),
            ),
        )]),
    }))
}

pub(super) fn speech(
    request: &GenerationRequest,
    ctx: &AdapterContext<'_>,
) -> Result<SubmitOutcome, GenError> {
    let model = request
        .model
        .as_deref()
        .ok_or_else(|| GenError::invalid("model_required", "model is required"))?;
    let text = if request.prompt.is_empty() {
        return Err(GenError::invalid(
            "text_required",
            "speech needs non-empty text",
        ));
    } else {
        request.prompt.clone()
    };
    let voice = request.voice.as_deref().unwrap_or("alloy");
    let mut fields = vec![
        ("model", Json::string(model)),
        ("input", Json::string(text)),
        ("voice", Json::string(voice)),
        ("response_format", Json::string("mp3")),
    ];
    if let Some(language) = request.language.as_deref() {
        fields.push(("language", Json::string(language)));
    }
    let url = format!("{}/audio/speech", base(ctx));
    let (status, response_headers, bytes) = super::http::raw_request(
        ctx,
        "POST",
        &url,
        headers(ctx),
        Json::object(fields).to_string().into_bytes(),
    )?;
    if !(200..300).contains(&status) {
        return Err(crate::media::generation::error::map_status(
            status,
            "OpenAI",
            &String::from_utf8_lossy(&bytes),
            &response_headers,
        ));
    }
    Ok(SubmitOutcome::Completed(ProviderOutput {
        inline_bytes: Some(bytes),
        mime_hint: Some("audio/mpeg".to_string()),
        duration_s: None,
        ..ProviderOutput::default()
    }))
}

pub(super) fn transcribe(
    request: &GenerationRequest,
    ctx: &AdapterContext<'_>,
) -> Result<SubmitOutcome, GenError> {
    let input = request
        .audio
        .as_ref()
        .ok_or_else(|| GenError::invalid("audio_required", "transcription needs audio"))?;
    let model = request
        .model
        .as_deref()
        .ok_or_else(|| GenError::invalid("model_required", "model is required"))?;
    let mut multipart = Multipart::new()
        .field("model", model)
        .field("response_format", "json")
        .file(
            "file",
            &format!("audio.{}", input.extension),
            &input.mime,
            &input.bytes,
        );
    if let Some(language) = request.language.as_deref() {
        multipart = multipart.field("language", language);
    }
    if !request.prompt.is_empty() {
        multipart = multipart.field("prompt", &request.prompt);
    }
    let (content_type, bytes) = multipart.finish();
    let url = format!("{}/audio/transcriptions", base(ctx));
    let reply = multipart_json(ctx, "POST", &url, content_type, bytes)?;
    let text = reply
        .get("text")
        .and_then(Json::as_str)
        .ok_or_else(|| {
            GenError::new(
                502,
                "provider_invalid_response",
                "transcription response has no text",
            )
        })?
        .to_string();
    Ok(SubmitOutcome::Completed(ProviderOutput {
        text: Some(text),
        usage: reply.get("usage").cloned().unwrap_or(Json::Null),
        ..ProviderOutput::default()
    }))
}

pub(super) fn vision_body(model: &str, prompt: &str, image_uri: String) -> Json {
    Json::object(vec![
        ("model", Json::string(model)),
        (
            "messages",
            Json::Array(vec![Json::object(vec![
                ("role", Json::string("user")),
                (
                    "content",
                    Json::Array(vec![
                        Json::object(vec![
                            ("type", Json::string("text")),
                            ("text", Json::string(prompt)),
                        ]),
                        Json::object(vec![
                            ("type", Json::string("image_url")),
                            (
                                "image_url",
                                Json::object(vec![("url", Json::string(image_uri))]),
                            ),
                        ]),
                    ]),
                ),
            ])]),
        ),
        ("max_tokens", Json::from(1024)),
    ])
}

pub(super) fn content_text(value: &Json) -> String {
    if let Some(text) = value.as_str() {
        return text.to_string();
    }
    value
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.get("text").and_then(Json::as_str))
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default()
}
