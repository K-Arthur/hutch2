//! Daemon NLE interchange export service (FCPXML, Premiere XML, OTIO +
//! `cut_report.md`). Never overwrites original source assets.

use std::path::PathBuf;

use crate::json::Json;
use crate::media::util::{
    bad_request, error, optional_string, reject_unknown, resolve_workspace_file,
    safe_relative_file, set,
};
use crate::media::{MediaService, RouteError, edit_plan, project, qc};

impl MediaService {
    pub fn export_nle(&self, project_id: &str, body: &Json) -> Result<Json, RouteError> {
        reject_unknown(
            body,
            &["formats", "output_dir", "edit_plan_id", "qc_id"],
            "nle_export",
        )?;
        let doc = project::load_project(&self.app_data, project_id)?;
        let workspace = self.workspace_root()?;
        let asset_paths = collect_asset_paths(&workspace, &doc)?;
        let default_dir = format!("exports/nle/{project_id}");
        let out_rel = optional_string(body, "output_dir", "nle_export")?.unwrap_or(default_dir);
        let out_abs = safe_output_dir(&workspace, &out_rel)?;
        let formats = body.get("formats").cloned().unwrap_or_else(|| {
            Json::Array(vec![
                Json::string("fcpxml"),
                Json::string("xmeml"),
                Json::string("otio"),
            ])
        });
        let mut fields = vec![
            ("project".to_string(), doc),
            ("asset_paths".to_string(), asset_paths),
            ("formats".to_string(), formats),
            (
                "output_dir".to_string(),
                Json::string(out_abs.to_string_lossy().to_string()),
            ),
        ];
        if let Some(ep_id) = optional_string(body, "edit_plan_id", "nle_export")?
            && let Ok(plan) = edit_plan::store::load_plan(&self.app_data, &ep_id)
        {
            fields.push(("edit_plan".to_string(), plan));
        }
        if let Some(qc_id) = optional_string(body, "qc_id", "nle_export")?
            && let Ok(report) = qc::load_qc_report(&self.app_data, &qc_id)
        {
            fields.push(("qc_report".to_string(), report));
        }
        let mut result = self.host_call("nle_export", fields, 60_000)?;
        set(&mut result, "output_dir", Json::string(out_rel));
        if let Some(ep_id) = optional_string(body, "edit_plan_id", "nle_export")?
            && let Ok(mut plan) = edit_plan::store::load_plan(&self.app_data, &ep_id)
        {
            set(&mut plan, "nle_exported", Json::from(true));
            let _ = edit_plan::store::save_plan(&self.app_data, &plan);
        }
        Ok(result)
    }
}

fn collect_asset_paths(workspace: &std::path::Path, doc: &Json) -> Result<Json, RouteError> {
    let assets = doc
        .get("assets")
        .and_then(Json::as_object)
        .ok_or_else(|| bad_request("invalid_project", "assets missing"))?;
    let mut entries = Vec::new();
    for (id, asset) in assets {
        let rel = asset.get("path").and_then(Json::as_str).unwrap_or("");
        let resolved = resolve_workspace_file(workspace, rel, "nle asset")?;
        entries.push((
            id.clone(),
            Json::string(resolved.to_string_lossy().to_string()),
        ));
    }
    Ok(Json::Object(entries))
}

fn safe_output_dir(workspace: &std::path::Path, raw: &str) -> Result<PathBuf, RouteError> {
    let sentinel = format!("{}/cut_report.md", raw.trim_end_matches('/'));
    let file_path = safe_relative_file(workspace, &sentinel, &["md"])?;
    file_path
        .parent()
        .map(PathBuf::from)
        .ok_or_else(|| error(400, "invalid_output", "output_dir has no parent"))
}
