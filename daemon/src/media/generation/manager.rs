//! Async generation job manager: idempotent submission, slot-limited worker
//! threads, cancellation, durable state, crash recovery and event publication.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::JoinHandle;

use crate::json::Json;
use crate::media::generation::context;
use crate::media::generation::error::GenError;
use crate::media::generation::manager_helpers::{
    build_new_job, recover_generation_jobs, resolve_idempotency_key, sanitized_request_json,
    spawn_worker,
};
use crate::media::generation::store::{self, JobRecord};
use crate::media::generation::types;
use crate::media::{MediaService, RouteError};
use crate::provider::SystemCredentials;

pub const MAX_RUNNING: usize = 2;
pub const MAX_RUNNING_PER_PROVIDER: usize = 2;
pub const MAX_QUEUED: usize = 16;
pub const JOB_TIMEOUT_MS: i64 = 15 * 60 * 1000;

pub struct GenerationManager {
    pub(crate) inner: Mutex<GenInner>,
    pub(crate) changed: Condvar,
}

pub(crate) struct GenInner {
    pub(crate) jobs: HashMap<String, JobRecord>,
    pub(crate) idempotency: HashMap<String, String>,
    pub(crate) running: usize,
    pub(crate) running_by_provider: HashMap<String, usize>,
    pub(crate) cancel_flags: HashMap<String, Arc<AtomicBool>>,
    pub(crate) handles: Vec<JoinHandle<()>>,
    pub(crate) shutting_down: bool,
}

impl Default for GenerationManager {
    fn default() -> Self {
        Self::new()
    }
}

impl GenerationManager {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(GenInner {
                jobs: HashMap::new(),
                idempotency: HashMap::new(),
                running: 0,
                running_by_provider: HashMap::new(),
                cancel_flags: HashMap::new(),
                handles: Vec::new(),
                shutting_down: false,
            }),
            changed: Condvar::new(),
        }
    }

    pub fn shutdown(&self) {
        let handles = {
            let mut inner = lock(&self.inner);
            inner.shutting_down = true;
            for flag in inner.cancel_flags.values() {
                flag.store(true, Ordering::SeqCst);
            }
            self.changed.notify_all();
            std::mem::take(&mut inner.handles)
        };
        for handle in handles {
            let _ = handle.join();
        }
    }
}

pub(super) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn to_route(error: GenError) -> RouteError {
    error.to_route()
}

fn idempotency_mismatch() -> RouteError {
    (
        409,
        "idempotency_key_reused".to_string(),
        "Idempotency-Key was reused with a different request body".to_string(),
    )
}

impl MediaService {
    pub(crate) fn recover_generations(self: &Arc<Self>) {
        recover_generation_jobs(self);
    }

    /// Parse, validate, authorize and enqueue one asynchronous media job.
    pub(crate) fn submit_generation(
        self: &Arc<Self>,
        body: &Json,
        header_key: Option<String>,
    ) -> Result<Json, RouteError> {
        let workspace = self.workspace_root()?;
        let mut request = types::parse_request(&self.app_data, &workspace, body)?;
        let key = resolve_idempotency_key(&mut request, header_key)?;
        let credentials = SystemCredentials::for_app_data(&self.app_data);
        let target = context::resolve_for_request(&self.app_data, &request, &credentials)
            .map_err(|error| error.to_route())?;
        context::enforce_billable_gate(self, &request, target.provider)
            .map_err(|error| error.to_route())?;
        let request_json = sanitized_request_json(&request);
        let digest = format!(
            "sha256:{}",
            crate::sha256::sha256_hex(request_json.to_string().as_bytes())
        );
        if let Some(key) = &key
            && let Some(existing) = self.existing_generation_idempotent(key, &digest)?
        {
            return Ok(existing);
        }
        let job = build_new_job(&request, &target, key.clone(), request_json, digest);
        let job_id = job.id.clone();
        if let Some(existing) = self.enqueue_generation(&job)? {
            return Ok(existing);
        }
        spawn_worker(self, &job_id);
        self.generation_publish(&job, "queued");
        self.generation_snapshot(&job_id)
    }

