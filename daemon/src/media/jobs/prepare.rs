//! Job preparation helpers (path checks, spec/job structs, queue insertion)
//! split from `jobs/submit.rs` to stay well under the 400-line file limit.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::json::Json;
use crate::media::RouteError;
use crate::media::events::EventLog;
use crate::media::jobs::{JobRecord, is_terminal};
use crate::media::util::{error, optional_string, safe_relative_output};

const MAX_JOBS: usize = 256;

pub(super) struct JobIdentity {
    pub(super) seq: u64,
    pub(super) id: String,
    pub(super) project_id: String,
    pub(super) kind: String,
    pub(super) total_us: u64,
    pub(super) priority: u8,
}

pub(super) struct JobTarget {
    pub(super) output_abs: PathBuf,
    pub(super) output_rel: String,
    pub(super) temp_output: PathBuf,
    pub(super) temp_dir: PathBuf,
    pub(super) overwrite: bool,
}

pub(super) fn prepare_paths(
    body: &Json,
    workspace: &Path,
    asset_paths: &Json,
    job_id: &str,
    overwrite: bool,
    scratch_root: &Path,
    default_output: &str,
) -> Result<JobTarget, RouteError> {
    let output_raw = optional_string(body, "output", "render request")?
        .unwrap_or_else(|| default_output.to_string());
    let output_abs = safe_relative_output(workspace, &output_raw)?;
    for (_, source) in asset_paths.as_object().unwrap_or(&[]) {
        if source
            .as_str()
            .is_some_and(|source| Path::new(source) == output_abs.as_path())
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
    let temp_dir = scratch_root.join(job_id);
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

fn relative_output(workspace: &Path, output_abs: &Path) -> Result<String, RouteError> {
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

pub(super) fn build_spec(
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
            Json::string(target.temp_output.to_string_lossy()),
        ),
        ("temp_dir", Json::string(target.temp_dir.to_string_lossy())),
        ("kind", Json::string(kind)),
        ("options", options),
    ])
}

pub(super) fn build_job(identity: JobIdentity, target: JobTarget, spec: Json) -> JobRecord {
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

pub(super) fn enqueue(inner: &mut crate::media::Inner, job_id: &str, priority: u8) {
    let jobs = &inner.jobs;
    let position = inner
        .queue
        .iter()
        .position(|queued| jobs.get(queued).is_some_and(|job| job.priority > priority))
        .unwrap_or(inner.queue.len());
    inner.queue.insert(position, job_id.to_string());
}

pub(super) fn prune_old_jobs(inner: &mut crate::media::Inner) {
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
