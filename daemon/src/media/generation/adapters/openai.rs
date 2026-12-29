//! OpenAI media adapter: Images, Sora video jobs, TTS, transcription and
//! chat image understanding over `https://api.openai.com/v1`.

use crate::json::Json;

use super::http::{Multipart, bearer, data_uri, download, error_detail, json_request};
use super::openai_media::{content_text, speech, transcribe, video_submit, vision_body};
use super::{
    AdapterContext, MediaAdapter, PollOutcome, ProviderOutput, RemoteHandle, SubmitOutcome,
};
use crate::media::generation::error::GenError;
use crate::media::generation::types::{GenerationRequest, Operation};

pub struct OpenAiAdapter;

pub(super) fn base<'a>(ctx: &'a AdapterContext<'_>) -> &'a str {
    &ctx.base_url
}

pub(super) fn headers(ctx: &AdapterContext<'_>) -> Vec<(String, String)> {
    let mut out = vec![("Content-Type".to_string(), "application/json".to_string())];
    if !ctx.api_key.is_empty() {
        out.push((
            "Authorization".to_string(),
            format!("Bearer {}", ctx.api_key),
        ));
    }
    out
}

pub(super) fn auth_only(ctx: &AdapterContext<'_>) -> Vec<(String, String)> {
    bearer(&ctx.api_key)
}

impl MediaAdapter for OpenAiAdapter {
    fn id(&self) -> &'static str {
        "openai-media"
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
            ("provider", Json::string("openai-media")),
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
            Operation::ImageEdit => image_edit(request, ctx),
            Operation::ImageVariations => image_variations(request, ctx),
            Operation::ImageUnderstand => image_understand(request, ctx),
            Operation::VideoTextToVideo => video_submit(request, ctx, false),
            Operation::VideoImageToVideo => video_submit(request, ctx, true),
            Operation::Speak => speech(request, ctx),
            Operation::Transcribe | Operation::SpeechRecognize => transcribe(request, ctx),
            other => Err(GenError::invalid(
                "operation_not_supported",
                format!("OpenAI adapter does not handle {}", other.as_str()),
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
        let (_, _, reply) = json_request(ctx, "GET", &url, auth_only(ctx), None)?;
        let status = reply
            .get("status")
            .and_then(Json::as_str)
            .unwrap_or("queued")
            .to_ascii_lowercase();
        Ok(match status.as_str() {
            "completed" | "succeeded" => PollOutcome::Completed(ProviderOutput {
                download_url: Some(format!("{}/videos/{}/content", base(ctx), handle.remote_id)),
                mime_hint: Some("video/mp4".to_string()),
                provider_job_id: Some(handle.remote_id.clone()),
                usage: reply.get("usage").cloned().unwrap_or(Json::Null),
                ..ProviderOutput::default()
            }),
            "failed" | "cancelled" | "canceled" => PollOutcome::Failed {
                code: "provider_generation_failed".to_string(),
                message: reply
                    .get("error")
                    .and_then(error_detail)
                    .unwrap_or_else(|| "OpenAI video job failed".to_string()),
                retryable: false,
            },
            "in_progress" | "processing" | "running" => PollOutcome::Running {
                progress: reply.get("progress").and_then(Json::as_f64),
            },
            _ => PollOutcome::Pending {
                progress: reply.get("progress").and_then(Json::as_f64),
            },
        })
    }

    fn cancel(&self, handle: &RemoteHandle, ctx: &AdapterContext<'_>) -> Result<(), GenError> {
        let url = handle
            .cancel_url
            .clone()
            .unwrap_or_else(|| format!("{}/videos/{}", base(ctx), handle.remote_id));
        let (status, response_headers, bytes) =
            super::http::raw_request(ctx, "DELETE", &url, auth_only(ctx), Vec::new())?;
        if !(200..300).contains(&status) {
            return Err(crate::media::generation::error::map_status(
                status,
                "OpenAI",
                &String::from_utf8_lossy(&bytes),
                &response_headers,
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
                "OpenAI output has no download URL",
            )
        })?;
        download(ctx, url, auth_only(ctx))
    }
}

fn image_output(
    reply: &Json,
    ctx: &AdapterContext<'_>,
    provider: &str,
) -> Result<ProviderOutput, GenError> {
    let data = reply
        .get("data")
        .and_then(Json::as_array)
        .and_then(|items| items.first())
        .ok_or_else(|| {
            GenError::new(
                502,
                "generation_missing_output",
                format!("{provider} response has no data"),
            )
        })?;
    let usage = reply.get("usage").cloned().unwrap_or(Json::Null);
    if let Some(b64) = data.get("b64_json").and_then(Json::as_str) {
        if crate::provider::image::decode_base64(b64).is_err() {
            return Err(GenError::new(
                502,
                "provider_invalid_response",
                format!("{provider} returned invalid base64 image data"),
            ));
        }
        return Ok(ProviderOutput {
            inline_base64: Some(b64.to_string()),
            mime_hint: Some("image/png".to_string()),
            usage,
            ..ProviderOutput::default()
        });
    }
    if let Some(url) = data.get("url").and_then(Json::as_str) {
        return Ok(ProviderOutput {
            download_url: Some(url.to_string()),
            mime_hint: Some("image/png".to_string()),
            usage,
            ..ProviderOutput::default()
        });
    }
    let _ = ctx;
    Err(GenError::new(
        502,
        "generation_missing_output",
        format!("{provider} response has no image payload"),
    ))
}

fn image_size(request: &GenerationRequest) -> Option<&'static str> {
    if let Some(size) = request.resolution.as_deref() {
        return match size {
            "1024x1024" | "1536x1024" | "1024x1536" => Some(match size {
                "1024x1024" => "1024x1024",
                "1536x1024" => "1536x1024",
                _ => "1024x1536",
            }),
            _ => None,
        };
    }
    match request.aspect_ratio.as_deref() {
        Some("16:9") | Some("3:2") | Some("4:3") | Some("21:9") => Some("1536x1024"),
        Some("9:16") | Some("2:3") | Some("3:4") => Some("1024x1536"),
        Some("1:1") => Some("1024x1024"),
        _ => None,
    }
}

