//! Caption sidecar and burn-in planning for a render.

use std::path::Path;

use crate::captions;
use crate::error::{EngineResult, invalid};

use super::RenderSpec;

pub(crate) struct CaptionPlan {
    pub mode: String,
    pub burn: bool,
    pub writes: Vec<(std::path::PathBuf, String)>,
    pub artifacts: Vec<(String, String)>,
}

pub(super) fn plan_captions(
    spec: &RenderSpec,
    width: u32,
    height: u32,
) -> EngineResult<CaptionPlan> {
    let cues = spec.project.subtitle_cues();
    let has_cues = !cues.is_empty();
    let mode = caption_mode(spec, has_cues)?;
    if !has_cues || mode == "none" {
        return Ok(CaptionPlan {
            mode,
            burn: false,
            writes: Vec::new(),
            artifacts: Vec::new(),
        });
    }
    let style = spec.options.caption_style.clone().unwrap_or_default();
    let srt = captions::to_srt(&cues);
    let ass = captions::to_ass(&cues, width, height, &style);
    let dir = Path::new(&spec.temp_dir);
    let srt_path = dir.join("captions.srt");
    let ass_path = dir.join("captions.ass");
    let burn = matches!(mode.as_str(), "burn" | "both");
    let writes = vec![(srt_path.clone(), srt), (ass_path.clone(), ass)];
    let artifacts = vec![
        ("srt".to_string(), srt_path.display().to_string()),
        ("ass".to_string(), ass_path.display().to_string()),
    ];
    Ok(CaptionPlan {
        mode,
        burn,
        writes,
        artifacts,
    })
}

fn caption_mode(spec: &RenderSpec, has_cues: bool) -> EngineResult<String> {
    let mode = match &spec.options.captions {
        Some(mode) => mode.clone(),
        None if !has_cues => "none".to_string(),
        None if spec.kind == "final" => "both".to_string(),
        None if spec.kind == "preview" => "burn".to_string(),
        None => "none".to_string(),
    };
    if !matches!(mode.as_str(), "burn" | "sidecar" | "both" | "none") {
        return Err(invalid(
            "invalid_render_options",
            format!("captions mode {mode} is not burn, sidecar, both or none"),
        ));
    }
    Ok(mode)
}
