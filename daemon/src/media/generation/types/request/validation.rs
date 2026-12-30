//! Operation-specific prompt, duration, input and control validation.

use crate::json::Json;
use crate::media::RouteError;
use crate::media::providers::{self, MediaCapability};
use crate::media::util::error;

use super::super::{LocalInput, Operation};
use super::super::{MAX_MUSIC_DURATION_MS, MAX_VIDEO_DURATION_S};

pub(super) fn validate_prompt(
    operation: Operation,
    prompt: &str,
    body: &Json,
) -> Result<(), RouteError> {
    let required = matches!(
        operation,
        Operation::ImageGenerate
            | Operation::ImageEdit
            | Operation::VideoTextToVideo
            | Operation::VideoImageToVideo
            | Operation::VideoExtend
            | Operation::VideoEdit
            | Operation::Speak
            | Operation::MusicGenerate
    );
    if required
        && prompt.is_empty()
        && !matches!(operation, Operation::Speak)
        && body.get("text").is_none()
    {
        return Err(error(
            400,
            "prompt_required",
            "prompt is required for this operation",
        ));
    }
    if required && prompt.is_empty() && operation != Operation::Speak {
        return Err(error(
            400,
            "prompt_required",
            "prompt is required for this operation",
        ));
    }
    if operation == Operation::Speak && prompt.is_empty() && body.get("text").is_none() {
        return Err(error(
            400,
            "text_required",
            "text or prompt is required for speech",
        ));
    }
    if prompt.contains('\0') {
        return Err(error(400, "invalid_prompt", "prompt contains a NUL byte"));
    }
    Ok(())
}

pub(super) fn validate_duration(
    operation: Operation,
    duration_s: Option<u64>,
) -> Result<(), RouteError> {
    let Some(duration) = duration_s else {
        return Ok(());
    };
    if duration == 0 {
        return Err(error(
            400,
            "invalid_duration",
            "duration_s must be positive",
        ));
    }
    if matches!(operation, Operation::MusicGenerate) {
        let ms = duration.saturating_mul(1000);
        if ms > MAX_MUSIC_DURATION_MS {
            return Err(error(
                400,
                "invalid_duration",
                format!("music duration exceeds {} ms", MAX_MUSIC_DURATION_MS),
            ));
        }
        return Ok(());
    }
    if !matches!(
        operation,
        Operation::VideoTextToVideo | Operation::VideoImageToVideo | Operation::VideoExtend
    ) {
        return Err(error(
            400,
            "invalid_field",
            "duration_s is only valid for video and music generation",
        ));
    }
    if duration > MAX_VIDEO_DURATION_S {
        return Err(error(
            400,
            "invalid_duration",
            format!("video duration exceeds {MAX_VIDEO_DURATION_S}s"),
        ));
    }
    Ok(())
}

pub(super) fn validate_inputs(operation: Operation, body: &Json) -> Result<(), RouteError> {
    let has_image = body
        .get("input_image")
        .is_some_and(|value| !matches!(value, Json::Null));
    let has_refs = body
        .get("reference_images")
        .and_then(Json::as_array)
        .is_some_and(|items| !items.is_empty());
    let has_video = body
        .get("input_video")
        .is_some_and(|value| !matches!(value, Json::Null));
    let has_audio = body
        .get("audio")
        .is_some_and(|value| !matches!(value, Json::Null));
    let require = |condition: bool, code: &str, message: &str| -> Result<(), RouteError> {
        if condition {
            Ok(())
        } else {
            Err(error(400, code, message))
        }
    };
    match operation {
        Operation::ImageEdit | Operation::ImageVariations => {
            require(has_image, "input_image_required", "input_image is required")?;
        }
        Operation::ImageUnderstand => {
            require(has_image, "input_image_required", "input_image is required")?;
        }
        Operation::VideoImageToVideo => {
            require(
                has_image || has_refs || body.get("first_frame").is_some(),
                "image_required",
                "input_image, first_frame or reference_images is required",
            )?;
        }
        Operation::VideoExtend => {
            require(has_video, "input_video_required", "input_video is required")?;
        }
        Operation::VideoEdit => {
            require(has_video, "input_video_required", "input_video is required")?;
        }
        Operation::VideoUnderstand => {
            require(has_video, "input_video_required", "input_video is required")?;
        }
        Operation::Transcribe | Operation::SpeechRecognize => {
            require(has_audio, "audio_required", "audio is required")?;
        }
        _ => {}
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(super) fn validate_controls(
    provider: &'static providers::MediaProvider,
    operation: Operation,
    reference_images: &[LocalInput],
    duration_s: Option<u64>,
    resolution: Option<&str>,
    aspect_ratio: Option<&str>,
    voice: Option<&str>,
    language: Option<&str>,
    speaker_control: bool,
    style: bool,
    instrumental: bool,
    vocal: bool,
) -> Result<(), RouteError> {
    let require =
        |used: bool, capability: MediaCapability, field: &str| -> Result<(), RouteError> {
            if used && !provider.selectable(capability) {
                return Err(error(
                    400,
                    "control_not_supported",
                    format!(
                        "{} does not support {field} ({})",
                        provider.display_name,
                        capability.as_str()
                    ),
                ));
            }
            Ok(())
        };
    require(
        !reference_images.is_empty(),
        MediaCapability::ImageReferenceInputs,
        "reference_images",
    )?;
    validate_video_usage(&require, operation, duration_s, resolution, aspect_ratio)?;
    validate_audio_usage(
        &require,
        voice,
        language,
        speaker_control,
        style,
        instrumental,
        vocal,
    )
}

fn validate_video_usage(
    require: &impl Fn(bool, MediaCapability, &str) -> Result<(), RouteError>,
    operation: Operation,
    duration_s: Option<u64>,
    resolution: Option<&str>,
    aspect_ratio: Option<&str>,
) -> Result<(), RouteError> {
    let is_video = matches!(
        operation,
        Operation::VideoTextToVideo
            | Operation::VideoImageToVideo
            | Operation::VideoExtend
            | Operation::VideoEdit
    );
    if duration_s.is_some() {
        let capability = if operation == Operation::MusicGenerate {
            MediaCapability::MusicDurationControl
        } else {
            MediaCapability::VideoDurationControl
        };
        require(true, capability, "duration_s")?;
    }
    if is_video {
        require(
            resolution.is_some(),
            MediaCapability::VideoResolutionControl,
            "resolution",
        )?;
        require(
            aspect_ratio.is_some(),
            MediaCapability::VideoAspectRatioControl,
            "aspect_ratio",
        )?;
    }
    Ok(())
}

fn validate_audio_usage(
    require: &impl Fn(bool, MediaCapability, &str) -> Result<(), RouteError>,
    voice: Option<&str>,
    language: Option<&str>,
    speaker_control: bool,
    style: bool,
    instrumental: bool,
    vocal: bool,
) -> Result<(), RouteError> {
    require(voice.is_some(), MediaCapability::VoiceSelection, "voice")?;
    require(
        language.is_some(),
        MediaCapability::LanguageControl,
        "language",
    )?;
    require(
        speaker_control,
        MediaCapability::SpeakerControl,
        "speakers/diarize",
    )?;
    require(style, MediaCapability::MusicStyleControl, "style")?;
    require(
        instrumental,
        MediaCapability::MusicInstrumentalControl,
        "instrumental",
    )?;
    require(vocal, MediaCapability::MusicVocalControl, "vocal")?;
    Ok(())
}
