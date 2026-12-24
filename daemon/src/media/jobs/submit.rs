//! Render request validation and job submission.

use std::path::PathBuf;
use std::sync::Arc;

use super::options::build_options;
use crate::json::Json;
use crate::media::config::MediaConfig;
use crate::media::events::EventLog;
use crate::media::jobs::{JobRecord, is_terminal};
use crate::media::project;
use crate::media::sweep;
use crate::media::util::{
    bad_request, error, optional_string, reject_unknown, safe_relative_output, string_field,
};
use crate::media::{MediaService, RouteError};

const MAX_JOBS: usize = 256;
const RENDER_FIELDS: &[&str] = &["kind", "output", "overwrite", "options", "idempotency_key"];

struct JobIdentity {
    seq: u64,
    id: String,
    project_id: String,
    kind: String,
    total_us: u64,
    priority: u8,
}

struct JobTarget {
    output_abs: PathBuf,
    output_rel: String,
    temp_output: PathBuf,
    temp_dir: PathBuf,
    overwrite: bool,
}

impl MediaService {
    pub fn submit_render(
        self: &Arc<Self>,
        project_id: &str,
        body: &Json,
        header_key: Option<String>,
    ) -> Result<Json, RouteError> {
        reject_unknown(body, RENDER_FIELDS, "render request")?;
        let key = resolve_idempotency_key(body, header_key)?;
        if let Some(key) = &key
            && let Some(existing) = self.existing_idempotent_job(key)
        {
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
        self.sweep_stale_scratch_once();
        let (kind, overwrite, options) = parse_render_flags(body, &config)?;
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
            &self.app_data,
            &default_output,
        )?;
        let spec = build_spec(&job_id, doc, asset_paths, &target, &kind, options);
        let priority = if kind == "final" { 1 } else { 0 };
        let identity = JobIdentity {
            seq,
            id: job_id.clone(),
            project_id: project_id.to_string(),
            kind,
            total_us,
            priority,
        };
        let job = build_job(identity, target, spec);
        let (job_id, base) = self.insert_job(job, key, config.max_jobs, config.queue_limit)?;
        let _ = self.publish_job_event(&job_id, base);
        self.dispatch_next();
        self.job_snapshot(&job_id)
    }

    /// Remove scratch dirs and temp outputs that a crashed daemon left behind.
    fn sweep_stale_scratch_once(&self) {
        self.swept.call_once(|| {
            let removed = sweep::sweep(&self.app_data);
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
    let base = tracks
        .iter()
        .find(|track| track.get("kind").and_then(Json::as_str) == Some("video"));
    let has_clips = base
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

fn prepare_paths(
    body: &Json,
    workspace: &std::path::Path,
    asset_paths: &Json,
    job_id: &str,
    overwrite: bool,
    app_data: &std::path::Path,
    default_output: &str,
) -> Result<JobTarget, RouteError> {
    let output_raw = optional_string(body, "output", "render request")?
        .unwrap_or_else(|| default_output.to_string());
    let output_abs = safe_relative_output(workspace, &output_raw)?;
    for (_, source) in asset_paths.as_object().unwrap_or(&[]) {
        if source
            .as_str()
            .is_some_and(|source| std::path::Path::new(source) == output_abs.as_path())
        {
            return Err(error(
                400,
                "output_overwrites_source",
                "render output must not overwrite a source asset",
            ));
        }
    }
    if output_abs.exists() && !overwrite {
        return Err(error(
            409,
            "output_exists",
            format!("output path already exists: {output_raw}"),
        ));
    }
    let output_rel = relative_output(workspace, &output_abs)?;
    let parent = output_abs
        .parent()
        .ok_or_else(|| error(400, "invalid_output", "output has no parent directory"))?;
    let temp_output = parent.join(format!(".{job_id}.tmp.mp4"));
    if temp_output.exists() {
        return Err(error(
            409,
            "output_exists",
            "temporary output path already exists",
        ));
    }
    let temp_dir = app_data.join("media").join("tmp").join(job_id);
    if temp_dir.exists() {
        let _ = std::fs::remove_dir_all(&temp_dir);
    }
    Ok(JobTarget {
        output_abs,
        output_rel,
        temp_output,
        temp_dir,
        overwrite,
    })
}

fn relative_output(
    workspace: &std::path::Path,
    output_abs: &std::path::Path,
) -> Result<String, RouteError> {
    output_abs
        .strip_prefix(workspace)
        .map(|path| path.to_string_lossy().replace('\\', "/"))
        .map_err(|_| {
            error(
                400,
                "path_outside_workspace",
                "output resolved outside workspace",
            )
        })
}

fn build_spec(
    job_id: &str,
    doc: Json,
    asset_paths: Json,
    target: &JobTarget,
    kind: &str,
    options: Json,
) -> Json {
    Json::object(vec![
        ("job_id", Json::string(job_id)),
        ("project", doc),
        ("asset_paths", asset_paths),
        (
            "output_path",
            Json::string(target.temp_output.to_string_lossy().to_string()),
        ),
        (
            "temp_dir",
            Json::string(target.temp_dir.to_string_lossy().to_string()),
        ),
        ("kind", Json::string(kind)),
        ("options", options),
    ])
}

fn build_job(identity: JobIdentity, target: JobTarget, spec: Json) -> JobRecord {
    JobRecord {
        seq: identity.seq,
        id: identity.id,
        project_id: identity.project_id,
        kind: identity.kind,
        state: "queued".to_string(),
        progress_us: 0,
        total_us: identity.total_us,
        percent: 0.0,
        fps: None,
        speed: None,
        eta_seconds: None,
        encoder: None,
        mode: None,
        fallbacks: Vec::new(),
        error: None,
        verification: None,
        output: None,
        artifacts: Vec::new(),
        cancelling: false,
        created_at: crate::time::now_rfc3339(),
        started_at: None,
        ended_at: None,
        elapsed_ms: None,
        summary: None,
        event_cursor: 0,
        events: Arc::new(EventLog::new()),
        priority: identity.priority,
        output_abs: target.output_abs,
        output_rel: target.output_rel,
        temp_output: target.temp_output,
        temp_dir: target.temp_dir,
        overwrite: target.overwrite,
        spec,
        control: None,
        started_instant: None,
    }
}

fn enqueue(inner: &mut crate::media::Inner, job_id: &str, priority: u8) {
    let jobs = &inner.jobs;
    let position = inner
        .queue
        .iter()
        .position(|queued| {
            jobs.get(queued)
                .map(|job| job.priority > priority)
                .unwrap_or(false)
        })
        .unwrap_or(inner.queue.len());
    inner.queue.insert(position, job_id.to_string());
}

fn prune_old_jobs(inner: &mut crate::media::Inner) {
    if inner.jobs.len() <= MAX_JOBS {
        return;
    }
    let mut terminal: Vec<(u64, String)> = inner
        .jobs
        .values()
        .filter(|job| is_terminal(&job.state))
        .map(|job| (job.seq, job.id.clone()))
        .collect();
    terminal.sort();
    let excess = inner.jobs.len().saturating_sub(MAX_JOBS);
    for (_, job_id) in terminal.into_iter().take(excess) {
        inner.jobs.remove(&job_id);
    }
}

fn lock<T>(mutex: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|error| error.into_inner())
}
