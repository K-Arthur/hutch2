//! Lossless NLE interchange exporter (FCPXML, Premiere Pro XMEML, OTIO) plus
//! concise `cut_report.md`. Never modifies original source assets.

mod fcpxml;
mod report;
mod xmeml;
mod xml;

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::{EngineError, EngineResult, invalid};
use crate::otio;
use crate::project::Project;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NleExportRequest {
    pub project: Project,
    #[serde(default)]
    pub asset_paths: BTreeMap<String, String>,
    #[serde(default = "default_formats")]
    pub formats: Vec<String>,
    #[serde(default)]
    pub output_dir: Option<String>,
    #[serde(default)]
    pub edit_plan: Option<Value>,
    #[serde(default)]
    pub qc_report: Option<Value>,
}

fn default_formats() -> Vec<String> {
    vec![
        "fcpxml".to_string(),
        "xmeml".to_string(),
        "otio".to_string(),
    ]
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NleExportReport {
    pub formats: Vec<String>,
    pub files: BTreeMap<String, String>,
    pub cut_report_md: String,
    pub cut_report_path: Option<String>,
    pub summary: Value,
}

pub fn export_nle(request: &NleExportRequest) -> EngineResult<NleExportReport> {
    let normalized_formats = normalize_formats(&request.formats)?;
    let contents = render_formats(request, &normalized_formats)?;
    let cut_report_md = report::build_cut_report(
        &request.project,
        &normalized_formats,
        request.edit_plan.as_ref(),
        request.qc_report.as_ref(),
    );
    let (files, cut_report_path) =
        write_or_inline(request.output_dir.as_deref(), contents, &cut_report_md)?;
    Ok(NleExportReport {
        summary: serde_json::json!({
            "project_id": request.project.project_id,
            "revision": request.project.revision,
            "duration_us": request.project.duration_us(),
            "tracks": request.project.tracks.len(),
            "markers": request.project.markers.len(),
            "non_destructive": true,
        }),
        formats: normalized_formats,
        files,
        cut_report_md,
        cut_report_path,
    })
}

fn normalize_formats(raw_formats: &[String]) -> EngineResult<Vec<String>> {
    let mut out = Vec::new();
    for raw in raw_formats {
        let fmt = match raw.trim().to_ascii_lowercase().as_str() {
            "fcpxml" | "fcp" | "resolve" => "fcpxml",
            "xmeml" | "premiere" | "premiere_xml" | "xml" => "xmeml",
            "otio" => "otio",
            other => {
                return Err(invalid(
                    "invalid_nle_format",
                    format!("unsupported NLE export format {other}"),
                ));
            }
        };
        if !out.iter().any(|existing| existing == fmt) {
            out.push(fmt.to_string());
        }
    }
    if out.is_empty() {
        return Err(invalid("invalid_nle_format", "formats cannot be empty"));
    }
    Ok(out)
}

fn render_formats(
    request: &NleExportRequest,
    formats: &[String],
) -> EngineResult<BTreeMap<String, (String, String)>> {
    let mut contents = BTreeMap::new();
    for fmt in formats {
        let (name, body) = match fmt.as_str() {
            "fcpxml" => (
                "timeline.fcpxml",
                fcpxml::export_fcpxml(&request.project, &request.asset_paths),
            ),
            "xmeml" => (
                "timeline.xml",
                xmeml::export_xmeml(&request.project, &request.asset_paths),
            ),
            "otio" => {
                let value = otio::export_project(&request.project)?;
                let body = serde_json::to_string_pretty(&value)
                    .map_err(|err| EngineError::new("serialization_failed", err.to_string()))?;
                ("timeline.otio", body)
            }
            _ => continue,
        };
        contents.insert(fmt.clone(), (name.to_string(), body));
    }
    Ok(contents)
}

fn write_or_inline(
    output_dir: Option<&str>,
    contents: BTreeMap<String, (String, String)>,
    cut_report_md: &str,
) -> EngineResult<(BTreeMap<String, String>, Option<String>)> {
    let mut files = BTreeMap::new();
    let Some(dir_str) = output_dir else {
        for (fmt, (_, body)) in contents {
            files.insert(fmt, body);
        }
        return Ok((files, None));
    };
    let dir = Path::new(dir_str);
    fs::create_dir_all(dir).map_err(|err| {
        EngineError::new("export_failed", format!("cannot create output dir: {err}"))
    })?;
    for (fmt, (filename, body)) in &contents {
        let dest = dir.join(filename);
        write_atomic_text(&dest, body)?;
        files.insert(fmt.clone(), dest.display().to_string());
    }
    let report_dest = dir.join("cut_report.md");
    write_atomic_text(&report_dest, cut_report_md)?;
    Ok((files, Some(report_dest.display().to_string())))
}

fn write_atomic_text(dest: &Path, body: &str) -> EngineResult<()> {
    let temp = dest.with_extension(format!("tmp.{}", std::process::id()));
    fs::write(&temp, body)
        .map_err(|err| EngineError::new("export_failed", format!("write failed: {err}")))?;
    fs::rename(&temp, dest).map_err(|err| {
        let _ = fs::remove_file(&temp);
        EngineError::new("export_failed", format!("rename failed: {err}"))
    })
}
