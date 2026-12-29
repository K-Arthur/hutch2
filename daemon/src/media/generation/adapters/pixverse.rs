//! PixVerse OpenAPI v2 adapter: text-to-video and image-to-video jobs with
//! `API-KEY` / `Ai-trace-id` headers and status polling.

use crate::json::Json;

use super::http::{data_uri, download, encode_path_segment, error_detail, json_request};
use super::{
    AdapterContext, MediaAdapter, PollOutcome, ProviderOutput, RemoteHandle, SubmitOutcome,
};
use crate::media::generation::error::GenError;
use crate::media::generation::types::{GenerationRequest, Operation};

pub struct PixverseAdapter;

fn base<'a>(ctx: &'a AdapterContext<'_>) -> &'a str {
    &ctx.base_url
}

fn headers(ctx: &AdapterContext<'_>) -> Vec<(String, String)> {
    let mut out = vec![("Content-Type".to_string(), "application/json".to_string())];
    if !ctx.api_key.is_empty() {
        out.push(("API-KEY".to_string(), ctx.api_key.clone()));
    }
    let trace = format!("hutch-{:x}-{}", crate::time::unix_millis(), ctx.provider.id);
    out.push(("Ai-trace-id".to_string(), trace));
    out
}

fn quality(request: &GenerationRequest) -> &'static str {
    match request.resolution.as_deref() {
        Some("360p") => "360p",
        Some("480p") => "480p",
        Some("540p") => "540p",
        Some("720p") => "720p",
        Some("1080p") => "1080p",
        _ => "540p",
    }
}

fn submit_body(request: &GenerationRequest) -> Result<(&'static str, Json), GenError> {
    let model = request
        .model
        .as_deref()
        .ok_or_else(|| GenError::invalid("model_required", "model is required"))?;
    let mut fields = vec![
        (
            "aspect_ratio",
            Json::string(request.aspect_ratio.as_deref().unwrap_or("16:9")),
        ),
        ("duration", Json::from(request.duration_s.unwrap_or(5))),
        ("model", Json::string(model)),
        ("prompt", Json::string(&request.prompt)),
        ("quality", Json::string(quality(request))),
    ];
    if let Some(seed) = request.seed {
        fields.push(("seed", Json::from(seed)));
    }
    match request.operation {
        Operation::VideoTextToVideo => Ok(("video/text/generate", Json::object(fields))),
        Operation::VideoImageToVideo => {
            let image = request
                .input_image
                .as_ref()
                .or(request.first_frame.as_ref())
                .ok_or_else(|| {
                    GenError::invalid(
                        "image_required",
                        "PixVerse image-to-video needs input_image or first_frame",
                    )
                })?;
            fields.push(("image_url", Json::string(data_uri(image))));
            Ok(("video/image/generate", Json::object(fields)))
        }
        other => Err(GenError::invalid(
            "operation_not_supported",
            format!("PixVerse adapter does not handle {}", other.as_str()),
        )),
    }
}

fn interpret_status(reply: &Json, handle: &RemoteHandle) -> PollOutcome {
    let resp = reply.get("Resp").unwrap_or(reply);
    let status_text = resp
        .get("status")
        .and_then(Json::as_str)
        .map(str::to_ascii_lowercase);
    let status_num = resp.get("status").and_then(Json::as_i64);
    let failed = status_text
        .as_deref()
        .is_some_and(|text| matches!(text, "failed" | "error"))
        || matches!(status_num, Some(4 | 6 | 8));
    if failed {
        return PollOutcome::Failed {
            code: "provider_generation_failed".to_string(),
            message: resp
                .get("status_msg")
                .or_else(|| resp.get("error"))
                .and_then(error_detail)
                .unwrap_or_else(|| "PixVerse video generation failed".to_string()),
            retryable: false,
        };
    }
    if let Some(url) = resp
        .get("video_url")
        .or_else(|| resp.get("url"))
        .or_else(|| reply.get("video_url"))
        .and_then(Json::as_str)
        .filter(|value| !value.is_empty())
    {
        return PollOutcome::Completed(ProviderOutput {
            download_url: Some(url.to_string()),
            mime_hint: Some("video/mp4".to_string()),
            provider_job_id: Some(handle.remote_id.clone()),
            duration_s: resp.get("duration").and_then(Json::as_f64),
            usage: resp.clone(),
            ..ProviderOutput::default()
        });
    }
    let done = status_text
        .as_deref()
        .is_some_and(|text| matches!(text, "success" | "succeeded" | "completed"))
        || matches!(status_num, Some(3 | 7));
    if done {
        return PollOutcome::Failed {
            code: "generation_missing_output".to_string(),
            message: "PixVerse reported success without a video_url".to_string(),
            retryable: false,
        };
    }
    let running = status_text.is_some() || matches!(status_num, Some(2 | 5));
    let progress = resp.get("progress").and_then(Json::as_f64);
    if running {
        PollOutcome::Running { progress }
    } else {
        PollOutcome::Pending { progress }
    }
}