fn image_generate(
    request: &GenerationRequest,
    ctx: &AdapterContext<'_>,
) -> Result<SubmitOutcome, GenError> {
    let model = request.model.as_deref().unwrap_or("gpt-image-1");
    let mut fields = vec![
        ("model", Json::string(model)),
        ("prompt", Json::string(&request.prompt)),
        ("n", Json::from(1)),
    ];
    if let Some(size) = image_size(request) {
        fields.push(("size", Json::string(size)));
    }
    if let Some(seed) = request.seed {
        let _ = seed;
    }
    let body = Json::object(fields);
    let url = format!("{}/images/generations", base(ctx));
    let (_, _, reply) = json_request(ctx, "POST", &url, headers(ctx), Some(&body))?;
    Ok(SubmitOutcome::Completed(image_output(
        &reply, ctx, "OpenAI",
    )?))
}

fn image_edit(
    request: &GenerationRequest,
    ctx: &AdapterContext<'_>,
) -> Result<SubmitOutcome, GenError> {
    let input = request.input_image.as_ref().ok_or_else(|| {
        GenError::invalid(
            "input_image_required",
            "OpenAI image edit needs input_image",
        )
    })?;
    let mut multipart = Multipart::new()
        .field("model", request.model.as_deref().unwrap_or("gpt-image-1"))
        .field("prompt", &request.prompt)
        .field("n", "1")
        .file(
            "image",
            &format!("input.{}", input.extension),
            &input.mime,
            &input.bytes,
        );
    if let Some(size) = image_size(request) {
        multipart = multipart.field("size", size);
    }
    let (content_type, bytes) = multipart.finish();
    let url = format!("{}/images/edits", base(ctx));
    let reply = multipart_json(ctx, "POST", &url, content_type, bytes)?;
    Ok(SubmitOutcome::Completed(image_output(
        &reply, ctx, "OpenAI",
    )?))
}

pub(super) fn multipart_json(
    ctx: &AdapterContext<'_>,
    method: &str,
    url: &str,
    content_type: String,
    bytes: Vec<u8>,
) -> Result<Json, GenError> {
    let mut request_headers = auth_only(ctx);
    request_headers.push(("Content-Type".to_string(), content_type));
    let (status, response_headers, raw) =
        super::http::raw_request(ctx, method, url, request_headers, bytes)?;
    if !(200..300).contains(&status) {
        return Err(crate::media::generation::error::map_status(
            status,
            "OpenAI",
            &String::from_utf8_lossy(&raw),
            &response_headers,
        ));
    }
    crate::json::parse(&String::from_utf8_lossy(&raw))
        .map_err(|_| GenError::new(502, "provider_invalid_response", "OpenAI returned non-JSON"))
}

fn image_variations(
    request: &GenerationRequest,
    ctx: &AdapterContext<'_>,
) -> Result<SubmitOutcome, GenError> {
    let input = request.input_image.as_ref().ok_or_else(|| {
        GenError::invalid(
            "input_image_required",
            "OpenAI image variations need input_image",
        )
    })?;
    let (content_type, bytes) = Multipart::new()
        .field("model", request.model.as_deref().unwrap_or("dall-e-2"))
        .field("n", "1")
        .file(
            "image",
            &format!("input.{}", input.extension),
            &input.mime,
            &input.bytes,
        )
        .finish();
    let url = format!("{}/images/variations", base(ctx));
    let reply = multipart_json(ctx, "POST", &url, content_type, bytes)?;
    Ok(SubmitOutcome::Completed(image_output(
        &reply, ctx, "OpenAI",
    )?))
}

fn image_understand(
    request: &GenerationRequest,
    ctx: &AdapterContext<'_>,
) -> Result<SubmitOutcome, GenError> {
    let input = request.input_image.as_ref().ok_or_else(|| {
        GenError::invalid(
            "input_image_required",
            "OpenAI image understanding needs input_image",
        )
    })?;
    let model = request
        .model
        .as_deref()
        .ok_or_else(|| GenError::invalid("model_required", "model is required"))?;
    let prompt = if request.prompt.is_empty() {
        "Describe this image."
    } else {
        request.prompt.as_str()
    };
    let body = vision_body(model, prompt, data_uri(input));
    let url = format!("{}/chat/completions", base(ctx));
    let (_, _, reply) = json_request(ctx, "POST", &url, headers(ctx), Some(&body))?;
    let text = reply
        .get("choices")
        .and_then(Json::as_array)
        .and_then(|items| items.first())
        .and_then(|choice| choice.get("message").or_else(|| choice.get("delta")))
        .and_then(|message| message.get("content"))
        .map(content_text)
        .unwrap_or_default();
    if text.trim().is_empty() {
        return Err(GenError::new(
            502,
            "generation_missing_output",
            "OpenAI returned no text for image understanding",
        ));
    }
    Ok(SubmitOutcome::Completed(ProviderOutput::from_text(text)))
}
