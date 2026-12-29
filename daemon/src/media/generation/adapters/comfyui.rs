//! ComfyUI adapter: local/custom server probe, API-format workflow validation,
//! `/prompt` execution, `/history` polling, `/view` output retrieval and
//! best-effort interruption.

use crate::json::Json;

use super::comfyui_workflow::{is_output_node_class, validate_workflow};
use super::http::{bearer, encode_query, json_request};
use super::{
    AdapterContext, MediaAdapter, PollOutcome, ProviderOutput, RemoteHandle, SubmitOutcome,
};
use crate::media::generation::error::GenError;
use crate::media::generation::types::{GenerationRequest, Operation};

pub struct ComfyUiAdapter;

fn base<'a>(ctx: &'a AdapterContext<'_>) -> &'a str {
    &ctx.base_url
}

fn headers(ctx: &AdapterContext<'_>) -> Vec<(String, String)> {
    let mut out = vec![("Content-Type".to_string(), "application/json".to_string())];
    out.extend(bearer(&ctx.api_key));
    out
}

fn auth_only(ctx: &AdapterContext<'_>) -> Vec<(String, String)> {
    bearer(&ctx.api_key)
}

impl MediaAdapter for ComfyUiAdapter {
    fn id(&self) -> &'static str {
        "comfyui"
    }

    fn check(&self, ctx: &AdapterContext<'_>) -> Result<Json, GenError> {
        let stats_url = format!("{}/system_stats", base(ctx));
        let (_, _, stats) = json_request(ctx, "GET", &stats_url, auth_only(ctx), None)?;
        let info_url = format!("{}/object_info", base(ctx));
        let (_, _, info) = json_request(ctx, "GET", &info_url, auth_only(ctx), None)?;
        let nodes = info.as_object().map(<[(String, Json)]>::len).unwrap_or(0);
        if nodes == 0 {
            return Err(GenError::new(
                502,
                "comfyui_no_nodes",
                "ComfyUI /object_info returned no installed nodes",
            ));
        }
        let system = stats.get("system").unwrap_or(&stats);
        let version = system
            .get("comfyui_version")
            .or_else(|| system.get("version"))
            .and_then(Json::as_str)
            .map(str::to_string);
        let has_image_output = info
            .as_object()
            .is_some_and(|entries| entries.iter().any(|(name, _)| is_output_node_class(name)));
        if !has_image_output {
            return Err(GenError::new(
                502,
                "comfyui_missing_output_nodes",
                "ComfyUI has no installed output node class (SaveImage, SaveAudio, SaveVideo or similar)",
            ));
        }
        Ok(Json::object(vec![
            ("provider", Json::string("comfyui")),
            ("version", Json::from(version)),
            ("nodes", Json::from(nodes)),
            ("output_nodes", Json::from(has_image_output)),
        ]))
    }

    fn submit(
        &self,
        request: &GenerationRequest,
        ctx: &AdapterContext<'_>,
    ) -> Result<SubmitOutcome, GenError> {
        let body = prompt_body(request)?;
        let url = format!("{}/prompt", base(ctx));
        let (_, _, reply) = json_request(ctx, "POST", &url, headers(ctx), Some(&body))?;
        if let Some(errors) = reply.get("node_errors")
            && errors
                .as_object()
                .is_some_and(|entries| !entries.is_empty())
        {
            let detail: String = errors.to_string().chars().take(300).collect();
            return Err(GenError::invalid(
                "comfyui_workflow_invalid",
                format!("ComfyUI rejected workflow nodes: {detail}"),
            ));
        }
        let prompt_id = reply
            .get("prompt_id")
            .and_then(Json::as_str)
            .ok_or_else(|| {
                GenError::new(
                    502,
                    "provider_invalid_response",
                    "ComfyUI /prompt reply missing prompt_id",
                )
            })?
            .to_string();
        Ok(SubmitOutcome::Pending(RemoteHandle {
            status_url: Some(format!(
                "{}/history/{}",
                base(ctx),
                encode_query(&prompt_id)
            )),
            cancel_url: Some(format!("{}/interrupt", base(ctx))),
            remote_id: prompt_id,
            state: Json::object(vec![(
                "queue_number",
                Json::from(reply.get("number").and_then(Json::as_u64)),
            )]),
        }))
    }

    fn poll(
        &self,
        handle: &RemoteHandle,
        _request: &GenerationRequest,
        ctx: &AdapterContext<'_>,
    ) -> Result<PollOutcome, GenError> {
        let url = handle.status_url.clone().unwrap_or_else(|| {
            format!("{}/history/{}", base(ctx), encode_query(&handle.remote_id))
        });
        let (_, _, reply) = json_request(ctx, "GET", &url, auth_only(ctx), None)?;
        let Some(entry) = reply
            .get(&handle.remote_id)
            .filter(|item| matches!(item, Json::Object(_)))
        else {
            return Ok(PollOutcome::Pending { progress: None });
        };
        Ok(interpret_history(entry, handle, ctx))
    }

    fn cancel(&self, handle: &RemoteHandle, ctx: &AdapterContext<'_>) -> Result<(), GenError> {
        let interrupt = format!("{}/interrupt", base(ctx));
        let _ = json_request(
            ctx,
            "POST",
            &interrupt,
            headers(ctx),
            Some(&Json::object(vec![])),
        );
        let queue = format!("{}/queue", base(ctx));
        let body = Json::object(vec![(
            "delete",
            Json::Array(vec![Json::string(&handle.remote_id)]),
        )]);
        let _ = json_request(ctx, "POST", &queue, headers(ctx), Some(&body));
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
                "ComfyUI output has no view URL",
            )
        })?;
        let (status, response_headers, bytes) =
            super::http::raw_request(ctx, "GET", url, auth_only(ctx), Vec::new())?;
        if !(200..300).contains(&status) {
            return Err(crate::media::generation::error::map_status(
                status,
                "ComfyUI",
                &String::from_utf8_lossy(&bytes),
                &response_headers,
            ));
        }
        if bytes.len() as u64 > ctx.max_download_bytes {
            return Err(GenError::new(
                413,
                "generation_output_too_large",
                "ComfyUI output is too large",
            ));
        }
        if bytes.is_empty() {
            return Err(GenError::new(
                502,
                "generation_output_empty",
                "ComfyUI returned empty output",
            ));
        }
        Ok(bytes)
    }
}

