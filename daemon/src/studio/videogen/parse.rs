//! Request parsing helpers for generative video endpoints and tools.

use crate::json::Json;
use crate::studio::util::{
    RouteError, bad_request, optional_bool, optional_string, optional_u64, safe_relative_path,
    string_field,
};

use super::select_adapter;
use super::types::{
    ContinuitySpec, DEFAULT_DRAFT_DURATION_S, MAX_FINAL_DURATION_S, ReferenceImage, VideoGenMode,
    VideoGenRequest, VideoGenResolution, VideoGenStage,
};

pub(super) fn parse_request(
    body: &Json,
    default_stage: VideoGenStage,
    app_data: &std::path::Path,
) -> Result<VideoGenRequest, RouteError> {
    let adapter_id =
        optional_string(body, "adapter", "videogen")?.unwrap_or_else(|| "xai".to_string());
    let adapter = select_adapter(&adapter_id, app_data).map_err(|e| e.to_route_error())?;
    let stage = match optional_string(body, "stage", "videogen")? {
        Some(raw) => VideoGenStage::parse(&raw)
            .ok_or_else(|| bad_request("invalid_stage", format!("unknown stage {raw}")))?,
        None => default_stage,
    };
    let model = optional_string(body, "model", "videogen")?
        .unwrap_or_else(|| adapter.default_model(stage).to_string());
    let mode_raw =
        optional_string(body, "mode", "videogen")?.unwrap_or_else(|| "text_to_video".to_string());
    let mode = VideoGenMode::parse(&mode_raw)
        .ok_or_else(|| bad_request("invalid_mode", format!("unknown mode {mode_raw}")))?;
    let prompt = string_field(body, "prompt", "videogen")?;
    if prompt.chars().count() > 4000 {
        return Err(bad_request(
            "invalid_prompt",
            "prompt must be 4000 characters or fewer",
        ));
    }
    let resolution = match optional_string(body, "resolution", "videogen")? {
        Some(raw) => VideoGenResolution::parse(&raw).ok_or_else(|| {
            bad_request("invalid_resolution", format!("unknown resolution {raw}"))
        })?,
        None => match stage {
            VideoGenStage::Draft => VideoGenResolution::P480,
            VideoGenStage::Final => VideoGenResolution::P1080,
        },
    };
    let (duration_s, aspect_ratio) = parse_aspect_and_duration(body)?;
    let continuity = parse_continuity(body.get("continuity"))?;
    let contains_ai_face = optional_bool(body, "contains_ai_face", "videogen")?.unwrap_or(false);
    validate_mode_inputs(mode, &continuity)?;
    Ok(VideoGenRequest {
        adapter: adapter_id,
        model,
        mode,
        prompt,
        duration_s,
        aspect_ratio,
        resolution,
        stage,
        continuity,
        contains_ai_face,
    })
}

fn parse_aspect_and_duration(body: &Json) -> Result<(u64, String), RouteError> {
    let duration_s = optional_u64(body, "duration_s", "videogen")?
        .unwrap_or(DEFAULT_DRAFT_DURATION_S)
        .clamp(1, MAX_FINAL_DURATION_S);
    let aspect_ratio =
        optional_string(body, "aspect_ratio", "videogen")?.unwrap_or_else(|| "16:9".to_string());
    if !matches!(aspect_ratio.as_str(), "16:9" | "9:16" | "1:1") {
        return Err(bad_request(
            "invalid_aspect_ratio",
            "aspect_ratio must be 16:9, 9:16 or 1:1",
        ));
    }
    Ok((duration_s, aspect_ratio))
}

