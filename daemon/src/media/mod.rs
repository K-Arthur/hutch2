//! Hutch media/video service: owns the versioned edit project format,
//! timeline operations, render job lifecycle, SSE progress and agent tools.
//! All FFmpeg/FFprobe work runs in the separate lazy `hutch-media` host.

pub mod config;
pub mod edit_plan;
pub(crate) mod events;
pub mod generation;
mod host;
mod ingest;
mod jobs;
mod nle;
mod ops;
mod preflight;
pub(crate) mod project;
pub mod provenance;
pub mod providers;
pub mod qc;
mod runner;
mod service;
pub mod style;
mod sweep;
mod tools;
pub(crate) mod util;
mod validate;

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::json::Json;
use crate::policy::snapshot::PolicySnapshot;
use crate::store::Store;

use self::events::EventLog;
use self::jobs::JobRecord;

pub type RouteError = (u16, String, String);

type QueuedBase = (String, Json);
type ShutdownPlan = (Vec<QueuedBase>, Vec<runner::HostControl>);

pub(crate) struct Inner {
    pub(crate) jobs: HashMap<String, JobRecord>,
    pub(crate) queue: VecDeque<String>,
    pub(crate) running: usize,
    pub(crate) idempotency: HashMap<String, String>,
    pub(crate) shutting_down: bool,
}

pub struct MediaService {
    pub(crate) app_data: PathBuf,
    pub(crate) policy: Arc<PolicySnapshot>,
    pub(crate) store: Arc<Store>,
    pub(crate) config_cell: std::sync::OnceLock<Result<config::MediaConfig, String>>,
    pub(crate) generation: generation::GenerationManager,
    pub(crate) inner: Mutex<Inner>,
    pub(crate) changed: Condvar,
    pub(crate) global_events: Arc<EventLog>,
    pub(crate) next_job: AtomicU64,
    pub(crate) capabilities: Mutex<Option<Json>>,
    pub(crate) preflight_cache: Mutex<Option<(std::time::Instant, Json)>>,
    pub(crate) project_lock: Mutex<()>,
    pub(crate) handles: Mutex<Vec<(String, JoinHandle<()>)>>,
    /// Crash-debris sweep runs once per process, on the first render.
    pub(crate) swept: std::sync::Once,
}

impl MediaService {
    pub fn call_tool(self: &Arc<Self>, name: &str, args: &Json) -> Result<Json, RouteError> {
        tools::call(self, name, args)
    }

    /// Cheap constructor: no filesystem scan, host spawn or worker thread.
    pub(crate) fn new(app_data: PathBuf, policy: Arc<PolicySnapshot>, store: Arc<Store>) -> Self {
        Self {
            app_data,
            policy,
            store,
            config_cell: std::sync::OnceLock::new(),
            generation: generation::GenerationManager::new(),
            inner: Mutex::new(Inner {
                jobs: HashMap::new(),
                queue: VecDeque::new(),
                running: 0,
                idempotency: HashMap::new(),
                shutting_down: false,
            }),
            changed: Condvar::new(),
            global_events: Arc::new(EventLog::new()),
            next_job: AtomicU64::new(0),
            capabilities: Mutex::new(None),
            preflight_cache: Mutex::new(None),
            project_lock: Mutex::new(()),
            handles: Mutex::new(Vec::new()),
            swept: std::sync::Once::new(),
        }
    }

    pub(crate) fn log_media(&self, message: &str) {
        let path = self.app_data.join("logs").join("media.log");
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(metadata) = std::fs::metadata(&path)
            && metadata.len() > 1_048_576
        {
            let _ = std::fs::remove_file(&path);
        }
        let line = format!(
            "{} {}\n",
            crate::time::now_rfc3339(),
            message.replace(['\r', '\n'], " ")
        );
        use std::io::Write as _;
        if let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
        {
            let _ = file.write_all(line.as_bytes());
        }
    }

    pub fn shutdown(&self) {
        self.generation.shutdown();
        let Some((queued_bases, controls)) = self.begin_shutdown() else {
            return;
        };
        for (job_id, base) in queued_bases {
            let _ = self.publish_job_event(&job_id, base.clone());
            self.record_terminal(&job_id, &base);
        }
        for control in controls {
            control.cancel("cancelled");
        }
        self.wait_for_running();
        self.join_worker_handles();
        self.global_events.close();
    }

    fn begin_shutdown(&self) -> Option<ShutdownPlan> {
        let mut inner = lock(&self.inner);
        if inner.shutting_down {
            return None;
        }
        inner.shutting_down = true;
        let now = crate::time::now_rfc3339();
        let queued: Vec<String> = inner.queue.drain(..).collect();
        let mut queued_bases = Vec::new();
        for job_id in queued {
            if let Some(job) = inner.jobs.get_mut(&job_id)
                && !jobs::is_terminal(&job.state)
            {
                cancel_job_record(job, &now);
                queued_bases.push((job_id, job.event_base()));
            }
        }
        let mut controls = Vec::new();
        for job in inner.jobs.values_mut() {
            if !jobs::is_terminal(&job.state) {
                job.cancelling = true;
                if let Some(control) = job.control.clone() {
                    controls.push(control);
                }
            }
        }
        Some((queued_bases, controls))
    }

    fn wait_for_running(&self) {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let mut inner = lock(&self.inner);
            if inner.running == 0 {
                return;
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                for job in inner.jobs.values_mut() {
                    if let Some(control) = job.control.take() {
                        control.kill_now();
                    }
                }
                return;
            }
            let (guard, _) = self
                .changed
                .wait_timeout(inner, remaining.min(Duration::from_millis(200)))
                .unwrap_or_else(|error| error.into_inner());
            inner = guard;
        }
    }

    fn join_worker_handles(&self) {
        let handles = {
            let mut handles = lock(&self.handles);
            std::mem::take(&mut *handles)
        };
        for (_, handle) in handles {
            let _ = handle.join();
        }
    }
}

fn cancel_job_record(job: &mut jobs::JobRecord, now: &str) {
    job.state = "cancelled".to_string();
    job.cancelling = false;
    job.ended_at = Some(now.to_string());
    job.elapsed_ms = Some(0);
    job.control = None;
    let _ = std::fs::remove_file(&job.temp_output);
    let _ = std::fs::remove_dir_all(&job.temp_dir);
}

impl Drop for MediaService {
    fn drop(&mut self) {
        self.shutdown();
    }
}

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|error| error.into_inner())
}

pub fn catalog() -> Json {
    tools::list()
}
