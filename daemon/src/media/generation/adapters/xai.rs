//! xAI media adapter: image generation, chat image understanding and the
//! asynchronous Grok Imagine video lifecycle (`/videos/generations`).

use crate::json::Json;

use super::http::{bearer, data_uri, download, error_detail, json_request};
use super::{
    AdapterContext, MediaAdapter, PollOutcome, ProviderOutput, RemoteHandle, SubmitOutcome,
};
use crate::media::generation::error::GenError;
use crate::media::generation::types::{GenerationRequest, Operation};

pub struct XaiAdapter;

fn base<'a>(ctx: &'a AdapterContext<'_>) -> &'a str {
    &ctx.base_url
}

fn headers(ctx: &AdapterContext<'_>) -> Vec<(String, String)> {
    let mut out = vec![("Content-Type".to_string(), "application/json".to_string())];
    out.extend(bearer(&ctx.api_key));
    out
}

impl MediaAdapter for XaiAdapter {
    fn id(&self) -> &'static str {
        "xai-media"
    }

    fn check(&self, ctx: &AdapterContext<'_>) -> Result<Json, GenError> {
        let url = format!("{}/models", base(ctx));
        let (_, _, reply) = json_request(ctx, "GET", &url, headers(ctx), None)?;
        let count = reply
            .get("data")
            .and_then(Json::as_array)
            .map(<[Json]>::len)
            .unwrap_or(0);
        Ok(Json::object(vec![
            ("provider", Json::string("xai-media")),
            ("models", Json::from(count)),
        ]))
    }

    fn submit(
        &self,
        request: &GenerationRequest,
        ctx: &AdapterContext<'_>,
    ) -> Result<SubmitOutcome, GenError> {
        match request.operation {
            Operation::ImageGenerate => image_generate(request, ctx),
            Operation::ImageUnderstand => image_understand(request, ctx),
            Operation::VideoTextToVideo
            | Operation::VideoImageToVideo
            | Operation::VideoExtend
            | Operation::VideoEdit => video_submit(request, ctx),
            other => Err(GenError::invalid(
                "operation_not_supported",
                format!("xAI adapter does not handle {}", other.as_str()),
            )),
        }
    }

    fn poll(
        &self,
        handle: &RemoteHandle,
        _request: &GenerationRequest,
        ctx: &AdapterContext<'_>,
    ) -> Result<PollOutcome, GenError> {
        let url = handle
            .status_url
            .clone()
            .unwrap_or_else(|| format!("{}/videos/{}", base(ctx), handle.remote_id));
        let (_, _, reply) = json_request(ctx, "GET", &url, headers(ctx), None)?;
        Ok(interpret_poll(&reply, handle))
    }

    fn cancel(&self, handle: &RemoteHandle, ctx: &AdapterContext<'_>) -> Result<(), GenError> {
        let url = handle
            .cancel_url
            .clone()
            .unwrap_or_else(|| format!("{}/videos/{}", base(ctx), handle.remote_id));
        let (status, headers, bytes) =
            super::http::raw_request(ctx, "DELETE", &url, headers_auth(ctx), Vec::new())?;
        if !(200..300).contains(&status) {
            return Err(crate::media::generation::error::map_status(
                status,
                "xAI",
                &String::from_utf8_lossy(&bytes),
                &headers,
            ));
        }
        Ok(())
    }

    fn download(
        &self,
        output: &ProviderOutput,
        ctx: &AdapterContext<'_>,
    ) -> Result<Vec<u8>, GenError> {
        let url = output.download_url.as_deref().ok_or_else(|| {
            GenError::new(
                502,
                "generation_missing_output",
                "xAI output has no download URL",
            )
        })?;
        download(ctx, url, headers_auth(ctx))
    }
}

