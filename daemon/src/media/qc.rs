//! Verified `delivery-check` Self-QC service: runs `hutch-media delivery_check`,
//! saves contact sheets and `report.json` under `<app-data>/media/qc/<qc_id>/`,
//! and supports explicit finding confirmation/dismissal.

use std::path::{Path, PathBuf};

use crate::json::{self, Json};
use crate::media::util::{
    bad_request, error, optional_string, reject_unknown, resolve_workspace_file, set, string_field,
};
use crate::media::{MediaService, RouteError, validate};
use crate::supervisor::paths::write_atomic;

pub fn qc_dir(app_data: &Path, qc_id: &str) -> PathBuf {
    app_data.join("media").join("qc").join(qc_id)
}

pub fn qc_report_path(app_data: &Path, qc_id: &str) -> PathBuf {
    qc_dir(app_data, qc_id).join("report.json")
}

pub fn load_qc_report(app_data: &Path, qc_id: &str) -> Result<Json, RouteError> {
    if !validate::valid_id(qc_id) {
        return Err(bad_request("invalid_qc_id", "qc_id is malformed"));
    }
    let text = std::fs::read_to_string(qc_report_path(app_data, qc_id)).map_err(|_| {
        error(
            404,
            "qc_report_not_found",
            format!("QC report {qc_id} does not exist"),
        )
    })?;
    json::parse(&text).map_err(|err| error(500, "qc_corrupt", format!("{qc_id}: {err}")))
}

const QC_FIELDS: &[&str] = &[
    "path",
    "target_lufs",
    "lufs_tolerance_lu",
    "max_true_peak_dbtp",
    "max_sync_drift_ms",
    "reference_path",
    "safe_zone",
    "cues",
    "caption_margin_v",
    "caption_font_size",
];

fn build_qc_fields(
    workspace: &Path,
    resolved: &Path,
    evidence_dir: &Path,
    body: &Json,
) -> Result<Vec<(String, Json)>, RouteError> {
    let mut fields = vec![
        (
            "path".to_string(),
            Json::string(resolved.to_string_lossy().to_string()),
        ),
        (
            "evidence_dir".to_string(),
            Json::string(evidence_dir.to_string_lossy().to_string()),
        ),
    ];
    if let Some(ref_raw) = optional_string(body, "reference_path", "delivery_check")? {
        let ref_resolved = resolve_workspace_file(workspace, &ref_raw, "qc reference")?;
        fields.push((
            "reference_path".to_string(),
            Json::string(ref_resolved.to_string_lossy().to_string()),
        ));
    }
    for key in &QC_FIELDS[1..] {
        if *key == "reference_path" {
            continue;
        }
        if let Some(val) = body.get(key)
            && !matches!(val, Json::Null)
        {
            fields.push(((*key).to_string(), val.clone()));
        }
    }
    Ok(fields)
}

impl MediaService {
    pub fn delivery_check(&self, body: &Json) -> Result<Json, RouteError> {
        reject_unknown(body, QC_FIELDS, "delivery_check")?;
        let raw = string_field(body, "path", "delivery_check")?;
        let workspace = self.workspace_root()?;
        let resolved = resolve_workspace_file(&workspace, &raw, "qc input")?;
        let qc_id = format!("qc_{}", crate::time::unix_millis());
        let evidence_dir = qc_dir(&self.app_data, &qc_id);
        let _ = std::fs::create_dir_all(&evidence_dir);
        let fields = build_qc_fields(&workspace, &resolved, &evidence_dir, body)?;
        let mut report = self.host_call("delivery_check", fields, 120_000)?;
        set(&mut report, "qc_id", Json::string(&qc_id));
        set(&mut report, "path", Json::string(raw));
        set(
            &mut report,
            "checked_at",
            Json::string(crate::time::now_rfc3339()),
        );
        write_atomic(
            &qc_report_path(&self.app_data, &qc_id),
            &format!("{report}\n"),
        )
        .map_err(|err| error(500, "qc_write_failed", format!("cannot save report: {err}")))?;
        Ok(report)
    }

    pub fn qc_get(&self, qc_id: &str) -> Result<Json, RouteError> {
        load_qc_report(&self.app_data, qc_id)
    }

    pub fn qc_resolve(&self, qc_id: &str, body: &Json) -> Result<Json, RouteError> {
        reject_unknown(body, &["finding_id", "resolution", "note"], "qc_resolve")?;
        let finding_id = string_field(body, "finding_id", "qc_resolve")?;
        let resolution = string_field(body, "resolution", "qc_resolve")?;
        if !matches!(
            resolution.as_str(),
            "confirmed_defect" | "dismissed_intentional" | "pending"
        ) {
            return Err(bad_request(
                "invalid_resolution",
                "resolution must be confirmed_defect, dismissed_intentional or pending",
            ));
        }
        let mut report = load_qc_report(&self.app_data, qc_id)?;
        let Some(Json::Array(findings)) = report.get_mut("findings") else {
            return Err(error(404, "finding_not_found", "report has no findings"));
        };
        let Some(item) = findings
            .iter_mut()
            .find(|f| f.get("finding_id").and_then(Json::as_str) == Some(&finding_id))
        else {
            return Err(error(
                404,
                "finding_not_found",
                format!("finding {finding_id} not found"),
            ));
        };
        set(item, "resolution", Json::string(&resolution));
        if let Some(note) = body.get("note") {
            set(item, "note", note.clone());
        }
        let has_blocking = findings.iter().any(|f| {
            let sev = f.get("severity").and_then(Json::as_str).unwrap_or("warn");
            let res = f
                .get("resolution")
                .and_then(Json::as_str)
                .unwrap_or("pending");
            sev == "block" && res != "dismissed_intentional"
        });
        set(&mut report, "ok", Json::from(!has_blocking));
        set(&mut report, "ready_for_delivery", Json::from(!has_blocking));
        write_atomic(
            &qc_report_path(&self.app_data, qc_id),
            &format!("{report}\n"),
        )
        .map_err(|err| error(500, "qc_write_failed", format!("cannot save report: {err}")))?;
        Ok(report)
    }
}
