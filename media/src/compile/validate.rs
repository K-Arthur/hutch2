//! Render specification validation (paths, kinds, option bounds).

use std::path::Path;

use crate::error::{EngineResult, invalid};
use crate::project::validate_project;

use super::RenderSpec;

pub(super) fn validate_spec(spec: &RenderSpec) -> EngineResult<()> {
    validate_kind_and_job(spec)?;
    validate_option_bounds(spec)?;
    validate_paths(spec)?;
    validate_project(&spec.project, &spec.asset_paths)
}

fn validate_kind_and_job(spec: &RenderSpec) -> EngineResult<()> {
    if !matches!(spec.kind.as_str(), "final" | "preview" | "proxy") {
        return Err(invalid(
            "invalid_render_options",
            format!("render kind {} is not final, preview or proxy", spec.kind),
        ));
    }
    if spec.job_id.is_empty() || spec.job_id.len() > 96 {
        return Err(invalid("invalid_render_spec", "job_id is malformed"));
    }
    Ok(())
}

fn validate_option_bounds(spec: &RenderSpec) -> EngineResult<()> {
    let options = &spec.options;
    if !matches!(options.stream_copy.as_str(), "auto" | "never" | "always") {
        return Err(invalid(
            "invalid_render_options",
            "stream_copy must be auto, never or always",
        ));
    }
    if let Some(lufs) = options.loudnorm_lufs
        && (!lufs.is_finite() || !(-60.0..=-5.0).contains(&lufs))
    {
        return Err(invalid(
            "invalid_render_options",
            "loudnorm_lufs must be between -60 and -5",
        ));
    }
    if let Some(ms) = options.timeout_ms
        && !(100..=3_600_000).contains(&ms)
    {
        return Err(invalid(
            "invalid_render_options",
            "timeout_ms is out of range",
        ));
    }
    if let Some(ms) = options.no_progress_timeout_ms
        && !(100..=600_000).contains(&ms)
    {
        return Err(invalid(
            "invalid_render_options",
            "no_progress_timeout_ms is out of range",
        ));
    }
    if let Some(max_width) = options.preview_max_width
        && !(160..=3840).contains(&max_width)
    {
        return Err(invalid(
            "invalid_render_options",
            "preview_max_width must be between 160 and 3840",
        ));
    }
    Ok(())
}

fn validate_paths(spec: &RenderSpec) -> EngineResult<()> {
    if spec.temp_dir.trim().is_empty() || spec.temp_dir.contains('\0') {
        return Err(invalid("invalid_render_spec", "temp_dir is missing"));
    }
    let output = Path::new(&spec.output_path);
    if spec.output_path.contains('\0') || !output.is_absolute() {
        return Err(invalid(
            "invalid_render_spec",
            "output_path must be absolute",
        ));
    }
    let is_mp4 = output
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("mp4"));
    if !is_mp4 {
        return Err(invalid(
            "invalid_render_spec",
            "output_path must end with .mp4",
        ));
    }
    if let Some(parent) = output.parent()
        && !parent.is_dir()
    {
        return Err(invalid(
            "output_dir_missing",
            format!("output directory does not exist: {}", parent.display()),
        ));
    }
    for resolved in spec.asset_paths.values() {
        if Path::new(resolved) == output {
            return Err(invalid(
                "output_overwrites_source",
                "render output must not overwrite a source asset",
            ));
        }
    }
    Ok(())
}
