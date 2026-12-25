//! Render execution: progress pipe parsing, cancellation, timeouts, hardware
//! and stream-copy fallback, verification and terminal events.

mod attempt;
mod events;
mod progress;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::Value;

use crate::compile::{CompileControls, RenderSpec, build_plan};
use crate::error::EngineError;
use crate::pin::Capabilities;

use self::attempt::{AttemptResult, run_attempt};
use self::progress::ProgressClock;

const DEFAULT_TIMEOUT_MS: u64 = 600_000;
const DEFAULT_NO_PROGRESS_MS: u64 = 120_000;
const MAX_ATTEMPTS: usize = 3;

#[derive(Clone)]
pub struct CancelHandle {
    inner: Arc<CancelInner>,
}

struct CancelInner {
    cancelled: AtomicBool,
    reason: Mutex<Option<String>>,
    child: Mutex<Option<std::process::Child>>,
}

impl CancelHandle {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(CancelInner {
                cancelled: AtomicBool::new(false),
                reason: Mutex::new(None),
                child: Mutex::new(None),
            }),
        }
    }

    pub fn cancel(&self, reason: &str) {
        {
            let mut slot = lock(&self.inner.reason);
            if slot.is_none() {
                *slot = Some(reason.to_string());
            }
        }
        self.inner.cancelled.store(true, Ordering::SeqCst);
        let mut guard = lock(&self.inner.child);
        if let Some(mut child) = guard.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    fn install_child(&self, mut child: std::process::Child) -> bool {
        let mut guard = lock(&self.inner.child);
        if self.inner.cancelled.load(Ordering::SeqCst) {
            drop(guard);
            let _ = child.kill();
            let _ = child.wait();
            return false;
        }
        *guard = Some(child);
        true
    }

    fn take_child(&self) -> Option<std::process::Child> {
        lock(&self.inner.child).take()
    }

    pub fn is_cancelled(&self) -> bool {
        self.inner.cancelled.load(Ordering::SeqCst)
    }

    pub fn reason(&self) -> Option<String> {
        lock(&self.inner.reason).clone()
    }
}

impl Default for CancelHandle {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for CancelInner {
    fn drop(&mut self) {
        if let Some(mut child) = lock(&self.child).take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Artifact {
    pub kind: String,
    pub path: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct RenderOutcome {
    pub state: String,
    pub error: Option<EngineError>,
    pub verification: Option<crate::verify::VerifyReport>,
    pub artifacts: Vec<Artifact>,
    pub elapsed_ms: u64,
    pub encoder: String,
    pub mode: String,
    pub fallbacks: Vec<String>,
    pub output_path: Option<String>,
    pub summary: Value,
}

pub fn run_render(
    spec: &RenderSpec,
    ffmpeg: &std::path::Path,
    ffprobe: &std::path::Path,
    cap: &Capabilities,
    emit: &mut dyn FnMut(Value),
    cancel: &CancelHandle,
) -> RenderOutcome {
    let started = Instant::now();
    events::emit_state(emit, &spec.job_id, "probing", None);
    let overall_ms = spec.options.timeout_ms.unwrap_or(DEFAULT_TIMEOUT_MS);
    let no_progress_ms = spec
        .options
        .no_progress_timeout_ms
        .unwrap_or(DEFAULT_NO_PROGRESS_MS);
    let clock = ProgressClock::new(
        Duration::from_millis(overall_ms),
        Duration::from_millis(no_progress_ms),
    );
    let watchdog = clock.spawn_watchdog(cancel.clone());
    let mut controls = CompileControls::default();
    let mut fallbacks: Vec<String> = Vec::new();
    let outcome = drive_attempts(
        spec,
        ffmpeg,
        ffprobe,
        cap,
        emit,
        cancel,
        &clock,
        &mut controls,
        &mut fallbacks,
        started,
    );
    clock.finish();
    let _ = watchdog.join();
    let final_outcome = match outcome {
        Ok(outcome) => outcome,
        Err(error) => events::failed_without_plan(error, fallbacks, started),
    };
    events::emit_terminal(emit, &spec.job_id, &final_outcome);
    final_outcome
}

#[allow(clippy::too_many_arguments)]
fn drive_attempts(
    spec: &RenderSpec,
    ffmpeg: &std::path::Path,
    ffprobe: &std::path::Path,
    cap: &Capabilities,
    emit: &mut dyn FnMut(Value),
    cancel: &CancelHandle,
    clock: &ProgressClock,
    controls: &mut CompileControls,
    fallbacks: &mut Vec<String>,
    started: Instant,
) -> crate::error::EngineResult<RenderOutcome> {
    for _attempt in 0..MAX_ATTEMPTS {
        let plan = build_plan(spec, ffprobe, cap, *controls)?;
        events::emit_state(emit, &spec.job_id, "rendering", Some(&plan));
        let result = run_attempt(spec, ffmpeg, ffprobe, &plan, emit, cancel, clock);
        if let Some(outcome) = process_attempt(spec, plan, result, controls, fallbacks, started) {
            return Ok(outcome);
        }
    }
    Err(EngineError::new(
        "render_failed",
        "render exceeded retry attempts",
    ))
}

fn process_attempt(
    spec: &RenderSpec,
    plan: crate::compile::RenderPlan,
    result: AttemptResult,
    controls: &mut CompileControls,
    fallbacks: &mut Vec<String>,
    started: Instant,
) -> Option<RenderOutcome> {
    match result {
        AttemptResult::Completed(verification) => Some(events::completed_outcome(
            spec,
            &plan,
            verification,
            fallbacks,
            started,
        )),
        AttemptResult::Cancelled(reason) => {
            attempt::cleanup_failed_outputs(spec, &plan);
            Some(events::cancelled_outcome(
                reason.as_deref(),
                &plan,
                fallbacks,
                started,
            ))
        }
        AttemptResult::Failed(error) => {
            if error.code != "disk_full" && retry_or_fail(&plan, controls, fallbacks) {
                attempt::cleanup_failed_outputs(spec, &plan);
                return None;
            }
            if error.code != "output_exists" {
                attempt::cleanup_failed_outputs(spec, &plan);
            }
            Some(events::failed_outcome(
                Some(error),
                None,
                &plan,
                fallbacks,
                started,
            ))
        }
        AttemptResult::VerificationFailed(report) => {
            let error = EngineError::new("verification_failed", events::failure_summary(&report));
            if retry_or_fail(&plan, controls, fallbacks) {
                attempt::cleanup_failed_outputs(spec, &plan);
                return None;
            }
            attempt::cleanup_failed_outputs(spec, &plan);
            Some(events::failed_outcome(
                Some(error),
                Some(report),
                &plan,
                fallbacks,
                started,
            ))
        }
    }
}

fn retry_or_fail(
    plan: &crate::compile::RenderPlan,
    controls: &mut CompileControls,
    fallbacks: &mut Vec<String>,
) -> bool {
    if plan.mode == "stream_copy" && !controls.force_transcode {
        controls.force_transcode = true;
        fallbacks.push("stream_copy->transcode".to_string());
        return true;
    }
    if plan.encoder.is_hardware() && !controls.force_cpu {
        controls.force_cpu = true;
        fallbacks.push(format!("{}->cpu", plan.encoder.name));
        return true;
    }
    false
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|error| error.into_inner())
}