fn interpret_poll(reply: &Json, handle: &RemoteHandle) -> PollOutcome {
    let state = reply
        .get("status")
        .and_then(Json::as_str)
        .unwrap_or("pending")
        .to_ascii_lowercase();
    match state.as_str() {
        "succeeded" | "completed" | "done" => completed_poll(reply, handle),
        "failed" | "error" => PollOutcome::Failed {
            code: "provider_generation_failed".to_string(),
            message: reply
                .get("error")
                .and_then(error_detail)
                .unwrap_or_else(|| "xAI video generation failed".to_string()),
            retryable: false,
        },
        "cancelled" | "canceled" => PollOutcome::Cancelled,
        "running" | "in_progress" | "processing" => PollOutcome::Running {
            progress: reply.get("progress").and_then(Json::as_f64),
        },
        _ => PollOutcome::Pending {
            progress: reply.get("progress").and_then(Json::as_f64),
        },
    }
}

fn completed_poll(reply: &Json, handle: &RemoteHandle) -> PollOutcome {
    let video = reply.get("video").unwrap_or(reply);
    let url = video
        .get("url")
        .or_else(|| reply.get("download_url"))
        .and_then(Json::as_str)
        .unwrap_or("")
        .to_string();
    if url.is_empty() {
        return PollOutcome::Failed {
            code: "generation_missing_output".to_string(),
            message: "xAI job completed without a video URL".to_string(),
            retryable: false,
        };
    }
    PollOutcome::Completed(ProviderOutput {
        download_url: Some(url),
        mime_hint: Some("video/mp4".to_string()),
        width: video.get("width").and_then(Json::as_u32),
        height: video.get("height").and_then(Json::as_u32),
        duration_s: video.get("duration").and_then(Json::as_f64),
        provider_job_id: Some(handle.remote_id.clone()),
        seed: reply
            .get("seed")
            .or_else(|| video.get("seed"))
            .and_then(Json::as_u64),
        usage: reply.get("usage").cloned().unwrap_or(Json::Null),
        ..ProviderOutput::default()
    })
}

fn headers_auth(ctx: &AdapterContext<'_>) -> Vec<(String, String)> {
    bearer(&ctx.api_key)
}

fn image_generate(
    request: &GenerationRequest,
    ctx: &AdapterContext<'_>,
) -> Result<SubmitOutcome, GenError> {
    let model = request
        .model
        .as_deref()
        .ok_or_else(|| GenError::invalid("model_required", "model is required"))?;
    let body = Json::object(vec![
        ("model", Json::string(model)),
        ("prompt", Json::string(&request.prompt)),
        ("n", Json::from(1)),
        ("response_format", Json::string("url")),
    ]);
    let url = format!("{}/images/generations", base(ctx));
    let (_, _, reply) = json_request(ctx, "POST", &url, headers(ctx), Some(&body))?;
    let item = reply
        .get("data")
        .and_then(Json::as_array)
        .and_then(|items| items.first())
        .ok_or_else(|| GenError::new(502, "generation_missing_output", "xAI returned no image"))?;
    if let Some(url) = item.get("url").and_then(Json::as_str) {
        return Ok(SubmitOutcome::Completed(ProviderOutput {
            download_url: Some(url.to_string()),
            mime_hint: Some("image/png".to_string()),
            usage: reply.get("usage").cloned().unwrap_or(Json::Null),
            ..ProviderOutput::default()
        }));
    }
    if let Some(b64) = item.get("b64_json").and_then(Json::as_str) {
        return Ok(SubmitOutcome::Completed(ProviderOutput {
            inline_base64: Some(b64.to_string()),
            mime_hint: Some("image/png".to_string()),
            ..ProviderOutput::default()
        }));
    }
    Err(GenError::new(
        502,
        "generation_missing_output",
        "xAI returned no image payload",
    ))
}

fn image_understand(
    request: &GenerationRequest,
    ctx: &AdapterContext<'_>,
) -> Result<SubmitOutcome, GenError> {
    let model = request
        .model
        .as_deref()
        .ok_or_else(|| GenError::invalid("model_required", "model is required"))?;
    let input = request.input_image.as_ref().ok_or_else(|| {
        GenError::invalid(
            "input_image_required",
            "xAI image understanding needs input_image",
        )
    })?;
    let prompt = if request.prompt.is_empty() {
        "Describe this image."
    } else {
        request.prompt.as_str()
    };
    let body = vision_body(model, prompt, data_uri(input));
    let url = format!("{}/chat/completions", base(ctx));
    let (_, _, reply) = json_request(ctx, "POST", &url, headers(ctx), Some(&body))?;
    let text = vision_text(&reply);
    if text.trim().is_empty() {
        return Err(GenError::new(
            502,
            "generation_missing_output",
            "xAI returned no text",
        ));
    }
    Ok(SubmitOutcome::Completed(ProviderOutput::from_text(text)))
}