fn error_from_reply(reply: &Json, provider: &str) -> Option<GenError> {
    let code = reply
        .get("ErrCode")
        .or_else(|| reply.get("code"))
        .and_then(Json::as_i64);
    if code.is_some_and(|value| value != 0) {
        let message = reply
            .get("ErrMsg")
            .or_else(|| reply.get("Msg"))
            .or_else(|| reply.get("message"))
            .and_then(Json::as_str)
            .map(str::to_string)
            .or_else(|| reply.get("error").and_then(error_detail))
            .unwrap_or_else(|| format!("{provider} returned error code {code:?}"));
        return Some(GenError::new(
            502,
            "provider_generation_failed",
            format!("{provider}: {message}"),
        ));
    }
    None
}

impl MediaAdapter for PixverseAdapter {
    fn id(&self) -> &'static str {
        "pixverse"
    }

    fn check(&self, _ctx: &AdapterContext<'_>) -> Result<Json, GenError> {
        Err(GenError::new(
            409,
            "verification_required",
            "PixVerse has no verified read-only credential check endpoint; an explicit billable smoke test is required",
        ))
    }

    fn submit(
        &self,
        request: &GenerationRequest,
        ctx: &AdapterContext<'_>,
    ) -> Result<SubmitOutcome, GenError> {
        let (path, body) = submit_body(request)?;
        let url = format!("{}/{}", base(ctx), path);
        let (_, _, reply) = json_request(ctx, "POST", &url, headers(ctx), Some(&body))?;
        if let Some(error) = error_from_reply(&reply, "PixVerse") {
            return Err(error);
        }
        let resp = reply.get("Resp").unwrap_or(&reply);
        let video_id = reply
            .get("video_id")
            .or_else(|| resp.get("video_id"))
            .or_else(|| resp.get("id"))
            .and_then(Json::as_str)
            .ok_or_else(|| {
                GenError::new(
                    502,
                    "provider_invalid_response",
                    "PixVerse reply has no video_id",
                )
            })?
            .to_string();
        Ok(SubmitOutcome::Pending(RemoteHandle {
            status_url: Some(format!(
                "{}/video/status/{}",
                base(ctx),
                encode_path_segment(&video_id)
            )),
            cancel_url: None,
            remote_id: video_id,
            state: Json::object(vec![("provider_state", Json::string("submitted"))]),
        }))
    }

    fn poll(
        &self,
        handle: &RemoteHandle,
        _request: &GenerationRequest,
        ctx: &AdapterContext<'_>,
    ) -> Result<PollOutcome, GenError> {
        let url = handle.status_url.clone().unwrap_or_else(|| {
            format!(
                "{}/video/status/{}",
                base(ctx),
                encode_path_segment(&handle.remote_id)
            )
        });
        let (_, _, reply) = json_request(ctx, "GET", &url, headers(ctx), None)?;
        if let Some(error) = error_from_reply(&reply, "PixVerse") {
            return Ok(PollOutcome::Failed {
                code: error.code,
                message: error.message,
                retryable: false,
            });
        }
        Ok(interpret_status(&reply, handle))
    }

    fn cancel(&self, _handle: &RemoteHandle, _ctx: &AdapterContext<'_>) -> Result<(), GenError> {
        Err(GenError::new(
            409,
            "cancel_not_supported",
            "PixVerse has no verified cancellation endpoint; the remote video job continues",
        ))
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
                "PixVerse output has no download URL",
            )
        })?;
        download(ctx, url, Vec::new())
    }
}
