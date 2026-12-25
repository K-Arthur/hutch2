//! Non-destructive ingest workflows: VFR→CFR normalization, multi-camera
//! audio waveform sync, and script-to-take matching.

use std::path::{Path, PathBuf};

use crate::json::Json;
use crate::media::util::{
    bad_request, error, optional_string, optional_u64, reject_unknown, resolve_workspace_file,
    safe_relative_output, set, string_field,
};
use crate::media::{MediaService, RouteError};

impl MediaService {
    pub fn normalize_vfr(&self, body: &Json) -> Result<Json, RouteError> {
        reject_unknown(
            body,
            &["path", "output", "target_fps", "hw", "force"],
            "normalize_vfr",
        )?;
        let raw = string_field(body, "path", "normalize_vfr")?;
        let workspace = self.workspace_root()?;
        let resolved = resolve_workspace_file(&workspace, &raw, "vfr source")?;
        let output_abs = resolve_cfr_output(&self.app_data, &workspace, body, &resolved)?;
        let mut fields = vec![
            (
                "path".to_string(),
                Json::string(resolved.to_string_lossy().to_string()),
            ),
            (
                "output_path".to_string(),
                Json::string(output_abs.to_string_lossy().to_string()),
            ),
        ];
        if let Some(fps) = optional_string(body, "target_fps", "normalize_vfr")? {
            fields.push(("target_fps".to_string(), Json::string(fps)));
        }
        if let Some(hw) = optional_string(body, "hw", "normalize_vfr")? {
            fields.push(("hw".to_string(), Json::string(hw)));
        }
        if let Some(force) = body.get("force").and_then(Json::as_bool) {
            fields.push(("force".to_string(), Json::from(force)));
        }
        let mut result = self.host_call("normalize_vfr", fields, 300_000)?;
        set(&mut result, "source_unmodified", Json::from(true));
        Ok(result)
    }

    pub fn sync_multicam(&self, body: &Json) -> Result<Json, RouteError> {
        reject_unknown(
            body,
            &[
                "reference_path",
                "targets",
                "max_offset_ms",
                "max_window_s",
                "auto_normalize_vfr",
            ],
            "sync_multicam",
        )?;
        let ref_raw = string_field(body, "reference_path", "sync_multicam")?;
        let targets = body
            .get("targets")
            .and_then(Json::as_array)
            .filter(|items| !items.is_empty() && items.len() <= 16)
            .ok_or_else(|| bad_request("invalid_sync_request", "targets must be 1..=16 paths"))?;
        let auto_cfr = body
            .get("auto_normalize_vfr")
            .and_then(Json::as_bool)
            .unwrap_or(true);
        let (ref_eff, target_paths, normalized) =
            self.resolve_sync_inputs(&ref_raw, targets, auto_cfr)?;
        let mut fields = vec![
            (
                "reference_path".to_string(),
                Json::string(ref_eff.to_string_lossy().to_string()),
            ),
            ("targets".to_string(), Json::Array(target_paths)),
        ];
        if let Some(ms) = optional_u64(body, "max_offset_ms", "sync_multicam")? {
            fields.push(("max_offset_ms".to_string(), Json::from(ms)));
        }
        if let Some(win) = optional_u64(body, "max_window_s", "sync_multicam")? {
            fields.push(("max_window_s".to_string(), Json::from(win)));
        }
        let mut result = self.host_call("sync_multicam", fields, 120_000)?;
        set(&mut result, "normalized_vfr", Json::Array(normalized));
        set(&mut result, "source_unmodified", Json::from(true));
        Ok(result)
    }

