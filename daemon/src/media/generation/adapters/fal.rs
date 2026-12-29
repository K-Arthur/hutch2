//! fal queue adapter: operator-supplied model paths on `queue.fal.run` with
//! submit, poll, result fetch, cancel and generic output extraction.

use crate::json::Json;

use super::fal_output::{find_inline, find_url, infer_mime, percent_in_logs};
use super::http::{data_uri, download, error_detail, json_request};
use super::{
    AdapterContext, MediaAdapter, PollOutcome, ProviderOutput, RemoteHandle, SubmitOutcome,
};
use crate::media::generation::error::GenError;
use crate::media::generation::types::{GenerationRequest, Operation};

pub struct FalAdapter;

fn base<'a>(ctx: &'a AdapterContext<'_>) -> &'a str {
    &ctx.base_url
}

fn headers(ctx: &AdapterContext<'_>) -> Vec<(String, String)> {
    let mut out = vec![("Content-Type".to_string(), "application/json".to_string())];
    if !ctx.api_key.is_empty() {
        out.push(("Authorization".to_string(), format!("Key {}", ctx.api_key)));
    }
    out
}

fn key_headers(ctx: &AdapterContext<'_>) -> Vec<(String, String)> {
    if ctx.api_key.is_empty() {
        Vec::new()
    } else {
        vec![("Authorization".to_string(), format!("Key {}", ctx.api_key))]
    }
}

fn model_path(model: &str) -> Result<String, GenError> {
    let trimmed = model.trim().trim_start_matches('/');
    if trimmed.is_empty()
        || trimmed.len() > 200
        || !trimmed
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '/' | '-' | '_' | '.'))
    {
        return Err(GenError::invalid(
            "invalid_model",
            "fal model must be a path such as fal-ai/flux/dev",
        ));
    }
    Ok(trimmed.to_string())
}

impl MediaAdapter for FalAdapter {
    fn id(&self) -> &'static str {
        "fal"
    }

    fn check(&self, _ctx: &AdapterContext<'_>) -> Result<Json, GenError> {
        Err(GenError::new(
            409,
            "verification_required",
            "fal has no verified read-only credential check endpoint; an explicit billable smoke test is required",
        ))
    }

    fn submit(
        &self,
        request: &GenerationRequest,
        ctx: &AdapterContext<'_>,
    ) -> Result<SubmitOutcome, GenError> {
        let model = model_path(request.model.as_deref().unwrap_or(""))?;
        let input = build_input(request)?;
        let url = format!("{}/{}", base(ctx), model);
        let (_, _, reply) = json_request(ctx, "POST", &url, headers(ctx), Some(&input))?;
        let request_id = reply
            .get("request_id")
            .or_else(|| reply.get("requestId"))
            .and_then(Json::as_str)
            .ok_or_else(|| {
                GenError::new(
                    502,
                    "provider_invalid_response",
                    "fal queue reply has no request_id",
                )
            })?
            .to_string();
        let status_url = reply
            .get("status_url")
            .and_then(Json::as_str)
            .map(str::to_string);
        let response_url = reply
            .get("response_url")
            .and_then(Json::as_str)
            .map(str::to_string);
        let cancel_url = reply
            .get("cancel_url")
            .and_then(Json::as_str)
            .map(str::to_string)
            .or_else(|| status_url.as_ref().map(|url| format!("{url}/cancel")));
        Ok(SubmitOutcome::Pending(RemoteHandle {
            remote_id: request_id,
            status_url,
            cancel_url,
            state: Json::object(vec![("response_url", Json::from(response_url))]),
        }))
    }

    fn poll(
        &self,
        handle: &RemoteHandle,
        _request: &GenerationRequest,
        ctx: &AdapterContext<'_>,
    ) -> Result<PollOutcome, GenError> {
        let status_url = handle.status_url.as_deref().ok_or_else(|| {
            GenError::new(
                502,
                "provider_invalid_response",
                "fal handle has no status URL",
            )
        })?;
        let (_, _, reply) = json_request(ctx, "GET", status_url, key_headers(ctx), None)?;
        let status = reply
            .get("status")
            .and_then(Json::as_str)
            .unwrap_or("IN_QUEUE")
            .to_ascii_uppercase();
        if status == "COMPLETED" {
            return fetch_completed(handle, ctx);
        }
        Ok(if status == "FAILED" || status == "ERROR" {
            PollOutcome::Failed {
                code: "provider_generation_failed".to_string(),
                message: reply
                    .get("error")
                    .and_then(error_detail)
                    .or_else(|| reply.get("logs").and_then(Json::as_str).map(str::to_string))
                    .unwrap_or_else(|| "fal generation failed".to_string()),
                retryable: false,
            }
        } else if status == "IN_PROGRESS" {
            PollOutcome::Running {
                progress: reply.get("progress").and_then(Json::as_f64).or_else(|| {
                    reply
                        .get("logs")
                        .and_then(Json::as_str)
                        .and_then(percent_in_logs)
                }),
            }
        } else {
            PollOutcome::Pending {
                progress: reply
                    .get("queue_position")
                    .and_then(Json::as_f64)
                    .map(|_| 0.0),
            }
        })
    }

    fn cancel(&self, handle: &RemoteHandle, ctx: &AdapterContext<'_>) -> Result<(), GenError> {
        let url = handle.cancel_url.as_deref().ok_or_else(|| {
            GenError::new(409, "cancel_not_supported", "fal handle has no cancel URL")
        })?;
        let (status, response_headers, bytes) =
            super::http::raw_request(ctx, "PUT", url, key_headers(ctx), Vec::new())?;
        if !(200..300).contains(&status) {
            return Err(crate::media::generation::error::map_status(
                status,
                "fal",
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
                "fal output has no download URL",
            )
        })?;
        download(ctx, url, Vec::new())
    }
}

