//! Runway API adapter: Gen-4 text-to-image, image/video-to-video tasks and
//! text-to-speech through the `/v1/tasks` lifecycle.

use crate::json::Json;

use super::http::{data_uri, download, encode_path_segment, error_detail, json_request};
use super::{
    AdapterContext, MediaAdapter, PollOutcome, ProviderOutput, RemoteHandle, SubmitOutcome,
};
use crate::media::generation::error::GenError;
use crate::media::generation::types::{GenerationRequest, Operation};

const RUNWAY_VERSION: &str = "2024-11-06";

pub struct RunwayAdapter;

fn base<'a>(ctx: &'a AdapterContext<'_>) -> &'a str {
    &ctx.base_url
}

fn headers(ctx: &AdapterContext<'_>) -> Vec<(String, String)> {
    let mut out = vec![
        ("Content-Type".to_string(), "application/json".to_string()),
        ("X-Runway-Version".to_string(), RUNWAY_VERSION.to_string()),
    ];
    if !ctx.api_key.is_empty() {
        out.push((
            "Authorization".to_string(),
            format!("Bearer {}", ctx.api_key),
        ));
    }
    out
}

fn ratio(request: &GenerationRequest) -> &'static str {
    match request.aspect_ratio.as_deref() {
        Some("9:16") | Some("3:4") => "1080:1920",
        Some("1:1") => "1080:1080",
        Some("4:3") => "1440:1080",
        _ => "1920:1080",
    }
}

impl MediaAdapter for RunwayAdapter {
    fn id(&self) -> &'static str {
        "runway"
    }

    fn check(&self, _ctx: &AdapterContext<'_>) -> Result<Json, GenError> {
        Err(GenError::new(
            409,
            "verification_required",
            "Runway has no verified read-only credential check endpoint; an explicit billable smoke test is required",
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
        let id = reply
            .get("id")
            .and_then(Json::as_str)
            .ok_or_else(|| {
                GenError::new(
                    502,
                    "provider_invalid_response",
                    "Runway task reply has no id",
                )
            })?
            .to_string();
        let status_url = format!("{}/tasks/{}", base(ctx), encode_path_segment(&id));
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
                        .unwrap_or("PENDING"),
                ),
            )]),
        }))
    }

    fn poll(
        &self,
        handle: &RemoteHandle,
        request: &GenerationRequest,
        ctx: &AdapterContext<'_>,
    ) -> Result<PollOutcome, GenError> {
        let url = handle.status_url.clone().unwrap_or_else(|| {
            format!(
                "{}/tasks/{}",
                base(ctx),
                encode_path_segment(&handle.remote_id)
            )
        });
        let (_, _, reply) = json_request(ctx, "GET", &url, headers(ctx), None)?;
        interpret_runway_poll(&reply, handle, request.operation)
    }

    fn cancel(&self, handle: &RemoteHandle, ctx: &AdapterContext<'_>) -> Result<(), GenError> {
        let url = handle.cancel_url.clone().unwrap_or_else(|| {
            format!(
                "{}/tasks/{}",
                base(ctx),
                encode_path_segment(&handle.remote_id)
            )
        });
        let (status, response_headers, bytes) =
            super::http::raw_request(ctx, "DELETE", &url, headers(ctx), Vec::new())?;
        if !(200..300).contains(&status) {
            return Err(crate::media::generation::error::map_status(
                status,
                "Runway",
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
                "Runway output has no download URL",
            )
        })?;
        download(ctx, url, Vec::new())
    }
}

fn interpret_runway_poll(
    reply: &Json,
    handle: &RemoteHandle,
    operation: Operation,
) -> Result<PollOutcome, GenError> {
    let status = reply
        .get("status")
        .and_then(Json::as_str)
        .unwrap_or("PENDING")
        .to_ascii_uppercase();
    match status.as_str() {
        "SUCCEEDED" => succeeded_runway(reply, handle, operation),
        "FAILED" | "CANCELLED" | "CANCELED" => Ok(PollOutcome::Failed {
            code: "provider_generation_failed".to_string(),
            message: reply
                .get("failure")
                .and_then(error_detail)
                .or_else(|| {
                    reply
                        .get("failureCode")
                        .and_then(Json::as_str)
                        .map(str::to_string)
                })
                .unwrap_or_else(|| format!("Runway task ended {status}")),
            retryable: false,
        }),
        "RUNNING" | "THROTTLED" => Ok(PollOutcome::Running {
            progress: reply.get("progress").and_then(Json::as_f64),
        }),
        _ => Ok(PollOutcome::Pending {
            progress: reply.get("progress").and_then(Json::as_f64),
        }),
    }
}