    fn resolve_sync_inputs(
        &self,
        ref_raw: &str,
        targets: &[Json],
        auto_cfr: bool,
    ) -> Result<(PathBuf, Vec<Json>, Vec<Json>), RouteError> {
        let workspace = self.workspace_root()?;
        let mut normalized = Vec::new();
        let ref_resolved = resolve_workspace_file(&workspace, ref_raw, "reference_path")?;
        let ref_eff = if auto_cfr {
            self.maybe_auto_cfr(ref_raw, &ref_resolved, &mut normalized)?
        } else {
            ref_resolved
        };
        let mut target_paths = Vec::new();
        for item in targets {
            let rel = item
                .as_str()
                .ok_or_else(|| bad_request("invalid_sync_request", "target must be a string"))?;
            let resolved = resolve_workspace_file(&workspace, rel, "sync target")?;
            let eff = if auto_cfr {
                self.maybe_auto_cfr(rel, &resolved, &mut normalized)?
            } else {
                resolved
            };
            target_paths.push(Json::string(eff.to_string_lossy().to_string()));
        }
        Ok((ref_eff, target_paths, normalized))
    }

    fn maybe_auto_cfr(
        &self,
        rel: &str,
        resolved: &Path,
        normalized: &mut Vec<Json>,
    ) -> Result<PathBuf, RouteError> {
        let probe = self.host_call(
            "probe",
            vec![(
                "path".to_string(),
                Json::string(resolved.to_string_lossy().to_string()),
            )],
            30_000,
        )?;
        let is_vfr = probe.get("vfr").and_then(Json::as_bool).unwrap_or(false);
        if !is_vfr {
            return Ok(resolved.to_path_buf());
        }
        let out_path = default_cfr_path(&self.app_data, resolved)?;
        let report = self.host_call(
            "normalize_vfr",
            vec![
                (
                    "path".to_string(),
                    Json::string(resolved.to_string_lossy().to_string()),
                ),
                (
                    "output_path".to_string(),
                    Json::string(out_path.to_string_lossy().to_string()),
                ),
            ],
            300_000,
        )?;
        let out_str = report
            .get("output_path")
            .and_then(Json::as_str)
            .map(PathBuf::from)
            .unwrap_or_else(|| resolved.to_path_buf());
        normalized.push(Json::object(vec![
            ("source", Json::string(rel)),
            ("output_path", Json::string(out_str.to_string_lossy())),
        ]));
        Ok(out_str)
    }

    pub fn match_script(&self, body: &Json) -> Result<Json, RouteError> {
        reject_unknown(
            body,
            &["script", "script_lines", "takes", "min_score"],
            "match_script",
        )?;
        let takes = body
            .get("takes")
            .and_then(Json::as_array)
            .filter(|items| !items.is_empty())
            .ok_or_else(|| bad_request("invalid_takes", "takes array is required"))?;
        let mut fields = Vec::new();
        if let Some(script) = body.get("script") {
            fields.push(("script".to_string(), script.clone()));
        }
        if let Some(lines) = body.get("script_lines") {
            fields.push(("script_lines".to_string(), lines.clone()));
        }
        if let Some(min_score) = body.get("min_score") {
            fields.push(("min_score".to_string(), min_score.clone()));
        }
        fields.push(("takes".to_string(), Json::Array(takes.to_vec())));
        self.host_call("match_script", fields, 60_000)
    }
}

fn resolve_cfr_output(
    app_data: &Path,
    workspace: &Path,
    body: &Json,
    source: &Path,
) -> Result<PathBuf, RouteError> {
    if let Some(rel) = optional_string(body, "output", "normalize_vfr")? {
        let target = safe_relative_output(workspace, &rel)?;
        if target == source {
            return Err(error(
                400,
                "output_overwrites_source",
                "output must not overwrite original source",
            ));
        }
        return Ok(target);
    }
    default_cfr_path(app_data, source)
}

fn default_cfr_path(app_data: &Path, source: &Path) -> Result<PathBuf, RouteError> {
    let digest = crate::sha256::sha256_file(source)
        .map_err(|err| error(500, "hash_failed", format!("cannot hash source: {err}")))?;
    let prefix: String = digest.chars().take(16).collect();
    let dir = app_data.join("media").join("normalized");
    let _ = std::fs::create_dir_all(&dir);
    Ok(dir.join(format!("{prefix}-cfr.mp4")))
}