fn vision_body(model: &str, prompt: &str, image_uri: String) -> Json {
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
    ])
}

fn vision_text(reply: &Json) -> String {
    let content = reply
        .get("choices")
        .and_then(Json::as_array)
        .and_then(|items| items.first())
        .and_then(|choice| choice.get("message"))
        .and_then(|message| message.get("content"));
    match content {
        Some(Json::String(text)) => text.clone(),
        Some(other) => other.to_string(),
        None => String::new(),
    }
}

fn video_submit(
    request: &GenerationRequest,
    ctx: &AdapterContext<'_>,
) -> Result<SubmitOutcome, GenError> {
    let body = video_body(request)?;
    let url = format!("{}/videos/generations", base(ctx));
    let (_, _, reply) = json_request(ctx, "POST", &url, headers(ctx), Some(&body))?;
    let id = reply
        .get("request_id")
        .or_else(|| reply.get("id"))
        .and_then(Json::as_str)
        .ok_or_else(|| {
            GenError::new(
                502,
                "provider_invalid_response",
                "xAI submit reply missing request_id",
            )
        })?
        .to_string();
    let status_url = format!("{}/videos/{}", base(ctx), id);
    Ok(SubmitOutcome::Pending(RemoteHandle {
        remote_id: id,
        status_url: Some(status_url.clone()),
        cancel_url: Some(status_url),
        state: Json::object(vec![(
            "provider_state",
            Json::string(
                reply
                    .get("status")
                    .and_then(Json::as_str)
                    .unwrap_or("pending"),
            ),
        )]),
    }))
}

fn video_body(request: &GenerationRequest) -> Result<Json, GenError> {
    let model = request
        .model
        .as_deref()
        .ok_or_else(|| GenError::invalid("model_required", "model is required"))?;
    let mode = match request.operation {
        Operation::VideoTextToVideo => "text_to_video",
        Operation::VideoImageToVideo => "image_to_video",
        Operation::VideoExtend => "extend_clip",
        Operation::VideoEdit => "edit_clip",
        _ => "text_to_video",
    };
    let mut fields = vec![
        ("model", Json::string(model)),
        ("mode", Json::string(mode)),
        ("prompt", Json::string(&request.prompt)),
        ("duration", Json::from(request.duration_s.unwrap_or(5))),
        (
            "aspect_ratio",
            Json::string(request.aspect_ratio.as_deref().unwrap_or("16:9")),
        ),
        (
            "resolution",
            Json::string(request.resolution.as_deref().unwrap_or("720p")),
        ),
    ];
    if let Some(seed) = request.seed {
        fields.push(("seed", Json::from(seed)));
    }
    push_media_inputs(&mut fields, request);
    Ok(Json::object(fields))
}

fn push_media_inputs(fields: &mut Vec<(&str, Json)>, request: &GenerationRequest) {
    if let Some(image) = request
        .input_image
        .as_ref()
        .or(request.first_frame.as_ref())
    {
        fields.push(("first_frame", Json::string(data_uri(image))));
    }
    if let Some(image) = request.last_frame.as_ref() {
        fields.push(("last_frame", Json::string(data_uri(image))));
    }
    if !request.reference_images.is_empty() {
        fields.push((
            "reference_images",
            Json::Array(
                request
                    .reference_images
                    .iter()
                    .map(|image| Json::object(vec![("url", Json::string(data_uri(image)))]))
                    .collect(),
            ),
        ));
    }
    if let Some(video) = &request.input_video {
        fields.push((
            "source_clip",
            Json::string(format!(
                "data:{};base64,{}",
                video.mime,
                crate::provider::image::encode_base64(&video.bytes)
            )),
        ));
    }
}