    fn enqueue_generation(&self, job: &JobRecord) -> Result<Option<Json>, RouteError> {
        let mut inner = lock(&self.generation.inner);
        if inner.shutting_down {
            return Err((
                503,
                "media_unavailable".to_string(),
                "media service is shutting down".to_string(),
            ));
        }
        let active = inner
            .jobs
            .values()
            .filter(|item| !item.is_terminal())
            .count();
        if active >= MAX_QUEUED {
            return Err((
                429,
                "generation_queue_full".to_string(),
                "generation queue is full".to_string(),
            ));
        }
        if let Some(key) = &job.idempotency_key
            && let Some(existing_id) = inner.idempotency.get(key)
            && let Some(existing) = inner.jobs.get(existing_id)
        {
            if existing.request_digest != job.request_digest {
                return Err(idempotency_mismatch());
            }
            return Ok(Some(existing.snapshot()));
        }
        store::save_job(&self.app_data, job).map_err(to_route)?;
        inner.jobs.insert(job.id.clone(), job.clone());
        let mut entries = Vec::new();
        if let Some(key) = job.idempotency_key.clone() {
            inner.idempotency.insert(key, job.id.clone());
            entries = inner
                .idempotency
                .iter()
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect();
        }
        if !entries.is_empty()
            && let Err(error) = store::save_idempotency(&self.app_data, &entries)
        {
            if let Some(key) = &job.idempotency_key {
                inner.idempotency.remove(key);
            }
            inner.jobs.remove(&job.id);
            let _ = std::fs::remove_file(store::job_path(&self.app_data, &job.id));
            return Err(to_route(error));
        }
        Ok(None)
    }

    fn existing_generation_idempotent(
        &self,
        key: &str,
        digest: &str,
    ) -> Result<Option<Json>, RouteError> {
        let inner = lock(&self.generation.inner);
        let existing = inner
            .idempotency
            .get(key)
            .and_then(|job_id| inner.jobs.get(job_id))
            .or_else(|| {
                inner
                    .jobs
                    .values()
                    .find(|job| job.idempotency_key.as_deref() == Some(key))
            });
        let Some(job) = existing else {
            return Ok(None);
        };
        if job.request_digest != digest {
            return Err(idempotency_mismatch());
        }
        Ok(Some(job.snapshot()))
    }

    pub(crate) fn generation_snapshot(&self, job_id: &str) -> Result<Json, RouteError> {
        let inner = lock(&self.generation.inner);
        inner
            .jobs
            .get(job_id)
            .map(JobRecord::snapshot)
            .ok_or_else(|| {
                (
                    404,
                    "generation_job_not_found".to_string(),
                    format!("no generation job {job_id}"),
                )
            })
    }

    pub(crate) fn generation_jobs(&self) -> Json {
        let inner = lock(&self.generation.inner);
        let mut jobs: Vec<&JobRecord> = inner.jobs.values().collect();
        jobs.sort_by(|left, right| right.created_at.cmp(&left.created_at));
        Json::object(vec![
            (
                "jobs",
                Json::Array(jobs.into_iter().map(JobRecord::snapshot).collect()),
            ),
            ("running", Json::from(inner.running)),
            (
                "in_flight",
                Json::from(inner.jobs.values().filter(|job| !job.is_terminal()).count()),
            ),
        ])
    }

