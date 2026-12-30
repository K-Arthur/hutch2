//! Generation request parsing and validation.

use std::path::Path;

use crate::json::Json;
use crate::media::RouteError;
use crate::media::providers;
use crate::media::providers::selection;
use crate::media::util::error;

use self::helpers::{bounded_optional, optional_bool, optional_str, optional_u64, required_str};
use self::inputs::{InputKind, load_optional_input, load_reference_images};
use super::{GenerationRequest, LocalInput, Operation};

mod helpers;
mod inputs;

const FIELDS: &[&str] = &[
    "provider",
    "account_id",
    "operation",
    "model",
    "prompt",
    "text",
    "duration_s",
    "resolution",
    "aspect_ratio",
    "voice",
    "language",
    "speakers",
    "diarize",
    "style",
    "instrumental",
    "vocal",
    "workflow",
    "input_image",
    "reference_images",
    "first_frame",
    "last_frame",
    "input_video",
    "audio",
    "seed",
    "confirm_billable",
    "idempotency_key",
];

pub fn parse_request(
    app_data: &Path,
    workspace: &Path,
    body: &Json,
) -> Result<GenerationRequest, RouteError> {
    check_fields(body)?;
    let (operation, provider) = resolve_target(app_data, body)?;
    let params = parse_parameters(body, provider, operation)?;
    let inputs = load_inputs(app_data, workspace, body)?;
    validate_inputs(operation, body)?;
    validate_controls(
        provider,
        operation,
        &inputs.reference_images,
        params.duration_s,
        params.resolution.as_deref(),
        params.aspect_ratio.as_deref(),
        params.voice.as_deref(),
        params.language.as_deref(),
        params.speakers.is_some() || params.diarize,
        params.style.is_some(),
        params.instrumental.is_some(),
        params.vocal.is_some(),
    )?;
    Ok(GenerationRequest {
        provider: provider.id.to_string(),
        account_id: optional_str(body, "account_id")?.map(str::to_string),
        operation,
        model: params.model,
        prompt: params.prompt,
        duration_s: params.duration_s,
        resolution: params.resolution,
        aspect_ratio: params.aspect_ratio,
        voice: params.voice,
        language: params.language,
        speakers: params.speakers,
        diarize: params.diarize,
        style: params.style,
        instrumental: params.instrumental,
        vocal: params.vocal,
        workflow: params.workflow,
        input_image: inputs.input_image,
        reference_images: inputs.reference_images,
        first_frame: inputs.first_frame,
        last_frame: inputs.last_frame,
        input_video: inputs.input_video,
        audio: inputs.audio,
        seed: params.seed,
        confirm_billable: params.confirm_billable,
        idempotency_key: params.idempotency_key,
    })
}

fn check_fields(body: &Json) -> Result<(), RouteError> {
    let entries = body.as_object().ok_or_else(|| {
        error(
            400,
            "invalid_request",
            "generation request must be an object",
        )
    })?;
    for (key, _) in entries {
        if !FIELDS.contains(&key.as_str()) {
            return Err(error(
                400,
                "invalid_field",
                format!("generation request has unknown field {key}"),
            ));
        }
    }
    Ok(())
}

fn resolve_target(
    app_data: &Path,
    body: &Json,
) -> Result<(Operation, &'static providers::MediaProvider), RouteError> {
    let operation_name = required_str(body, "operation")?;
    let operation = Operation::parse(&operation_name).ok_or_else(|| {
        error(
            400,
            "invalid_operation",
            format!("unknown media operation {operation_name}"),
        )
    })?;
    let provider_id = named_provider(body, app_data, operation)?;
    let provider = providers::find(&provider_id).ok_or_else(|| {
        error(
            400,
            "unknown_media_provider",
            format!("unknown media provider {provider_id}"),
        )
    })?;
    let state = provider.state(operation.capability());
    if !state.is_selectable() {
        return Err(error(
            400,
            "capability_not_supported",
            format!(
                "{} {} capability is {} for {}",
                provider.display_name,
                operation.capability().as_str(),
                state.as_str(),
                provider.id
            ),
        ));
    }
    Ok((operation, provider))
}

fn named_provider(
    body: &Json,
    app_data: &Path,
    operation: Operation,
) -> Result<String, RouteError> {
    if let Some(value) = optional_str(body, "provider")?
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        return providers::resolve_alias(value)
            .map(str::to_string)
            .ok_or_else(|| {
                error(
                    400,
                    "unknown_media_provider",
                    format!("unknown media provider {value}"),
                )
            });
    }
    selection::selected(app_data, operation.role())
        .ok()
        .flatten()
        .ok_or_else(|| {
            error(
                400,
                "provider_required",
                format!(
                    "no provider was named and no {} provider is selected",
                    operation.role()
                ),
            )
        })
}

struct Parameters {
    model: Option<String>,
    prompt: String,
    duration_s: Option<u64>,
    resolution: Option<String>,
    aspect_ratio: Option<String>,
    voice: Option<String>,
    language: Option<String>,
    speakers: Option<u8>,
    diarize: bool,
    style: Option<String>,
    instrumental: Option<bool>,
    vocal: Option<String>,
    workflow: Option<Json>,
    seed: Option<u64>,
    confirm_billable: bool,
    idempotency_key: Option<String>,
}