fn succeeded_runway(
    reply: &Json,
    handle: &RemoteHandle,
    operation: Operation,
) -> Result<PollOutcome, GenError> {
    let output = reply.get("output").unwrap_or(reply);
    let url = output
        .as_array()
        .and_then(|items| items.first())
        .and_then(Json::as_str)
        .or_else(|| output.as_str())
        .or_else(|| reply.get("output_url").and_then(Json::as_str))
        .ok_or_else(|| {
            GenError::new(
                502,
                "generation_missing_output",
                "Runway task has no output URL",
            )
        })?
        .to_string();
    Ok(PollOutcome::Completed(ProviderOutput {
        download_url: Some(url),
        mime_hint: Some(default_mime(operation).to_string()),
        provider_job_id: Some(handle.remote_id.clone()),
        usage: reply.get("usage").cloned().unwrap_or(Json::Null),
        ..ProviderOutput::default()
    }))
}

fn submit_body(request: &GenerationRequest) -> Result<(&'static str, Json), GenError> {
    let model = request
        .model
        .as_deref()
        .ok_or_else(|| GenError::invalid("model_required", "model is required"))?;
    match request.operation {
        Operation::ImageGenerate => Ok(("text_to_image", image_body(request, model))),
        Operation::VideoImageToVideo => Ok(("image_to_video", i2v_body(request, model)?)),
        Operation::VideoEdit => Ok(("video_to_video", edit_body(request, model)?)),
        Operation::Speak => Ok(("text_to_speech", speech_body(request, model))),
        other => Err(GenError::invalid(
            "operation_not_supported",
            format!("Runway adapter does not handle {}", other.as_str()),
        )),
    }
}

fn image_body(request: &GenerationRequest, model: &str) -> Json {
    let mut fields = vec![
        ("model", Json::string(model)),
        ("promptText", Json::string(&request.prompt)),
        ("ratio", Json::string(ratio(request))),
    ];
    if let Some(reference) = request.reference_images.first() {
        fields.push((
            "referenceImages",
            Json::Array(vec![Json::object(vec![(
                "uri",
                Json::string(data_uri(reference)),
            )])]),
        ));
    }
    if let Some(seed) = request.seed {
        fields.push(("seed", Json::from(seed)));
    }
    Json::object(fields)
}

fn i2v_body(request: &GenerationRequest, model: &str) -> Result<Json, GenError> {
    let image = request
        .input_image
        .as_ref()
        .or(request.first_frame.as_ref())
        .ok_or_else(|| {
            GenError::invalid(
                "image_required",
                "Runway image-to-video needs input_image or first_frame",
            )
        })?;
    Ok(Json::object(vec![
        ("model", Json::string(model)),
        ("promptImage", Json::string(data_uri(image))),
        ("promptText", Json::string(&request.prompt)),
        ("ratio", Json::string(ratio(request))),
        ("duration", Json::from(request.duration_s.unwrap_or(5))),
    ]))
}

fn edit_body(request: &GenerationRequest, model: &str) -> Result<Json, GenError> {
    let video = request.input_video.as_ref().ok_or_else(|| {
        GenError::invalid(
            "input_video_required",
            "Runway video edit needs input_video",
        )
    })?;
    Ok(Json::object(vec![
        ("model", Json::string(model)),
        (
            "promptVideo",
            Json::string(format!(
                "data:{};base64,{}",
                video.mime,
                crate::provider::image::encode_base64(&video.bytes)
            )),
        ),
        ("promptText", Json::string(&request.prompt)),
    ]))
}

fn speech_body(request: &GenerationRequest, model: &str) -> Json {
    let voice = request.voice.as_deref().unwrap_or("Maya");
    Json::object(vec![
        ("model", Json::string(model)),
        ("promptText", Json::string(&request.prompt)),
        (
            "voice",
            Json::object(vec![("presetId", Json::string(voice))]),
        ),
    ])
}

fn default_mime(operation: Operation) -> &'static str {
    match operation {
        Operation::ImageGenerate => "image/png",
        Operation::Speak => "audio/mpeg",
        _ => "video/mp4",
    }
}