    pub(crate) fn cancel_generation(self: &Arc<Self>, job_id: &str) -> Result<Json, RouteError> {
        let snapshot = {
            let mut inner = lock(&self.generation.inner);
            let flag = inner.cancel_flags.get(job_id).cloned();
            let Some(job) = inner.jobs.get_mut(job_id) else {
                return Err((
                    404,
                    "generation_job_not_found".to_string(),
                    format!("no generation job {job_id}"),
                ));
            };
            if job.is_terminal() {
                return Err((
                    409,
                    "job_terminal".to_string(),
                    format!("generation job {job_id} is already {}", job.state),
                ));
            }
            if !job.cancel_requested {
                job.cancel_requested = true;
                job.state = "cancelling".to_string();
                job.updated_at = crate::time::now_rfc3339();
                let _ = store::save_job(&self.app_data, job);
            }
            if let Some(flag) = flag {
                flag.store(true, Ordering::SeqCst);
            }
            job.snapshot()
        };
        self.generation.changed.notify_all();
        self.generation_publish_from_snapshot(&snapshot, "cancelling");
        Ok(snapshot)
    }

    pub(crate) fn generation_publish(&self, job: &JobRecord, event: &str) {
        self.generation_publish_from_snapshot(&job.snapshot(), event);
    }

    pub(crate) fn generation_publish_from_snapshot(&self, snapshot: &Json, event: &str) {
        let payload = snapshot.clone();
        let job_id = snapshot
            .get("job_id")
            .and_then(Json::as_str)
            .unwrap_or("")
            .to_string();
        self.global_events.publish("media.generation", |seq| {
            Json::object(vec![
                ("seq", Json::from(seq)),
                ("job_id", Json::string(&job_id)),
                ("event", Json::string(event)),
                ("generation", payload.clone()),
            ])
        });
    }

    pub(crate) fn generation_mark(
        &self,
        job_id: &str,
        update: impl FnOnce(&mut JobRecord),
    ) -> Option<JobRecord> {
        let job = {
            let mut inner = lock(&self.generation.inner);
            let job = inner.jobs.get_mut(job_id)?;
            update(job);
            job.updated_at = crate::time::now_rfc3339();
            let _ = store::save_job(&self.app_data, job);
            job.clone()
        };
        self.generation_publish(&job, "progress");
        Some(job)
    }

    pub(crate) fn generation_job_record(&self, job_id: &str) -> Option<JobRecord> {
        lock(&self.generation.inner).jobs.get(job_id).cloned()
    }

    pub(crate) fn generation_acquire_slot(
        &self,
        job_id: &str,
        provider: &str,
        cancel: &AtomicBool,
    ) -> Result<(), String> {
        let mut inner = lock(&self.generation.inner);
        loop {
            if inner.shutting_down {
                return Err("shutdown".to_string());
            }
            if cancel.load(Ordering::SeqCst) {
                return Err("cancelled".to_string());
            }
            if !inner.jobs.contains_key(job_id) {
                return Err("missing".to_string());
            }
            let provider_running = inner
                .running_by_provider
                .get(provider)
                .copied()
                .unwrap_or(0);
            if inner.running < MAX_RUNNING && provider_running < MAX_RUNNING_PER_PROVIDER {
                inner.running += 1;
                inner
                    .running_by_provider
                    .insert(provider.to_string(), provider_running + 1);
                return Ok(());
            }
            let (guard, _) = self
                .generation
                .changed
                .wait_timeout(inner, std::time::Duration::from_millis(100))
                .unwrap_or_else(|error| error.into_inner());
            inner = guard;
        }
    }

    pub(crate) fn generation_release_slot(&self, provider: &str) {
        let mut inner = lock(&self.generation.inner);
        inner.running = inner.running.saturating_sub(1);
        if let Some(count) = inner.running_by_provider.get_mut(provider) {
            *count = count.saturating_sub(1);
        }
        self.generation.changed.notify_all();
    }

    pub(crate) fn generation_record_terminal(&self, job: &JobRecord) {
        let raw = job.snapshot();
        let reason = format!("media generation {}", job.state);
        if let Err(error) =
            self.store
                .append_session_unmapped("media", "hutch:media.generation", &reason, raw)
        {
            self.log_media(&format!(
                "generation job {}: transcript record failed: {error}",
                job.id
            ));
        }
    }

    pub(crate) fn generation_flag_done(&self, job_id: &str) {
        let mut inner = lock(&self.generation.inner);
        inner.cancel_flags.remove(job_id);
    }
}