struct Inputs {
    input_image: Option<LocalInput>,
    reference_images: Vec<LocalInput>,
    first_frame: Option<LocalInput>,
    last_frame: Option<LocalInput>,
    input_video: Option<LocalInput>,
    audio: Option<LocalInput>,
}

fn parse_parameters(
    body: &Json,
    provider: &'static providers::MediaProvider,
    operation: Operation,
) -> Result<Parameters, RouteError> {
    let model = parse_model(body, provider)?;
    let prompt = parse_prompt(body, operation)?;
    let (duration_s, resolution, aspect_ratio) = parse_video_controls(body, operation)?;
    let audio = parse_audio_controls(body)?;
    let workflow = parse_workflow(body, provider, operation)?;
    let idempotency_key = parse_idempotency(body)?;
    Ok(Parameters {
        model,
        prompt,
        duration_s,
        resolution,
        aspect_ratio,
        voice: audio.voice,
        language: audio.language,
        speakers: audio.speakers,
        diarize: audio.diarize,
        style: audio.style,
        instrumental: audio.instrumental,
        vocal: audio.vocal,
        workflow,
        seed: optional_u64(body, "seed")?,
        confirm_billable: optional_bool(body, "confirm_billable")?.unwrap_or(false),
        idempotency_key,
    })
}

type VideoControls = (Option<u64>, Option<String>, Option<String>);

fn parse_video_controls(body: &Json, operation: Operation) -> Result<VideoControls, RouteError> {
    let duration_s = optional_u64(body, "duration_s")?;
    validate_duration(operation, duration_s)?;
    let resolution =
        optional_str(body, "resolution")?.map(|value| value.trim().to_ascii_lowercase());
    let aspect_ratio = optional_str(body, "aspect_ratio")?.map(|value| value.trim().to_string());
    if let Some(aspect) = &aspect_ratio
        && !matches!(
            aspect.as_str(),
            "16:9" | "9:16" | "1:1" | "4:3" | "3:4" | "21:9" | "3:2" | "2:3"
        )
    {
        return Err(error(
            400,
            "invalid_aspect_ratio",
            "unsupported aspect_ratio",
        ));
    }
    if let Some(value) = &resolution
        && !matches!(
            value.as_str(),
            "480p" | "540p" | "720p" | "1080p" | "4k" | "1024x1024" | "1536x1024" | "1024x1536"
        )
    {
        return Err(error(400, "invalid_resolution", "unsupported resolution"));
    }
    Ok((duration_s, resolution, aspect_ratio))
}

struct AudioControls {
    voice: Option<String>,
    language: Option<String>,
    speakers: Option<u8>,
    diarize: bool,
    style: Option<String>,
    instrumental: Option<bool>,
    vocal: Option<String>,
}

fn parse_audio_controls(body: &Json) -> Result<AudioControls, RouteError> {
    let speakers = match body.get("speakers") {
        None | Some(Json::Null) => None,
        Some(item) => Some(
            item.as_u64()
                .filter(|count| (1..=16).contains(count))
                .ok_or_else(|| error(400, "invalid_speakers", "speakers must be 1..=16"))?
                as u8,
        ),
    };
    Ok(AudioControls {
        voice: bounded_optional(body, "voice", 80)?,
        language: bounded_optional(body, "language", 32)?,
        speakers,
        diarize: optional_bool(body, "diarize")?.unwrap_or(false),
        style: bounded_optional(body, "style", 200)?,
        instrumental: optional_bool(body, "instrumental")?,
        vocal: bounded_optional(body, "vocal", 4_000)?,
    })
}

fn parse_workflow(
    body: &Json,
    provider: &'static providers::MediaProvider,
    operation: Operation,
) -> Result<Option<Json>, RouteError> {
    let workflow = match body.get("workflow") {
        None | Some(Json::Null) => None,
        Some(value @ Json::Object(_)) => Some(value.clone()),
        Some(_) => return Err(error(400, "invalid_workflow", "workflow must be an object")),
    };
    if operation == Operation::ImageGenerate && provider.id == "comfyui" && workflow.is_none() {
        return Err(error(
            400,
            "workflow_required",
            "ComfyUI generation needs an API-format workflow object",
        ));
    }
    Ok(workflow)
}

fn load_inputs(app_data: &Path, workspace: &Path, body: &Json) -> Result<Inputs, RouteError> {
    Ok(Inputs {
        input_image: load_optional_input(
            app_data,
            workspace,
            body,
            "input_image",
            InputKind::Image,
        )?,
        reference_images: load_reference_images(app_data, workspace, body)?,
        first_frame: load_optional_input(
            app_data,
            workspace,
            body,
            "first_frame",
            InputKind::Image,
        )?,
        last_frame: load_optional_input(app_data, workspace, body, "last_frame", InputKind::Image)?,
        input_video: load_optional_input(
            app_data,
            workspace,
            body,
            "input_video",
            InputKind::Video,
        )?,
        audio: load_optional_input(app_data, workspace, body, "audio", InputKind::Audio)?,
    })
}

mod params;
mod validation;
use self::params::{parse_idempotency, parse_model, parse_prompt};
use self::validation::{validate_controls, validate_duration, validate_inputs};
