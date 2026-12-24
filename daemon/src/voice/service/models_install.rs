//! Model install/delete routes and the installer output watcher. Progress
//! arrives as JSON lines on the installer's stdout and is published as
//! `voice.model` events on the global voice event stream.

use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, ChildStderr, ChildStdout};
use std::sync::{Arc, Mutex, Weak};
use std::thread;

use crate::json::Json;
use crate::voice::{RouteError, VoiceService, host, models};

use super::lock;

pub(crate) struct ModelJob {
    pub(super) job_id: String,
    pub(super) model_id: String,
    pub(super) state: String,
    pub(super) phase: String,
    pub(super) bytes_done: u64,
    pub(super) bytes_total: u64,
    pub(super) error: Option<String>,
    pub(super) child: Arc<Mutex<Option<Child>>>,
}

impl ModelJob {
    pub(super) fn to_json(&self) -> Json {
        Json::object(vec![
            ("job_id", Json::string(&self.job_id)),
            ("model_id", Json::string(&self.model_id)),
            ("state", Json::string(&self.state)),
            ("phase", Json::string(&self.phase)),
            ("bytes_done", Json::from(self.bytes_done)),
            ("bytes_total", Json::from(self.bytes_total)),
            (
                "error",
                match &self.error {
                    Some(message) => Json::string(message),
                    None => Json::Null,
                },
            ),
        ])
    }
}

impl VoiceService {
    pub fn start_install(
        self: &Arc<Self>,
        id: &str,
        source: Option<PathBuf>,
    ) -> Result<(u16, Json), RouteError> {
        let entry = models::find_model(id).ok_or_else(|| unknown_model(id))?;
        self.check_install_allowed(id)?;
        let binary = host::resolve_binary(&self.app_data).ok_or_else(|| {
            (
                503,
                "voice_engine_missing".to_string(),
                "the hutch-voice host binary was not found".to_string(),
            )
        })?;
        let mut child = models::spawn_install(&binary, &self.app_data, &entry, source.as_deref())
            .map_err(|message| (503, "voice_engine_missing".to_string(), message))?;
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        let job_id = format!(
            "install-{}-{}",
            id,
            self.next_job
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
                + 1
        );
        let job = build_job(&job_id, id, entry.bytes, child);
        let response = job.to_json();
        let slot = Arc::clone(&job.child);
        {
            let mut inner = lock(&self.inner);
            inner.jobs.insert(id.to_string(), job);
        }
        publish_progress(self, &job_id, id, "downloading", 0, entry.bytes, None);
        let weak = Arc::downgrade(self);
        let watch_id = id.to_string();
        thread::spawn(move || {
            watcher(weak, job_id, watch_id, stdout, stderr, slot, entry.bytes);
        });
        Ok((202, response))
    }

    fn check_install_allowed(&self, id: &str) -> Result<(), RouteError> {
        let inner = lock(&self.inner);
        if inner.shutting_down {
            return Err((
                503,
                "voice_unavailable".to_string(),
                "the daemon is shutting down".to_string(),
            ));
        }
        if inner
            .jobs
            .values()
            .any(|job| job.model_id == id && !matches!(job.state.as_str(), "installed" | "failed"))
        {
            return Err((
                409,
                "voice_model_install_active".to_string(),
                format!("model {id} is already installing"),
            ));
        }
        Ok(())
    }

    pub fn delete_model(&self, id: &str) -> Result<(), RouteError> {
        let entry = models::find_model(id).ok_or_else(|| unknown_model(id))?;
        {
            let inner = lock(&self.inner);
            if inner.session.is_some() {
                return Err((
                    409,
                    "voice_model_in_use".to_string(),
                    "stop the active voice session before deleting a model".to_string(),
                ));
            }
            if inner
                .jobs
                .get(id)
                .is_some_and(|job| !matches!(job.state.as_str(), "installed" | "failed"))
            {
                return Err((
                    409,
                    "voice_model_in_use".to_string(),
                    format!("model {id} is installing"),
                ));
            }
        }
        models::remove_model(&self.app_data, &entry.id)
            .map_err(|error| (500, "voice_model_io".to_string(), error))
    }
}

fn unknown_model(id: &str) -> RouteError {
    (
        404,
        "voice_model_unknown".to_string(),
        format!("unknown voice model {id}"),
    )
}

