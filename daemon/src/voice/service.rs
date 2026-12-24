//! Voice service core: lazy service state, status/models queries and shutdown.
//! Session control lives in `service/session.rs`; host events in
//! `service/events.rs`; model installs in `service/models_install.rs`.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};

use crate::json::Json;

use super::devices::DeviceSelection;
use super::events::EventLog;
use super::host;
use super::models;
use super::service::models_install::ModelJob;
use super::session::ActiveSession;
use super::{RouteError, VoiceRunHost};

mod devices;
mod events;
mod idle;
mod models_install;
mod preflight;
mod session;
mod turns;

pub struct VoiceService {
    pub(super) inner: Mutex<Inner>,
    pub(super) changed: Condvar,
    pub(super) app_data: PathBuf,
    pub(super) global_events: Arc<EventLog>,
    pub(super) runs: Mutex<Option<Arc<dyn VoiceRunHost>>>,
    pub(super) next_session: AtomicU64,
    pub(super) next_job: AtomicU64,
}

pub(super) struct Inner {
    pub(super) session: Option<ActiveSession>,
    pub(super) idempotency: HashMap<String, String>,
    pub(super) engine_version: Option<String>,
    pub(super) engine_running: bool,
    pub(super) jobs: HashMap<String, ModelJob>,
    pub(super) selection: Option<DeviceSelection>,
    pub(super) shutting_down: bool,
}

impl VoiceService {
    /// Cheap constructor: no filesystem scan, thread, process or model load.
    pub fn new(app_data: PathBuf) -> Self {
        Self {
            inner: Mutex::new(Inner {
                session: None,
                idempotency: HashMap::new(),
                engine_version: None,
                engine_running: false,
                jobs: HashMap::new(),
                selection: None,
                shutting_down: false,
            }),
            changed: Condvar::new(),
            app_data,
            global_events: Arc::new(EventLog::new()),
            runs: Mutex::new(None),
            next_session: AtomicU64::new(0),
            next_job: AtomicU64::new(0),
        }
    }

    pub fn attach_runs(&self, runs: Arc<dyn VoiceRunHost>) {
        *lock(&self.runs) = Some(runs);
    }

    pub(super) fn run_host(&self) -> Option<Arc<dyn VoiceRunHost>> {
        lock(&self.runs).clone()
    }

    pub fn status(&self) -> Json {
        let inner = lock(&self.inner);
        let jobs = jobs_json(&inner);
        let selection = inner.selection.clone().unwrap_or_default();
        Json::object(vec![
            (
                "available",
                Json::from(host::resolve_binary(&self.app_data).is_some()),
            ),
            ("engine_running", Json::from(inner.engine_running)),
            ("engine_version", optional(&inner.engine_version)),
            ("synthetic", Json::from(synthetic_env())),
            ("models", models::status_json(&self.app_data, &jobs)),
            (
                "active_session",
                inner
                    .session
                    .as_ref()
                    .map(ActiveSession::snapshot)
                    .unwrap_or(Json::Null),
            ),
            ("devices", selection.to_json()),
        ])
    }

    pub fn models_json(&self) -> Json {
        let inner = lock(&self.inner);
        let jobs = jobs_json(&inner);
        let entries: Vec<Json> = inner.jobs.values().map(ModelJob::to_json).collect();
        Json::object(vec![
            ("models", models::status_json(&self.app_data, &jobs)),
            ("jobs", Json::Array(entries)),
        ])
    }

    pub fn snapshot(&self, id: &str) -> Result<Json, RouteError> {
        let inner = lock(&self.inner);
        match &inner.session {
            Some(session) if session.id == id => Ok(session.snapshot()),
            _ => Err(not_found(id)),
        }
    }

    pub fn session_events(&self, id: &str) -> Result<Arc<EventLog>, RouteError> {
        let inner = lock(&self.inner);
        match &inner.session {
            Some(session) if session.id == id => Ok(Arc::clone(&session.events)),
            _ => Err(not_found(id)),
        }
    }

    pub fn global_events(&self) -> Arc<EventLog> {
        Arc::clone(&self.global_events)
    }

    pub fn shutdown(&self) {
        let (session, jobs) = {
            let mut inner = lock(&self.inner);
            if inner.shutting_down {
                return;
            }
            inner.shutting_down = true;
            (inner.session.take(), std::mem::take(&mut inner.jobs))
        };
        for job in jobs.values() {
            if let Some(mut child) = lock(&job.child).take() {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
        if let Some(session) = session {
            self.finish_session(session, true);
        }
        self.changed.notify_all();
    }
}

pub(super) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    match mutex.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

pub(super) fn synthetic_env() -> bool {
    std::env::var("HUTCH_VOICE_SYNTHETIC").is_ok_and(|value| value == "1" || value == "true")
}

fn jobs_json(inner: &Inner) -> Vec<(String, Json)> {
    inner
        .jobs
        .values()
        .map(|job| (job.model_id.clone(), job.to_json()))
        .collect()
}

fn optional(value: &Option<String>) -> Json {
    match value {
        Some(text) => Json::string(text),
        None => Json::Null,
    }
}

pub(super) fn not_found(id: &str) -> RouteError {
    (
        404,
        "voice_session_not_found".to_string(),
        format!("voice session {id} does not exist"),
    )
}
