//! Google Gemini media adapter: Gemini image generation/edit/understanding,
//! Veo video jobs, Gemini TTS and audio transcription over the native v1beta
//! API with `x-goog-api-key` authentication.

use crate::json::Json;

use super::google_image::{image_edit, image_generate, image_understand};
use super::google_media::{
    speech, transcribe, video_bytes, video_submit, video_understand, video_uri,
};
use super::http::{download, error_detail, json_request};
use super::{
    AdapterContext, MediaAdapter, PollOutcome, ProviderOutput, RemoteHandle, SubmitOutcome,
};
use crate::media::generation::error::GenError;
use crate::media::generation::types::{GenerationRequest, Operation};

pub struct GoogleAdapter;

pub(super) fn base<'a>(ctx: &'a AdapterContext<'_>) -> &'a str {
    &ctx.base_url
}

pub(super) fn headers(ctx: &AdapterContext<'_>) -> Vec<(String, String)> {
    let mut out = vec![("Content-Type".to_string(), "application/json".to_string())];
    if !ctx.api_key.is_empty() {
        out.push(("x-goog-api-key".to_string(), ctx.api_key.clone()));
    }
    out
}

pub(super) fn model_path(model: &str) -> String {
    let trimmed = model.trim();
    if trimmed.starts_with("models/") {
        trimmed.to_string()
    } else {
        format!("models/{trimmed}")
    }
}

impl MediaAdapter for GoogleAdapter {
    fn id(&self) -> &'static str {
        "google-media"
    }

    fn check(&self, ctx: &AdapterContext<'_>) -> Result<Json, GenError> {
        let url = format!("{}/models?pageSize=1", base(ctx));
        let (_, _, reply) = json_request(ctx, "GET", &url, headers(ctx), None)?;
        let count = reply
            .get("models")
            .and_then(Json::as_array)
            .map(<[Json]>::len)
            .unwrap_or(0);
        Ok(Json::object(vec![
            ("provider", Json::string("google-media")),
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
            Operation::ImageUnderstand => image_understand(request, ctx),
            Operation::VideoTextToVideo | Operation::VideoImageToVideo => {
                video_submit(request, ctx)
            }
            Operation::VideoUnderstand => video_understand(request, ctx),
            Operation::Speak => speech(request, ctx),
            Operation::Transcribe | Operation::SpeechRecognize => transcribe(request, ctx),
            other => Err(GenError::invalid(
                "operation_not_supported",
                format!("Google adapter does not handle {}", other.as_str()),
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
            .unwrap_or_else(|| format!("{}/{}", base(ctx), handle.remote_id));
        let (_, _, reply) = json_request(ctx, "GET", &url, headers(ctx), None)?;
        if reply
            .get("error")
            .is_some_and(|error| !matches!(error, Json::Null))
        {
            return Ok(PollOutcome::Failed {
                code: "provider_generation_failed".to_string(),
                message: reply
                    .get("error")
                    .and_then(error_detail)
                    .unwrap_or_else(|| "Google video job failed".to_string()),
                retryable: false,
            });
        }
        if reply.get("done").and_then(Json::as_bool) != Some(true) {
            let progress = reply
                .get("metadata")
                .and_then(|meta| meta.get("progressPercent"))
                .and_then(Json::as_f64);
            return Ok(PollOutcome::Running { progress });
        }
        let response = reply.get("response").unwrap_or(&reply);
        if let Some(url) = video_uri(response) {
            return Ok(PollOutcome::Completed(ProviderOutput {
                download_url: Some(url),
                mime_hint: Some("video/mp4".to_string()),
                provider_job_id: Some(handle.remote_id.clone()),
                usage: response.get("usageMetadata").cloned().unwrap_or(Json::Null),
                ..ProviderOutput::default()
            }));
        }
        if let Some(bytes) = video_bytes(response) {
            return Ok(PollOutcome::Completed(ProviderOutput {
                inline_bytes: Some(bytes),
                mime_hint: Some("video/mp4".to_string()),
                provider_job_id: Some(handle.remote_id.clone()),
                ..ProviderOutput::default()
            }));
        }
        Ok(PollOutcome::Failed {
            code: "generation_missing_output".to_string(),
            message: "Google video operation completed without a video".to_string(),
            retryable: false,
        })
    }

    fn cancel(&self, handle: &RemoteHandle, ctx: &AdapterContext<'_>) -> Result<(), GenError> {
        let url = handle
            .cancel_url
            .clone()
            .unwrap_or_else(|| format!("{}/{}", base(ctx), handle.remote_id));
        let (status, response_headers, bytes) =
            super::http::raw_request(ctx, "DELETE", &url, headers(ctx), Vec::new())?;
        if !(200..300).contains(&status) {
            return Err(crate::media::generation::error::map_status(
                status,
                "Google",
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
                "Google output has no download URL",
            )
        })?;
        download(ctx, url, headers(ctx))
    }
}

pub(super) fn generate_content(
    ctx: &AdapterContext<'_>,
    model: &str,
    body: &Json,
) -> Result<Json, GenError> {
    let url = format!("{}/{}:generateContent", base(ctx), model_path(model));
    let (_, _, reply) = json_request(ctx, "POST", &url, headers(ctx), Some(body))?;
    Ok(reply)
}

pub(super) fn first_part(reply: &Json) -> Option<&Json> {
    reply
        .get("candidates")
        .and_then(Json::as_array)
        .and_then(|items| items.first())
        .and_then(|candidate| candidate.get("content"))
        .and_then(|content| content.get("parts"))
        .and_then(Json::as_array)
        .and_then(|parts| parts.first())
}

pub(super) fn part_inline(part: &Json) -> Option<(String, String)> {
    let inline = part.get("inlineData").or_else(|| part.get("inline_data"))?;
    let mime = inline
        .get("mimeType")
        .or_else(|| inline.get("mime_type"))
        .and_then(Json::as_str)?
        .to_string();
    let data = inline.get("data").and_then(Json::as_str)?.to_string();
    Some((mime, data))
}

pub(super) fn reply_text(reply: &Json) -> String {
    reply
        .get("candidates")
        .and_then(Json::as_array)
        .and_then(|items| items.first())
        .and_then(|candidate| candidate.get("content"))
        .and_then(|content| content.get("parts"))
        .and_then(Json::as_array)
        .map(|parts| {
            parts
                .iter()
                .filter_map(|part| part.get("text").and_then(Json::as_str))
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default()
}