fn prompt_body(request: &GenerationRequest) -> Result<Json, GenError> {
    if !matches!(
        request.operation,
        Operation::ImageGenerate
            | Operation::ImageEdit
            | Operation::ImageVariations
            | Operation::VideoTextToVideo
            | Operation::VideoImageToVideo
            | Operation::VideoExtend
            | Operation::VideoEdit
            | Operation::Speak
            | Operation::Transcribe
            | Operation::MusicGenerate
    ) {
        return Err(GenError::invalid(
            "operation_not_supported",
            format!(
                "ComfyUI adapter does not handle {}",
                request.operation.as_str()
            ),
        ));
    }
    let workflow = request.workflow.as_ref().ok_or_else(|| {
        GenError::invalid(
            "workflow_required",
            "ComfyUI generation needs a workflow object",
        )
    })?;
    validate_workflow(workflow)?;
    Ok(Json::object(vec![
        ("prompt", workflow.clone()),
        ("client_id", Json::string("hutch-daemon")),
    ]))
}

fn interpret_history(entry: &Json, handle: &RemoteHandle, ctx: &AdapterContext<'_>) -> PollOutcome {
    if let Some(status) = entry.get("status") {
        let completed = status
            .get("completed")
            .and_then(Json::as_bool)
            .unwrap_or(false);
        let status_str = status
            .get("status_str")
            .and_then(Json::as_str)
            .unwrap_or("");
        if status_str.eq_ignore_ascii_case("error") {
            return PollOutcome::Failed {
                code: "comfyui_execution_failed".to_string(),
                message: status
                    .get("messages")
                    .map(|value| value.to_string().chars().take(240).collect())
                    .unwrap_or_else(|| "ComfyUI execution failed".to_string()),
                retryable: false,
            };
        }
        if !completed {
            return PollOutcome::Running { progress: None };
        }
    }
    let outputs = entry.get("outputs").unwrap_or(&Json::Null);
    if let Some(file) = find_output_file(outputs) {
        let mime = mime_for_filename(&file.filename);
        let url = format!(
            "{}/view?filename={}&subfolder={}&type={}",
            base(ctx),
            encode_query(&file.filename),
            encode_query(&file.subfolder),
            encode_query(&file.kind)
        );
        return PollOutcome::Completed(ProviderOutput {
            download_url: Some(url),
            mime_hint: mime.map(str::to_string),
            provider_job_id: Some(handle.remote_id.clone()),
            ..ProviderOutput::default()
        });
    }
    if outputs.as_object().is_some_and(|items| !items.is_empty()) {
        return PollOutcome::Failed {
            code: "generation_missing_output".to_string(),
            message: "ComfyUI finished without an image, video or audio output file".to_string(),
            retryable: false,
        };
    }
    PollOutcome::Running { progress: None }
}

struct ComfyFile {
    filename: String,
    subfolder: String,
    kind: String,
}

fn find_output_file(outputs: &Json) -> Option<ComfyFile> {
    let entries = outputs.as_object()?;
    for (_, node_outputs) in entries {
        for key in ["images", "gifs", "videos", "audio"] {
            if let Some(items) = node_outputs.get(key).and_then(Json::as_array) {
                for item in items {
                    if let Some(filename) = item.get("filename").and_then(Json::as_str)
                        && !filename.is_empty()
                        && !filename.contains("..")
                        && !filename.contains('/')
                        && !filename.contains('\\')
                    {
                        return Some(ComfyFile {
                            filename: filename.to_string(),
                            subfolder: item
                                .get("subfolder")
                                .and_then(Json::as_str)
                                .unwrap_or("")
                                .to_string(),
                            kind: item
                                .get("type")
                                .and_then(Json::as_str)
                                .unwrap_or("output")
                                .to_string(),
                        });
                    }
                }
            }
        }
    }
    None
}

fn mime_for_filename(filename: &str) -> Option<&'static str> {
    let lower = filename.to_ascii_lowercase();
    if lower.ends_with(".png") {
        Some("image/png")
    } else if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
        Some("image/jpeg")
    } else if lower.ends_with(".webp") {
        Some("image/webp")
    } else if lower.ends_with(".mp4") || lower.ends_with(".mov") {
        Some("video/mp4")
    } else if lower.ends_with(".webm") {
        Some("video/webm")
    } else if lower.ends_with(".gif") {
        Some("image/gif")
    } else if lower.ends_with(".mp3") {
        Some("audio/mpeg")
    } else if lower.ends_with(".wav") {
        Some("audio/wav")
    } else if lower.ends_with(".flac") {
        Some("audio/flac")
    } else if lower.ends_with(".ogg") {
        Some("audio/ogg")
    } else {
        None
    }
}
