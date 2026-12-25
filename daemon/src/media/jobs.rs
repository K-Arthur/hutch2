//! Job records, event publication, queue dispatch, cancellation and terminal
//! transition (output rename, temp cleanup, transcript record).

mod finish;
mod options;
mod prepare;
mod submit;
mod worker;

use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, MutexGuard};
use std::time::Instant;

use crate::json::Json;
use crate::media::MediaService;
use crate::media::RouteError;
use crate::media::events::{EventLog, MediaEvent};
use crate::media::runner::HostControl;
use crate::media::util::error;

pub fn is_terminal(state: &str) -> bool {
    matches!(state, "completed" | "failed" | "cancelled")
}

pub struct JobRecord {
    pub seq: u64,
    pub id: String,
    pub project_id: String,
    pub kind: String,
    pub state: String,
    pub progress_us: u64,
    pub total_us: u64,
    pub percent: f64,
    pub fps: Option<f64>,
    pub speed: Option<f64>,
    pub eta_seconds: Option<f64>,
    pub encoder: Option<String>,
    pub mode: Option<String>,
    pub fallbacks: Vec<String>,
    pub error: Option<Json>,
    pub verification: Option<Json>,
    pub output: Option<String>,
    pub artifacts: Vec<(String, String)>,
    pub cancelling: bool,
    pub created_at: String,
    pub started_at: Option<String>,
    pub ended_at: Option<String>,
    pub elapsed_ms: Option<u64>,
    pub summary: Option<Json>,
    pub event_cursor: u64,
    pub events: Arc<EventLog>,
    pub priority: u8,
    pub output_abs: PathBuf,
    pub output_rel: String,
    pub temp_output: PathBuf,
    pub temp_dir: PathBuf,
    pub overwrite: bool,
    pub spec: Json,
    pub control: Option<HostControl>,
    pub started_instant: Option<Instant>,
}

impl JobRecord {
    pub fn snapshot(&self) -> Json {
        self.event_base()
    }

    pub fn event_base(&self) -> Json {
        Json::object(vec![
            ("job_id", Json::string(&self.id)),
            ("project_id", Json::string(&self.project_id)),
            ("kind", Json::string(&self.kind)),
            ("state", Json::string(&self.state)),
            ("progress_us", Json::from(self.progress_us)),
            ("total_us", Json::from(self.total_us)),
            ("percent", Json::from(self.percent)),
            ("fps", optional_number(self.fps)),
            ("speed", optional_number(self.speed)),
            ("eta_seconds", optional_number(self.eta_seconds)),
            ("encoder", optional_string(&self.encoder)),
            ("mode", optional_string(&self.mode)),
            (
                "fallbacks",
                Json::Array(self.fallbacks.iter().map(Json::string).collect()),
            ),
            ("cancelling", Json::from(self.cancelling)),
            ("error", self.error.clone().unwrap_or(Json::Null)),
            (
                "verification",
                self.verification.clone().unwrap_or(Json::Null),
            ),
            ("output", optional_string(&self.output)),
            (
                "artifacts",
                Json::Array(
                    self.artifacts
                        .iter()
                        .map(|(kind, path)| {
                            Json::object(vec![
                                ("kind", Json::string(kind)),
                                ("path", Json::string(path)),
                            ])
                        })
                        .collect(),
                ),
            ),
            ("summary", self.summary.clone().unwrap_or(Json::Null)),
            ("created_at", Json::string(&self.created_at)),
            ("started_at", optional_string(&self.started_at)),
            ("ended_at", optional_string(&self.ended_at)),
            ("elapsed_ms", optional_u64_json(self.elapsed_ms)),
            ("event_cursor", Json::from(self.event_cursor)),
        ])
    }

    fn apply_host_event(&mut self, event: &Json) {
        let kind = event.get("ev").and_then(Json::as_str).unwrap_or("");
        if let Some(state) = event.get("state").and_then(Json::as_str)
            && matches!(state, "probing" | "rendering")
            && !is_terminal(&self.state)
        {
            self.state = state.to_string();
        }
        if kind == "state" {
            if let Some(total) = event.get("total_us").and_then(Json::as_u64) {
                self.total_us = total;
            }
            if let Some(encoder) = event.get("encoder").and_then(Json::as_str) {
                self.encoder = Some(encoder.to_string());
            }
            if let Some(mode) = event.get("mode").and_then(Json::as_str) {
                self.mode = Some(mode.to_string());
            }
        }
        if kind == "progress" {
            if let Some(progress) = event.get("progress_us").and_then(Json::as_u64) {
                self.progress_us = progress;
            }
            if let Some(total) = event.get("total_us").and_then(Json::as_u64) {
                self.total_us = total;
            }
            if let Some(percent) = event.get("percent").and_then(Json::as_f64) {
                self.percent = percent;
            }
            self.fps = event.get("fps").and_then(Json::as_f64);
            self.speed = event.get("speed").and_then(Json::as_f64);
            self.eta_seconds = event.get("eta_seconds").and_then(Json::as_f64);
            if let Some(encoder) = event.get("encoder").and_then(Json::as_str) {
                self.encoder = Some(encoder.to_string());
            }
            if let Some(mode) = event.get("mode").and_then(Json::as_str) {
                self.mode = Some(mode.to_string());
            }
        }
    }
}

