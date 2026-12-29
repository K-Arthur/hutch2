//! MiniMax media adapter: image generation, Hailuo video tasks and file
//! retrieval, t2a_v2 speech and music_generation.

use crate::json::Json;

use super::http::{bearer, data_uri, download, encode_query, error_detail, json_request};
use super::minimax_audio::{music, speech};
use super::{
    AdapterContext, MediaAdapter, PollOutcome, ProviderOutput, RemoteHandle, SubmitOutcome,
};
use crate::media::generation::error::GenError;
use crate::media::generation::types::{GenerationRequest, Operation};

pub struct MiniMaxAdapter;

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

impl MediaAdapter for MiniMaxAdapter {
    fn id(&self) -> &'static str {
        "minimax-media"
    }

    fn check(&self, _ctx: &AdapterContext<'_>) -> Result<Json, GenError> {
        Err(GenError::new(
            409,
            "verification_required",
            "MiniMax has no verified read-only credential check endpoint; an explicit billable smoke test is required",
        ))
    }

    fn submit(
        &self,
        request: &GenerationRequest,
        ctx: &AdapterContext<'_>,
    ) -> Result<SubmitOutcome, GenError> {
        match request.operation {
            Operation::ImageGenerate => image_generate(request, ctx),
            Operation::VideoTextToVideo | Operation::VideoImageToVideo => {
                video_submit(request, ctx)
            }
            Operation::Speak => speech(request, ctx),
            Operation::MusicGenerate => music(request, ctx),
            other => Err(GenError::invalid(
                "operation_not_supported",
                format!("MiniMax adapter does not handle {}", other.as_str()),
            )),
        }
    }

    fn poll(
        &self,
        handle: &RemoteHandle,
        _request: &GenerationRequest,
        ctx: &AdapterContext<'_>,
    ) -> Result<PollOutcome, GenError> {
        let url = handle.status_url.clone().unwrap_or_else(|| {
            format!(
                "{}/query/video_generation?task_id={}",
                base(ctx),
                encode_query(&handle.remote_id)
            )
        });
        let (_, _, reply) = json_request(ctx, "GET", &url, headers(ctx), None)?;
        interpret_poll(&reply, handle, ctx)
    }

    fn cancel(&self, _handle: &RemoteHandle, _ctx: &AdapterContext<'_>) -> Result<(), GenError> {
        Err(GenError::new(
            409,
            "cancel_not_supported",
            "MiniMax video jobs have no verified cancellation endpoint; the remote task continues",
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
                "MiniMax output has no download URL",
            )
        })?;
        download(ctx, url, bearer(&ctx.api_key))
    }
}

fn interpret_poll(
    reply: &Json,
    handle: &RemoteHandle,
    ctx: &AdapterContext<'_>,
) -> Result<PollOutcome, GenError> {
    let status = reply
        .get("status")
        .and_then(Json::as_str)
        .unwrap_or("processing")
        .to_ascii_lowercase();
    match status.as_str() {
        "success" | "succeeded" | "completed" => completed_video(reply, handle, ctx),
        "fail" | "failed" | "error" => Ok(PollOutcome::Failed {
            code: "provider_generation_failed".to_string(),
            message: reply
                .get("error")
                .and_then(error_detail)
                .or_else(|| {
                    reply
                        .get("status_msg")
                        .and_then(Json::as_str)
                        .map(str::to_string)
                })
                .unwrap_or_else(|| "MiniMax video generation failed".to_string()),
            retryable: false,
        }),
        "processing" | "running" => Ok(PollOutcome::Running {
            progress: reply.get("progress").and_then(Json::as_f64),
        }),
        _ => Ok(PollOutcome::Pending {
            progress: reply.get("progress").and_then(Json::as_f64),
        }),
    }
}

fn completed_video(
    reply: &Json,
    handle: &RemoteHandle,
    ctx: &AdapterContext<'_>,
) -> Result<PollOutcome, GenError> {
    let url = if let Some(file_id) = reply.get("file_id").and_then(Json::as_str) {
        retrieve_file_url(ctx, file_id)?
    } else {
        reply
            .get("video_url")
            .or_else(|| reply.get("url"))
            .and_then(Json::as_str)
            .map(str::to_string)
            .ok_or_else(|| {
                GenError::new(
                    502,
                    "generation_missing_output",
                    "MiniMax task succeeded without file_id or video_url",
                )
            })?
    };
    Ok(PollOutcome::Completed(ProviderOutput {
        download_url: Some(url),
        mime_hint: Some("video/mp4".to_string()),
        provider_job_id: Some(handle.remote_id.clone()),
        usage: reply.clone(),
        ..ProviderOutput::default()
    }))
}

