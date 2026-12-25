//! Render request validation and job submission.

use std::sync::Arc;

use super::options::build_options;
use super::prepare::{JobIdentity, build_job, build_spec, enqueue, prepare_paths, prune_old_jobs};
use crate::json::Json;
use crate::media::config::MediaConfig;
use crate::media::jobs::JobRecord;
use crate::media::project;
use crate::media::sweep;
use crate::media::util::{bad_request, error, optional_string, reject_unknown, string_field};
use crate::media::{MediaService, RouteError};

const RENDER_FIELDS: &[&str] = &[
    "kind",
    "output",
    "overwrite",
    "options",
    "idempotency_key",
    "edit_plan_id",
];

impl MediaService {
    pub fn submit_render(
        self: &Arc<Self>,
        project_id: &str,
        body: &Json,
        header_key: Option<String>,
    ) -> Result<Json, RouteError> {
        reject_unknown(body, RENDER_FIELDS, "render request")?;
        let key = resolve_idempotency_key(body, header_key)?;
        if let Some(existing) = key.as_deref().and_then(|k| self.existing_idempotent_job(k)) {
            return Ok(existing);
        }
        let config = self.config()?.clone();
        if config.resolve_host_bin(&self.app_data).is_none() {
            return Err(error(
                503,
                "media_host_missing",
                "the hutch-media host binary was not found",
            ));
        }
        let scratch_root = config.scratch_root(&self.app_data);
        self.sweep_stale_scratch_once(&scratch_root);
        let (kind, overwrite, options) = parse_render_flags(body, &config)?;
        let edit_plan_id = optional_string(body, "edit_plan_id", "render request")?;
        crate::media::edit_plan::check_render_gate(
            &self.app_data,
            project_id,
            &kind,
            edit_plan_id.as_deref(),
        )?;
        let job =
            self.prepare_render_job(project_id, body, kind, overwrite, options, &scratch_root)?;
        let (job_id, base) = self.insert_job(job, key, config.max_jobs, config.queue_limit)?;
        let _ = self.publish_job_event(&job_id, base);
        self.dispatch_next();
        self.job_snapshot(&job_id)
    }

    fn prepare_render_job(
        &self,
        project_id: &str,
        body: &Json,
        kind: String,
        overwrite: bool,
        options: Json,
        scratch_root: &std::path::Path,
    ) -> Result<JobRecord, RouteError> {
        let workspace = self.workspace_root()?;
        let doc = project::load_project(&self.app_data, project_id)?;
        ensure_renderable(&doc)?;
        let total_us = project::media_duration_us(&doc);
        let asset_paths = resolve_asset_paths(&workspace, &doc)?;
        let seq = self
            .next_job
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
            + 1;
        let job_id = format!("job-{}-{seq}", crate::time::unix_millis());
        let default_output = format!("media-out/{project_id}/{kind}-{job_id}.mp4");
        let target = prepare_paths(
            body,
            &workspace,
            &asset_paths,
            &job_id,
            overwrite,
            scratch_root,
            &default_output,
        )?;
        let spec = build_spec(&job_id, doc, asset_paths, &target, &kind, options);
        let priority = if kind == "final" { 1 } else { 0 };
        Ok(build_job(
            JobIdentity {
                seq,
                id: job_id,
                project_id: project_id.to_string(),
                kind,
                total_us,
                priority,
            },
            target,
            spec,
        ))
    }

    fn sweep_stale_scratch_once(&self, scratch_root: &std::path::Path) {
        self.swept.call_once(|| {
            let removed = sweep::sweep(scratch_root);
            if removed > 0 {
                self.log_media(&format!("swept {removed} stale render scratch dir(s)"));
            }
        });
    }

    fn existing_idempotent_job(&self, key: &str) -> Option<Json> {
        let inner = lock(&self.inner);
        let job_id = inner.idempotency.get(key)?;
        inner.jobs.get(job_id).map(JobRecord::snapshot)
    }

    fn insert_job(
        self: &Arc<Self>,
        job: JobRecord,
        key: Option<String>,
        max_jobs: usize,
        queue_limit: usize,
    ) -> Result<(String, Json), RouteError> {
        let job_id = job.id.clone();
        let priority = job.priority;
        let mut inner = lock(&self.inner);
        if let Some(key) = &key
            && let Some(existing_id) = inner.idempotency.get(key)
            && let Some(existing) = inner.jobs.get(existing_id)
        {
            return Ok((existing_id.clone(), existing.snapshot()));
        }
        if inner.shutting_down {
            return Err(error(
                503,
                "media_unavailable",
                "the media service is shutting down",
            ));
        }
        if inner.running >= max_jobs && inner.queue.len() >= queue_limit {
            return Err(error(429, "queue_full", "the media job queue is full"));
        }
        prune_old_jobs(&mut inner);
        let base = job.event_base();
        inner.jobs.insert(job_id.clone(), job);
        if let Some(key) = key {
            inner.idempotency.insert(key, job_id.clone());
        }
        enqueue(&mut inner, &job_id, priority);
        Ok((job_id, base))
    }
}

fn resolve_idempotency_key(
    body: &Json,
    header_key: Option<String>,
) -> Result<Option<String>, RouteError> {
    let key = match header_key {
        Some(key) if !key.trim().is_empty() => Some(key.trim().to_string()),
        _ => optional_string(body, "idempotency_key", "render request")?
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty()),
    };
    if key.as_ref().is_some_and(|value| value.len() > 128) {
        return Err(bad_request(
            "invalid_request",
            "idempotency key is too long",
        ));
    }
    Ok(key)
}

fn parse_render_flags(
    body: &Json,
    config: &MediaConfig,
) -> Result<(String, bool, Json), RouteError> {
    let kind =
        optional_string(body, "kind", "render request")?.unwrap_or_else(|| "final".to_string());
    if !matches!(kind.as_str(), "final" | "preview" | "proxy") {
        return Err(bad_request(
            "invalid_render_options",
            "kind must be final, preview or proxy",
        ));
    }
    let overwrite = match body.get("overwrite") {
        None | Some(Json::Null) => false,
        Some(Json::Bool(flag)) => *flag,
        Some(_) => return Err(bad_request("invalid_field", "overwrite must be boolean")),
    };
    Ok((kind, overwrite, build_options(config, body)?))
}

fn ensure_renderable(doc: &Json) -> Result<(), RouteError> {
    let tracks = doc
        .get("tracks")
        .and_then(Json::as_array)
        .ok_or_else(|| bad_request("invalid_project", "tracks missing"))?;
    let has_clips = tracks
        .iter()
        .find(|track| track.get("kind").and_then(Json::as_str) == Some("video"))
        .and_then(|track| track.get("clips"))
        .and_then(Json::as_array)
        .is_some_and(|clips| !clips.is_empty());
    if !has_clips {
        return Err(bad_request(
            "empty_timeline",
            "project has no base video clips",
        ));
    }
    Ok(())
}

fn resolve_asset_paths(workspace: &std::path::Path, doc: &Json) -> Result<Json, RouteError> {
    let assets = doc
        .get("assets")
        .and_then(Json::as_object)
        .ok_or_else(|| bad_request("invalid_project", "assets missing"))?;
    let mut entries = Vec::new();
    for (id, asset) in assets {
        let path = string_field(asset, "path", "asset")?;
        let resolved = crate::media::util::resolve_workspace_file(workspace, &path, "asset")?;
        entries.push((
            id.clone(),
            Json::string(resolved.to_string_lossy().to_string()),
        ));
    }
    Ok(Json::Object(entries))
}

fn lock<T>(mutex: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|error| error.into_inner())
}