fn optional_string(value: &Option<String>) -> Json {
    match value {
        Some(text) => Json::string(text),
        None => Json::Null,
    }
}

fn optional_number(value: Option<f64>) -> Json {
    match value {
        Some(number) => Json::from(number),
        None => Json::Null,
    }
}

fn optional_u64_json(value: Option<u64>) -> Json {
    match value {
        Some(number) => Json::from(number),
        None => Json::Null,
    }
}

impl MediaService {
    pub(crate) fn on_job_event(&self, job_id: &str, event: &Json) {
        let base = {
            let mut inner = lock(&self.inner);
            let Some(job) = inner.jobs.get_mut(job_id) else {
                return;
            };
            if is_terminal(&job.state) {
                return;
            }
            job.apply_host_event(event);
            job.event_base()
        };
        let _ = self.publish_job_event(job_id, base);
    }

    pub(crate) fn attach_control(&self, job_id: &str, control: HostControl) {
        let cancelling = {
            let mut inner = lock(&self.inner);
            let Some(job) = inner.jobs.get_mut(job_id) else {
                return;
            };
            if job.cancelling {
                true
            } else {
                job.control = Some(control.clone());
                false
            }
        };
        if cancelling {
            control.cancel("cancelled");
        }
    }

    pub(crate) fn publish_job_event(&self, job_id: &str, base: Json) -> u64 {
        let events = {
            let inner = lock(&self.inner);
            inner.jobs.get(job_id).map(|job| Arc::clone(&job.events))
        };
        let Some(events) = events else {
            return 0;
        };
        let job_seq = events.publish("media.job", |seq| {
            let mut payload = base.clone();
            crate::media::util::set(&mut payload, "seq", Json::from(seq));
            payload
        });
        self.global_events.publish("media.job", |seq| {
            let mut payload = base;
            crate::media::util::set(&mut payload, "seq", Json::from(seq));
            payload
        });
        let mut inner = lock(&self.inner);
        if let Some(job) = inner.jobs.get_mut(job_id) {
            job.event_cursor = job.event_cursor.max(job_seq);
        }
        job_seq
    }

    pub fn job_snapshot(&self, job_id: &str) -> Result<Json, RouteError> {
        let inner = lock(&self.inner);
        let job = inner
            .jobs
            .get(job_id)
            .ok_or_else(|| job_not_found(job_id))?;
        Ok(job.snapshot())
    }

    pub fn list_jobs(&self) -> Json {
        let inner = lock(&self.inner);
        let mut jobs: Vec<&JobRecord> = inner.jobs.values().collect();
        jobs.sort_by_key(|job| std::cmp::Reverse(job.seq));
        Json::Array(jobs.into_iter().map(JobRecord::snapshot).collect())
    }

    pub fn subscribe_job_events(
        &self,
        job_id: &str,
        after: u64,
    ) -> Result<(Vec<MediaEvent>, Receiver<MediaEvent>), RouteError> {
        let events = {
            let inner = lock(&self.inner);
            inner
                .jobs
                .get(job_id)
                .map(|job| Arc::clone(&job.events))
                .ok_or_else(|| job_not_found(job_id))?
        };
        Ok(events.subscribe(after))
    }

    pub fn subscribe_global_events(&self, after: u64) -> (Vec<MediaEvent>, Receiver<MediaEvent>) {
        self.global_events.subscribe(after)
    }

    pub fn cancel_job(self: &Arc<Self>, job_id: &str) -> Result<(u16, Json), RouteError> {
        let mut q_control: Option<HostControl> = None;
        let mut q_cancel: Option<Json> = None;
        let snapshot = {
            let mut inner = lock(&self.inner);
            let crate::media::Inner {
                jobs,
                queue,
                shutting_down: _,
                running: _,
                idempotency: _,
            } = &mut *inner;
            let Some(job) = jobs.get_mut(job_id) else {
                return Err(job_not_found(job_id));
            };
            if is_terminal(&job.state) {
                return Err(error(
                    409,
                    "job_terminal",
                    format!("job {job_id} already ended as {}", job.state),
                ));
            }
            job.cancelling = true;
            if job.state == "queued" && job.control.is_none() && job.started_instant.is_none() {
                queue.retain(|queued| queued != job_id);
                job.state = "cancelled".to_string();
                job.cancelling = false;
                job.ended_at = Some(crate::time::now_rfc3339());
                job.elapsed_ms = Some(0);
                cleanup_job_paths(&job.temp_output, &job.temp_dir);
                q_cancel = Some(job.event_base());
                job.snapshot()
            } else {
                q_control = job.control.clone();
                job.snapshot()
            }
        };
        if let Some(control) = q_control {
            control.cancel("cancelled");
        }
        if let Some(base) = q_cancel {
            let _ = self.publish_job_event(job_id, base.clone());
            self.record_terminal(job_id, &base);
            self.dispatch_next();
        }
        Ok((202, snapshot))
    }
}

pub(crate) fn cleanup_job_paths(temp_output: &Path, temp_dir: &Path) {
    let _ = std::fs::remove_file(temp_output);
    let _ = std::fs::remove_dir_all(temp_dir);
}

fn job_not_found(id: &str) -> RouteError {
    error(
        404,
        "job_not_found",
        format!("media job {id} does not exist"),
    )
}

pub(super) fn lock<T>(mutex: &std::sync::Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|error| error.into_inner())
}
