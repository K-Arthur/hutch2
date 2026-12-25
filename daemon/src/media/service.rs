//! One-shot media service operations: config/capabilities, probe, analyze,
//! verify, thumbnail and OTIO export/import.

use std::path::{Path, PathBuf};

use crate::json::Json;
use crate::media::config::MediaConfig;
use crate::media::util::{
    bad_request, error, optional_f64, optional_u64, reject_unknown, resolve_workspace_file, set,
    string_field, workspace_root,
};
use crate::media::{MediaService, RouteError, util};

mod otio;
mod project_build;
mod projects;
mod thumbnail;
mod verify;

impl MediaService {
    pub(crate) fn config(&self) -> Result<&MediaConfig, RouteError> {
        self.config_cell
            .get_or_init(|| MediaConfig::load(&self.app_data))
            .as_ref()
            .map_err(|message| (500, "invalid_media_config".to_string(), message.clone()))
    }

    pub(crate) fn workspace_root(&self) -> Result<PathBuf, RouteError> {
        let workspace = self.policy.files().workspace.clone();
        workspace_root(&workspace)
    }

    pub(crate) fn host_bin(&self) -> Result<PathBuf, RouteError> {
        let config = self.config()?;
        config.resolve_host_bin(&self.app_data).ok_or_else(|| {
            error(
                503,
                "media_host_missing",
                "the hutch-media host binary was not found",
            )
        })
    }

    pub(crate) fn host_call(
        &self,
        command: &str,
        fields: Vec<(String, Json)>,
        timeout_ms: u64,
    ) -> Result<Json, RouteError> {
        let config = self.config()?.clone();
        let host_bin = self.host_bin()?;
        let request = crate::media::host::request_object(command, &config, fields);
        crate::media::host::one_shot(&host_bin, &request, timeout_ms)
    }

    pub fn capabilities(&self) -> Result<Json, RouteError> {
        {
            let cached = crate::media::lock(&self.capabilities);
            if let Some(value) = cached.as_ref() {
                return Ok(value.clone());
            }
        }
        let result = self.host_call("capabilities", Vec::new(), 30_000)?;
        *crate::media::lock(&self.capabilities) = Some(result.clone());
        Ok(result)
    }

    pub fn status(&self) -> Json {
        let config = self.config();
        let host_bin = config
            .as_ref()
            .ok()
            .and_then(|config| config.resolve_host_bin(&self.app_data));
        let available = host_bin.is_some();
        let (capabilities, engine_error) = self.engine_status(available);
        let inner = crate::media::lock(&self.inner);
        let counts = job_counts(&inner);
        Json::object(vec![
            ("available", Json::from(available)),
            (
                "host_bin",
                host_bin
                    .map(|path| Json::string(path.to_string_lossy().to_string()))
                    .unwrap_or(Json::Null),
            ),
            ("engine", capabilities),
            ("engine_error", engine_error),
            (
                "config",
                Json::Object(config_status(&config, &self.app_data)),
            ),
            ("running", Json::from(inner.running)),
            ("queued", Json::from(inner.queue.len())),
            ("total_jobs", Json::from(inner.jobs.len())),
            ("jobs_by_state", Json::Object(counts)),
        ])
    }

    fn engine_status(&self, available: bool) -> (Json, Json) {
        if !available {
            return (Json::Null, Json::Null);
        }
        match self.capabilities() {
            Ok(value) => (value, Json::Null),
            Err((status, code, message)) => (
                Json::Null,
                Json::object(vec![
                    ("status", Json::from(status)),
                    ("code", Json::string(code)),
                    ("message", Json::string(message)),
                ]),
            ),
        }
    }

    pub fn probe(&self, body: &Json) -> Result<Json, RouteError> {
        reject_unknown(body, &["path"], "probe request")?;
        let raw = string_field(body, "path", "probe request")?;
        let workspace = self.workspace_root()?;
        let resolved = resolve_workspace_file(&workspace, &raw, "probe input")?;
        let mut result = self.host_call(
            "probe",
            vec![(
                "path".to_string(),
                Json::string(resolved.to_string_lossy().to_string()),
            )],
            30_000,
        )?;
        if result.as_object().is_some() {
            let relative = util::relative_to_workspace(&workspace, &resolved)?;
            set(&mut result, "path", Json::string(relative));
        }
        Ok(result)
    }