fn retrieve_file_url(ctx: &AdapterContext<'_>, file_id: &str) -> Result<String, GenError> {
    let url = format!(
        "{}/files/retrieve?file_id={}",
        base(ctx),
        encode_query(file_id)
    );
    let (_, _, reply) = json_request(ctx, "GET", &url, headers(ctx), None)?;
    let file = reply.get("file").unwrap_or(&reply);
    file.get("download_url")
        .or_else(|| file.get("file_url"))
        .or_else(|| file.get("url"))
        .or_else(|| reply.get("download_url"))
        .and_then(Json::as_str)
        .map(str::to_string)
        .ok_or_else(|| {
            GenError::new(
                502,
                "generation_missing_output",
                "MiniMax file retrieval returned no download URL",
            )
        })
}

fn image_generate(
    request: &GenerationRequest,
    ctx: &AdapterContext<'_>,
) -> Result<SubmitOutcome, GenError> {
    let model = request
        .model
        .as_deref()
        .ok_or_else(|| GenError::invalid("model_required", "model is required"))?;
    let mut fields = vec![
        ("model", Json::string(model)),
        ("prompt", Json::string(&request.prompt)),
        ("n", Json::from(1)),
        ("response_format", Json::string("base64")),
    ];
    if let Some(ratio) = &request.aspect_ratio {
        fields.push(("aspect_ratio", Json::string(ratio)));
    }
    if let Some(reference) = request.reference_images.first() {
        fields.push((
            "subject_reference",
            Json::Array(vec![Json::object(vec![
                ("type", Json::string("character")),
                ("image_file", Json::string(data_uri(reference))),
            ])]),
        ));
    }
    let url = format!("{}/image_generation", base(ctx));
    let (_, _, reply) = json_request(ctx, "POST", &url, headers(ctx), Some(&Json::object(fields)))?;
    let data = reply.get("data").unwrap_or(&reply);
    if let Some(items) = data.get("image_base64").and_then(Json::as_array)
        && let Some(first) = items.first().and_then(Json::as_str)
    {
        return Ok(SubmitOutcome::Completed(ProviderOutput {
            inline_base64: Some(super::http::strip_data_uri(first).to_string()),
            mime_hint: Some("image/png".to_string()),
            usage: reply.get("base_resp").cloned().unwrap_or(Json::Null),
            ..ProviderOutput::default()
        }));
    }
    if let Some(items) = data.get("image_urls").and_then(Json::as_array)
        && let Some(first) = items.first().and_then(Json::as_str)
    {
        return Ok(SubmitOutcome::Completed(ProviderOutput {
            download_url: Some(first.to_string()),
            mime_hint: Some("image/png".to_string()),
            ..ProviderOutput::default()
        }));
    }
    Err(GenError::new(
        502,
        "generation_missing_output",
        "MiniMax returned no image",
    ))
}

fn video_submit(
    request: &GenerationRequest,
    ctx: &AdapterContext<'_>,
) -> Result<SubmitOutcome, GenError> {
    let model = request
        .model
        .as_deref()
        .ok_or_else(|| GenError::invalid("model_required", "model is required"))?;
    let mut fields = vec![
        ("model", Json::string(model)),
        ("prompt", Json::string(&request.prompt)),
        ("prompt_optimizer", Json::from(true)),
    ];
    if let Some(duration) = request.duration_s {
        fields.push(("duration", Json::from(duration)));
    }
    if let Some(resolution) = &request.resolution {
        fields.push(("resolution", Json::string(resolution)));
    }
    if request.operation == Operation::VideoImageToVideo {
        let image = request
            .input_image
            .as_ref()
            .or(request.first_frame.as_ref())
            .ok_or_else(|| {
                GenError::invalid(
                    "image_required",
                    "MiniMax image-to-video needs input_image or first_frame",
                )
            })?;
        fields.push(("first_frame_image", Json::string(data_uri(image))));
    }
    let url = format!("{}/video_generation", base(ctx));
    let (_, _, reply) = json_request(ctx, "POST", &url, headers(ctx), Some(&Json::object(fields)))?;
    let task_id = reply
        .get("task_id")
        .and_then(Json::as_str)
        .ok_or_else(|| {
            GenError::new(
                502,
                "provider_invalid_response",
                "MiniMax video response has no task_id",
            )
        })?
        .to_string();
    let status_url = format!(
        "{}/query/video_generation?task_id={}",
        base(ctx),
        encode_query(&task_id)
    );
    Ok(SubmitOutcome::Pending(RemoteHandle {
        remote_id: task_id,
        status_url: Some(status_url),
        cancel_url: None,
        state: Json::object(vec![("provider_state", Json::string("submitted"))]),
    }))
}