fn validate_mode_inputs(mode: VideoGenMode, c: &ContinuitySpec) -> Result<(), RouteError> {
    match mode {
        VideoGenMode::TextToVideo => Ok(()),
        VideoGenMode::ImageToVideo => {
            if c.first_frame_path.is_none() && c.reference_images.is_empty() {
                return Err(bad_request(
                    "invalid_continuity",
                    "image_to_video needs continuity.first_frame_path or reference_images",
                ));
            }
            Ok(())
        }
        VideoGenMode::ReferenceToVideo => {
            if c.reference_images.is_empty() {
                return Err(bad_request(
                    "invalid_continuity",
                    "reference_to_video needs at least one entry in continuity.reference_images",
                ));
            }
            Ok(())
        }
        VideoGenMode::PinnedFrames => {
            if c.first_frame_path.is_none()
                && c.last_frame_path.is_none()
                && c.key_frames.is_empty()
            {
                return Err(bad_request(
                    "invalid_continuity",
                    "pinned_frames needs first_frame_path, key_frames, or last_frame_path",
                ));
            }
            Ok(())
        }
        VideoGenMode::EditClip => {
            if c.source_clip_path.is_none() {
                return Err(bad_request(
                    "invalid_continuity",
                    "edit_clip needs continuity.source_clip_path",
                ));
            }
            Ok(())
        }
        VideoGenMode::ExtendClip => {
            if c.source_clip_path.is_none() && c.extend_from_asset_id.is_none() {
                return Err(bad_request(
                    "invalid_continuity",
                    "extend_clip needs source_clip_path or extend_from_asset_id",
                ));
            }
            Ok(())
        }
    }
}

fn parse_continuity(value: Option<&Json>) -> Result<ContinuitySpec, RouteError> {
    let Some(obj) = value.filter(|v| !matches!(v, Json::Null)) else {
        return Ok(ContinuitySpec::default());
    };
    if obj.as_object().is_none() {
        return Err(bad_request(
            "invalid_continuity",
            "continuity must be an object",
        ));
    }
    let reference_images = parse_reference_images(obj)?;
    let key_frames = parse_key_frames(obj)?;
    let first_frame_path = optional_rel_path(obj, "first_frame_path")?;
    let last_frame_path = optional_rel_path(obj, "last_frame_path")?;
    let source_clip_path = optional_rel_path(obj, "source_clip_path")?;
    let extend_from_asset_id = optional_string(obj, "extend_from_asset_id", "continuity")?;
    let seed = optional_u64(obj, "seed", "continuity")?;
    Ok(ContinuitySpec {
        reference_images,
        first_frame_path,
        key_frames,
        last_frame_path,
        source_clip_path,
        extend_from_asset_id,
        seed,
    })
}

fn parse_reference_images(obj: &Json) -> Result<Vec<ReferenceImage>, RouteError> {
    let mut reference_images = Vec::new();
    for item in obj
        .get("reference_images")
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
    {
        let path = item
            .as_str()
            .or_else(|| item.get("path").and_then(Json::as_str))
            .unwrap_or("");
        if !safe_relative_path(path) {
            return Err(bad_request(
                "invalid_continuity",
                "reference image path must be workspace-relative",
            ));
        }
        let role = item
            .get("role")
            .and_then(Json::as_str)
            .unwrap_or("style")
            .to_string();
        reference_images.push(ReferenceImage {
            path: path.to_string(),
            role,
        });
    }
    Ok(reference_images)
}

fn parse_key_frames(obj: &Json) -> Result<Vec<String>, RouteError> {
    let mut key_frames = Vec::new();
    for item in obj
        .get("key_frames")
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
    {
        let path = item.as_str().unwrap_or("");
        if !safe_relative_path(path) {
            return Err(bad_request(
                "invalid_continuity",
                "key frame path must be workspace-relative",
            ));
        }
        key_frames.push(path.to_string());
    }
    Ok(key_frames)
}

fn optional_rel_path(obj: &Json, key: &str) -> Result<Option<String>, RouteError> {
    match optional_string(obj, key, "continuity")? {
        Some(path) if !path.is_empty() => {
            if !safe_relative_path(&path) {
                return Err(bad_request(
                    "invalid_continuity",
                    format!("continuity.{key} must be workspace-relative"),
                ));
            }
            Ok(Some(path))
        }
        _ => Ok(None),
    }
}
