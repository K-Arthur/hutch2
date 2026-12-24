//! Render option validation and defaults for media jobs.

use crate::json::Json;
use crate::media::RouteError;
use crate::media::config::MediaConfig;
use crate::media::util::{
    bad_request, optional_f64, optional_string, optional_u64, reject_unknown,
};

const OPTION_FIELDS: &[&str] = &[
    "hw",
    "stream_copy",
    "captions",
    "caption_style",
    "loudnorm_lufs",
    "preview_max_width",
    "verify",
];

pub(super) fn build_options(config: &MediaConfig, body: &Json) -> Result<Json, RouteError> {
    let options = match body.get("options").cloned().unwrap_or(Json::Null) {
        Json::Null => Json::object(vec![]),
        value => {
            reject_unknown(&value, OPTION_FIELDS, "options")?;
            value
        }
    };
    let hw = optional_string(&options, "hw", "options")?.unwrap_or_else(|| config.hw.clone());
    if !matches!(
        hw.as_str(),
        "auto" | "none" | "cpu" | "nvenc" | "qsv" | "vaapi" | "videotoolbox"
    ) {
        return Err(bad_request("invalid_render_options", "unsupported hw mode"));
    }
    let stream_copy = optional_string(&options, "stream_copy", "options")?
        .unwrap_or_else(|| config.stream_copy.clone());
    if !matches!(stream_copy.as_str(), "auto" | "never" | "always") {
        return Err(bad_request(
            "invalid_render_options",
            "unsupported stream_copy",
        ));
    }
    let mut entries = vec![
        ("hw".to_string(), Json::string(hw)),
        ("stream_copy".to_string(), Json::string(stream_copy)),
        ("timeout_ms".to_string(), Json::from(config.timeout_ms)),
        (
            "no_progress_timeout_ms".to_string(),
            Json::from(config.no_progress_timeout_ms),
        ),
    ];
    append_media_options(&options, &mut entries)?;
    Ok(Json::Object(entries))
}

fn append_media_options(
    options: &Json,
    entries: &mut Vec<(String, Json)>,
) -> Result<(), RouteError> {
    if let Some(captions) = optional_string(options, "captions", "options")? {
        if !matches!(captions.as_str(), "burn" | "sidecar" | "both" | "none") {
            return Err(bad_request(
                "invalid_render_options",
                "unsupported captions mode",
            ));
        }
        entries.push(("captions".to_string(), Json::string(captions)));
    }
    if let Some(style) = options.get("caption_style")
        && !matches!(style, Json::Null)
    {
        if style.as_object().is_none() {
            return Err(bad_request(
                "invalid_render_options",
                "caption_style must be an object",
            ));
        }
        entries.push(("caption_style".to_string(), style.clone()));
    }
    append_loudness_preview(options, entries)
}

fn append_loudness_preview(
    options: &Json,
    entries: &mut Vec<(String, Json)>,
) -> Result<(), RouteError> {
    if let Some(lufs) = optional_f64(options, "loudnorm_lufs", "options")? {
        if !(-60.0..=-5.0).contains(&lufs) {
            return Err(bad_request(
                "invalid_render_options",
                "loudnorm_lufs must be between -60 and -5",
            ));
        }
        entries.push(("loudnorm_lufs".to_string(), Json::from(lufs)));
    }
    if let Some(width) = optional_u64(options, "preview_max_width", "options")? {
        if !(160..=3840).contains(&width) {
            return Err(bad_request(
                "invalid_render_options",
                "preview_max_width must be between 160 and 3840",
            ));
        }
        entries.push(("preview_max_width".to_string(), Json::from(width)));
    }
    if let Some(verify) = options.get("verify") {
        match verify {
            Json::Null => {}
            Json::Bool(flag) => entries.push(("verify".to_string(), Json::from(*flag))),
            _ => {
                return Err(bad_request(
                    "invalid_render_options",
                    "verify must be boolean",
                ));
            }
        }
    }
    Ok(())
}
