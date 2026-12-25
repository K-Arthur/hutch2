//! Media constraint checks: rendered video, slides, cover and file size.

use crate::json::Json;

use super::super::{Aspect, PlatformSpec};
use super::Violation;

pub(super) fn validate_media(media: Option<&Json>, spec: &PlatformSpec, out: &mut Vec<Violation>) {
    let media = match media {
        Some(value) if value.as_object().is_some() => value,
        _ => {
            if spec.video_required {
                out.push(Violation::new(
                    "media_required",
                    "media",
                    format!("{} requires a rendered media file", spec.name),
                ));
            }
            if spec.min_slides > 0 {
                out.push(Violation::new(
                    "slides_required",
                    "media.slides",
                    format!(
                        "{} requires {}-{} slides",
                        spec.name, spec.min_slides, spec.max_slides
                    ),
                ));
            }
            return;
        }
    };
    if spec.video_required {
        validate_video(media, spec, out);
    }
    if spec.max_slides > 0 || spec.min_slides > 0 {
        validate_slides(media, spec, out);
    }
    validate_cover(media, out);
    check_file_size(media, spec, out);
}

fn check_file_size(media: &Json, spec: &PlatformSpec, out: &mut Vec<Violation>) {
    if let Some(size) = media.get("file_size_bytes").and_then(Json::as_u64)
        && spec.max_file_bytes > 0
        && size > spec.max_file_bytes
    {
        out.push(Violation::new(
            "file_too_large",
            "media.file_size_bytes",
            format!(
                "{} file is {size} bytes; limit is {} bytes",
                spec.name, spec.max_file_bytes
            ),
        ));
    }
}

fn validate_video(media: &Json, spec: &PlatformSpec, out: &mut Vec<Violation>) {
    let path = media.get("path").and_then(Json::as_str).unwrap_or("");
    if !crate::studio::util::safe_relative_path(path) {
        out.push(Violation::new(
            "media_path_invalid",
            "media.path",
            "rendered media needs a safe workspace-relative path",
        ));
    }
    if let Some(hash) = media.get("sha256").and_then(Json::as_str)
        && !crate::studio::util::valid_sha256_hex(hash)
    {
        out.push(Violation::new(
            "media_hash_invalid",
            "media.sha256",
            "media sha256 must be 64 hex characters",
        ));
    }
    let duration = media.get("duration_us").and_then(Json::as_u64).unwrap_or(0);
    if duration < spec.min_duration_us || duration > spec.max_duration_us {
        out.push(Violation::new(
            "duration_out_of_range",
            "media.duration_us",
            format!(
                "{} duration {} us is outside {}..={} us",
                spec.name, duration, spec.min_duration_us, spec.max_duration_us
            ),
        ));
    }
    validate_aspect(media, spec, out);
}

fn validate_aspect(media: &Json, spec: &PlatformSpec, out: &mut Vec<Violation>) {
    let Some(expected) = spec.aspect else {
        return;
    };
    let width = media.get("width").and_then(Json::as_u64).unwrap_or(0);
    let height = media.get("height").and_then(Json::as_u64).unwrap_or(0);
    if width == 0 || height == 0 {
        out.push(Violation::new(
            "media_dimensions_missing",
            "media.width",
            "video width and height are required for aspect validation",
        ));
        return;
    }
    let actual = width as f64 / height as f64;
    let target = match expected {
        Aspect::Landscape16x9 => 16.0 / 9.0,
        Aspect::Vertical9x16 => 9.0 / 16.0,
    };
    if (actual - target).abs() > target * 0.03 {
        out.push(Violation::new(
            "aspect_ratio_invalid",
            "media.width",
            format!(
                "{} expects {}; got {width}x{height}",
                spec.name,
                match expected {
                    Aspect::Landscape16x9 => "16:9",
                    Aspect::Vertical9x16 => "9:16",
                }
            ),
        ));
    }
}

fn validate_slides(media: &Json, spec: &PlatformSpec, out: &mut Vec<Violation>) {
    let slides = media
        .get("slides")
        .and_then(Json::as_array)
        .map(<[Json]>::len)
        .unwrap_or(0);
    if slides < spec.min_slides || slides > spec.max_slides {
        out.push(Violation::new(
            "slide_count_out_of_range",
            "media.slides",
            format!(
                "{} needs {}-{} slides; got {slides}",
                spec.name, spec.min_slides, spec.max_slides
            ),
        ));
    }
    for (index, slide) in media
        .get("slides")
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
        .enumerate()
    {
        check_slide(index, slide, spec, out);
    }
}

fn check_slide(index: usize, slide: &Json, spec: &PlatformSpec, out: &mut Vec<Violation>) {
    let path = slide
        .as_str()
        .or_else(|| slide.get("path").and_then(Json::as_str))
        .unwrap_or("");
    if !crate::studio::util::safe_relative_path(path) {
        out.push(Violation::new(
            "slide_path_invalid",
            "media.slides",
            format!("slide {} has no safe relative path", index + 1),
        ));
        return;
    }
    let extension = path
        .rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase())
        .unwrap_or_default();
    if !spec.slide_formats.contains(&extension.as_str()) {
        out.push(Violation::new(
            "slide_format_invalid",
            "media.slides",
            format!(
                "{} slide {} uses .{extension}; allowed: {}",
                spec.name,
                index + 1,
                spec.slide_formats.join(", ")
            ),
        ));
    }
}

fn validate_cover(media: &Json, out: &mut Vec<Violation>) {
    if let Some(cover) = media.get("cover_path")
        && !matches!(cover, Json::Null)
    {
        let path = cover.as_str().unwrap_or("");
        if !crate::studio::util::safe_relative_path(path) {
            out.push(Violation::new(
                "cover_path_invalid",
                "media.cover_path",
                "cover path must be a safe workspace-relative path",
            ));
        }
    }
}