fn fetch_completed(
    handle: &RemoteHandle,
    ctx: &AdapterContext<'_>,
) -> Result<PollOutcome, GenError> {
    let response_url = handle
        .state
        .get("response_url")
        .and_then(Json::as_str)
        .map(str::to_string)
        .ok_or_else(|| {
            GenError::new(
                502,
                "provider_invalid_response",
                "fal request missing response_url",
            )
        })?;
    let (_, _, result) = json_request(ctx, "GET", &response_url, key_headers(ctx), None)?;
    output_from_result(&result, &handle.remote_id)
}

fn build_input(request: &GenerationRequest) -> Result<Json, GenError> {
    let mut fields: Vec<(&str, Json)> = Vec::new();
    if !request.prompt.is_empty() {
        fields.push(("prompt", Json::string(&request.prompt)));
    }
    push_media_inputs(&mut fields, request);
    push_controls(&mut fields, request);
    if request.operation == Operation::ImageVariations
        && !fields.iter().any(|(key, _)| *key == "image_url")
    {
        return Err(GenError::invalid(
            "input_image_required",
            "fal image variations need an input image",
        ));
    }
    Ok(Json::object(fields))
}

fn push_media_inputs(fields: &mut Vec<(&str, Json)>, request: &GenerationRequest) {
    if let Some(input) = request
        .input_image
        .as_ref()
        .or(request.first_frame.as_ref())
    {
        fields.push(("image_url", Json::string(data_uri(input))));
    }
    if !request.reference_images.is_empty() {
        fields.push((
            "image_urls",
            Json::Array(
                request
                    .reference_images
                    .iter()
                    .map(|image| Json::string(data_uri(image)))
                    .collect(),
            ),
        ));
    }
    if let Some(video) = &request.input_video {
        fields.push((
            "video_url",
            Json::string(encoded_uri(&video.mime, &video.bytes)),
        ));
    }
    if let Some(audio) = &request.audio {
        fields.push((
            "audio_url",
            Json::string(encoded_uri(&audio.mime, &audio.bytes)),
        ));
    }
}

fn encoded_uri(mime: &str, bytes: &[u8]) -> String {
    format!(
        "data:{mime};base64,{}",
        crate::provider::image::encode_base64(bytes)
    )
}

fn push_controls(fields: &mut Vec<(&str, Json)>, request: &GenerationRequest) {
    if let Some(duration) = request.duration_s {
        fields.push(("duration", Json::from(duration)));
    }
    if let Some(resolution) = &request.resolution {
        fields.push(("resolution", Json::string(resolution)));
    }
    if let Some(aspect) = &request.aspect_ratio {
        fields.push(("aspect_ratio", Json::string(aspect)));
    }
    if let Some(voice) = &request.voice {
        fields.push(("voice", Json::string(voice)));
    }
    if let Some(language) = &request.language {
        fields.push(("language", Json::string(language)));
    }
    if let Some(seed) = request.seed {
        fields.push(("seed", Json::from(seed)));
    }
    if let Some(instrumental) = request.instrumental {
        fields.push(("force_instrumental", Json::from(instrumental)));
    }
}

fn output_from_result(result: &Json, request_id: &str) -> Result<PollOutcome, GenError> {
    let body = result.get("response").unwrap_or(result);
    let usage = body.get("usage").cloned().unwrap_or(Json::Null);
    let text = body
        .get("text")
        .or_else(|| body.get("transcription"))
        .or_else(|| body.get("result"))
        .and_then(Json::as_str);
    let url = find_url(body);
    let inline = find_inline(body);
    let output = if let Some(text) = text {
        ProviderOutput {
            text: Some(text.to_string()),
            usage,
            ..ProviderOutput::default()
        }
    } else if let Some(url) = url {
        ProviderOutput {
            mime_hint: infer_mime(&url, body),
            download_url: Some(url),
            usage,
            ..ProviderOutput::default()
        }
    } else if let Some(b64) = inline {
        ProviderOutput {
            inline_base64: Some(b64),
            usage,
            ..ProviderOutput::default()
        }
    } else {
        return Ok(PollOutcome::Failed {
            code: "generation_missing_output".to_string(),
            message: "fal result contained no recognized media output".to_string(),
            retryable: false,
        });
    };
    Ok(PollOutcome::Completed(ProviderOutput {
        provider_job_id: Some(request_id.to_string()),
        ..output
    }))
}