    pub fn analyze(&self, body: &Json) -> Result<Json, RouteError> {
        reject_unknown(
            body,
            &["path", "silence_db", "min_silence_ms", "scene_threshold"],
            "analyze request",
        )?;
        let raw = string_field(body, "path", "analyze request")?;
        let workspace = self.workspace_root()?;
        let resolved = resolve_workspace_file(&workspace, &raw, "analyze input")?;
        let config = self.config()?.clone();
        let mut fields = vec![(
            "path".to_string(),
            Json::string(resolved.to_string_lossy().to_string()),
        )];
        if let Some(value) = optional_f64(body, "silence_db", "analyze request")? {
            fields.push(("silence_db".to_string(), Json::from(value)));
        }
        if let Some(value) = optional_u64(body, "min_silence_ms", "analyze request")? {
            fields.push(("min_silence_ms".to_string(), Json::from(value)));
        }
        if let Some(value) = optional_f64(body, "scene_threshold", "analyze request")? {
            fields.push(("scene_threshold".to_string(), Json::from(value)));
        }
        if let (Some(bin), Some(model)) = (&config.whisper_bin, &config.whisper_model) {
            fields.push((
                "whisper".to_string(),
                Json::object(vec![
                    ("bin", Json::string(bin)),
                    ("model", Json::string(model)),
                ]),
            ));
        }
        let temp_root = config.scratch_root(&self.app_data);
        let _ = std::fs::create_dir_all(&temp_root);
        fields.push((
            "temp_dir".to_string(),
            Json::string(temp_root.to_string_lossy().to_string()),
        ));
        fields.push(("timeout_ms".to_string(), Json::from(120_000u64)));
        let timeout = config.timeout_ms.max(120_000);
        let mut result = self.host_call("analyze", fields, timeout)?;
        if let Some(probe) = result.get_mut("probe")
            && probe.as_object().is_some()
        {
            let relative = util::relative_to_workspace(&workspace, &resolved)?;
            set(probe, "path", Json::string(relative));
        }
        Ok(result)
    }
}

pub(crate) fn resolve_asset_path(
    workspace: &Path,
    doc: &Json,
    asset_id: &str,
) -> Result<PathBuf, RouteError> {
    let asset = doc
        .get("assets")
        .and_then(|assets| assets.get(asset_id))
        .ok_or_else(|| bad_request("invalid_project", format!("unknown asset {asset_id}")))?;
    let path = asset
        .get("path")
        .and_then(Json::as_str)
        .ok_or_else(|| bad_request("invalid_project", format!("asset {asset_id} path missing")))?;
    resolve_workspace_file(workspace, path, "asset")
}

fn job_counts(inner: &crate::media::Inner) -> Vec<(String, Json)> {
    let mut counts: Vec<(String, i64)> = Vec::new();
    for job in inner.jobs.values() {
        if let Some(entry) = counts.iter_mut().find(|(state, _)| state == &job.state) {
            entry.1 += 1;
        } else {
            counts.push((job.state.clone(), 1));
        }
    }
    counts
        .into_iter()
        .map(|(state, count)| (state, Json::from(count.max(0))))
        .collect()
}

fn config_status(
    config: &Result<&MediaConfig, RouteError>,
    app_data: &Path,
) -> Vec<(String, Json)> {
    let mut entries = Vec::new();
    match config {
        Ok(config) => {
            entries.push(("max_jobs".to_string(), Json::from(config.max_jobs)));
            entries.push(("queue_limit".to_string(), Json::from(config.queue_limit)));
            entries.push(("timeout_ms".to_string(), Json::from(config.timeout_ms)));
            entries.push((
                "no_progress_timeout_ms".to_string(),
                Json::from(config.no_progress_timeout_ms),
            ));
            entries.push(("hw".to_string(), Json::string(&config.hw)));
            entries.push(("stream_copy".to_string(), Json::string(&config.stream_copy)));
            entries.push((
                "scratch_dir".to_string(),
                Json::string(config.scratch_root(app_data).to_string_lossy()),
            ));
            entries.push((
                "whisper_configured".to_string(),
                Json::from(config.whisper_bin.is_some() && config.whisper_model.is_some()),
            ));
        }
        Err((_, code, message)) => {
            entries.push(("error".to_string(), Json::string(code)));
            entries.push(("message".to_string(), Json::string(message)));
        }
    }
    entries
}