fn build_job(job_id: &str, id: &str, bytes: u64, child: Child) -> ModelJob {
    ModelJob {
        job_id: job_id.to_string(),
        model_id: id.to_string(),
        state: "downloading".to_string(),
        phase: "downloading".to_string(),
        bytes_done: 0,
        bytes_total: bytes,
        error: None,
        child: Arc::new(Mutex::new(Some(child))),
    }
}

fn watcher(
    weak: Weak<VoiceService>,
    job_id: String,
    model_id: String,
    stdout: Option<ChildStdout>,
    stderr: Option<ChildStderr>,
    slot: Arc<Mutex<Option<Child>>>,
    total: u64,
) {
    let failed_line = pump_progress(&weak, &job_id, &model_id, stdout, total);
    let status = {
        let mut guard = lock(&slot);
        guard.take().and_then(|mut child| child.wait().ok())
    };
    let Some(service) = weak.upgrade() else {
        return;
    };
    if lock(&service.inner).shutting_down {
        return;
    }
    if status.is_some_and(|status| status.success()) {
        publish_progress(
            &service,
            &job_id,
            &model_id,
            "installed",
            total,
            total,
            None,
        );
        return;
    }
    let detail = failed_line.unwrap_or_else(|| stderr_detail(stderr));
    publish_progress(
        &service,
        &job_id,
        &model_id,
        "failed",
        total,
        total,
        Some(detail),
    );
}

fn pump_progress(
    weak: &Weak<VoiceService>,
    job_id: &str,
    model_id: &str,
    stdout: Option<ChildStdout>,
    total: u64,
) -> Option<String> {
    let mut failed = None;
    let stdout = stdout?;
    for line in BufReader::new(stdout).lines().map_while(Result::ok) {
        let Some((mid, phase, done, total_line, message)) = models::parse_progress(&line) else {
            continue;
        };
        if mid != model_id {
            continue;
        }
        if phase == "failed" {
            failed = message.clone();
        }
        let Some(service) = weak.upgrade() else {
            return failed;
        };
        publish_progress(
            &service,
            job_id,
            model_id,
            &phase,
            done,
            total_line.max(total),
            message,
        );
    }
    failed
}

fn stderr_detail(stderr: Option<ChildStderr>) -> String {
    let Some(stderr) = stderr else {
        return "voice model installer failed".to_string();
    };
    let mut text = String::new();
    for line in BufReader::new(stderr).lines().map_while(Result::ok) {
        text.push_str(&line);
        text.push(' ');
    }
    let trimmed = text.trim();
    if trimmed.is_empty() {
        "voice model installer failed".to_string()
    } else {
        trimmed.to_string()
    }
}

fn publish_progress(
    service: &Arc<VoiceService>,
    job_id: &str,
    model_id: &str,
    phase: &str,
    bytes_done: u64,
    bytes_total: u64,
    message: Option<String>,
) {
    let Some((state, error)) = update_job(
        service,
        job_id,
        model_id,
        phase,
        bytes_done,
        bytes_total,
        message,
    ) else {
        return;
    };
    service.global_events.publish("voice.model", |seq| {
        Json::object(vec![
            ("seq", Json::from(seq)),
            ("session_id", Json::Null),
            ("epoch", Json::from(0)),
            ("state", Json::string(&state)),
            ("model_id", Json::string(model_id)),
            ("job_id", Json::string(job_id)),
            ("phase", Json::string(phase)),
            ("bytes_done", Json::from(bytes_done)),
            ("bytes_total", Json::from(bytes_total)),
            (
                "error",
                match &error {
                    Some(message) => Json::string(message),
                    None => Json::Null,
                },
            ),
            ("at", Json::string(crate::time::now_rfc3339())),
        ])
    });
}

fn update_job(
    service: &Arc<VoiceService>,
    job_id: &str,
    model_id: &str,
    phase: &str,
    bytes_done: u64,
    bytes_total: u64,
    message: Option<String>,
) -> Option<(String, Option<String>)> {
    let mut inner = lock(&service.inner);
    let job = inner.jobs.get_mut(model_id)?;
    if job.job_id != job_id {
        return None;
    }
    if phase == "installed" && job.state == "installed" {
        return None;
    }
    job.phase = phase.to_string();
    job.bytes_done = bytes_done;
    job.bytes_total = bytes_total;
    job.state = match phase {
        "failed" => "failed".to_string(),
        "installed" => "installed".to_string(),
        other => other.to_string(),
    };
    job.error = if phase == "failed" {
        message.or_else(|| Some("model install failed".to_string()))
    } else {
        None
    };
    Some((job.state.clone(), job.error.clone()))
}
