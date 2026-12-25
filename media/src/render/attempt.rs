//! One FFmpeg attempt: spawn, progress streaming, exit status and verification.

use std::collections::VecDeque;
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{ChildStderr, ChildStdout, Stdio};
use std::thread::{self, JoinHandle};

use serde_json::Value;

use crate::compile::{RenderPlan, RenderSpec};
use crate::error::{EngineError, EngineResult, io_error, is_disk_full_text};
use crate::verify::{self, VerifyReport};

use super::CancelHandle;
use super::events;
use super::progress::{ProgressClock, ProgressParser};

pub(super) enum AttemptResult {
    Completed(VerifyReport),
    VerificationFailed(VerifyReport),
    Failed(EngineError),
    Cancelled(Option<String>),
}

pub(super) fn run_attempt(
    spec: &RenderSpec,
    ffmpeg: &Path,
    ffprobe: &Path,
    plan: &RenderPlan,
    emit: &mut dyn FnMut(Value),
    cancel: &CancelHandle,
    clock: &ProgressClock,
) -> AttemptResult {
    let output = Path::new(&spec.output_path);
    if output.exists() {
        return AttemptResult::Failed(EngineError::new(
            "output_exists",
            format!("temporary output already exists: {}", output.display()),
        ));
    }
    let (stdout, stderr_thread) = match spawn_ffmpeg(spec, ffmpeg, plan, cancel) {
        Ok(spawned) => spawned,
        Err(_) if cancel.is_cancelled() => {
            return AttemptResult::Cancelled(cancel.reason());
        }
        Err(error) => return AttemptResult::Failed(error),
    };
    if let Some(stdout) = stdout {
        stream_progress(stdout, spec, plan, emit, clock);
    }
    let stderr_tail = stderr_thread.join().unwrap_or_default();
    let status = cancel.take_child().and_then(|mut child| child.wait().ok());
    if cancel.is_cancelled() {
        return AttemptResult::Cancelled(cancel.reason());
    }
    finish_attempt(spec, ffmpeg, ffprobe, plan, status, stderr_tail)
}

fn spawn_ffmpeg(
    spec: &RenderSpec,
    ffmpeg: &Path,
    plan: &RenderPlan,
    cancel: &CancelHandle,
) -> EngineResult<(Option<ChildStdout>, JoinHandle<String>)> {
    if let Err(error) = fs::create_dir_all(&spec.temp_dir) {
        return Err(io_error(
            "temp_dir_failed",
            format!("cannot create {}", spec.temp_dir),
            &error,
        ));
    }
    prepare_writes(spec, plan)?;
    let mut child = crate::proc::tool_command(ffmpeg)
        .args(&plan.args)
        .current_dir(&spec.temp_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| {
            EngineError::new(
                "engine_spawn_failed",
                format!("cannot start {}: {error}", ffmpeg.display()),
            )
        })?;
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    if !cancel.install_child(child) {
        return Err(EngineError::new(
            "cancelled",
            "render cancelled before start",
        ));
    }
    let stderr_thread = thread::spawn(move || read_stderr_tail(stderr));
    Ok((stdout, stderr_thread))
}

fn stream_progress(
    stdout: ChildStdout,
    spec: &RenderSpec,
    plan: &RenderPlan,
    emit: &mut dyn FnMut(Value),
    clock: &ProgressClock,
) {
    let mut parser = ProgressParser::default();
    for line in BufReader::new(stdout).lines() {
        let Ok(line) = line else {
            break;
        };
        if let Some(sample) = parser.feed_line(&line) {
            let progress = sample.progress_us.min(plan.total_us);
            clock.tick();
            events::emit_progress(emit, spec, plan, progress, &sample);
        }
    }
}

fn finish_attempt(
    spec: &RenderSpec,
    ffmpeg: &Path,
    ffprobe: &Path,
    plan: &RenderPlan,
    status: Option<std::process::ExitStatus>,
    stderr_tail: String,
) -> AttemptResult {
    let output = Path::new(&spec.output_path);
    let success = status.is_some_and(|status| status.success());
    if !success {
        let code = status.and_then(|status| status.code());
        let detail = events::truncate(&stderr_tail, 1200);
        if is_disk_full_text(&stderr_tail) {
            return AttemptResult::Failed(EngineError::new(
                "disk_full",
                format!("ffmpeg ran out of disk space: {detail}"),
            ));
        }
        return AttemptResult::Failed(EngineError::new(
            "render_failed",
            format!("ffmpeg exited with {code:?}: {detail}"),
        ));
    }
    if spec.options.verify == Some(false) {
        if output.metadata().map(|meta| meta.len()).unwrap_or(0) > 0 {
            return AttemptResult::Completed(events::empty_verification());
        }
        return AttemptResult::Failed(EngineError::new(
            "render_failed",
            "ffmpeg succeeded but produced no output",
        ));
    }
    match verify::verify_file(
        ffmpeg,
        ffprobe,
        output,
        &plan.expect,
        Some(Path::new(&spec.temp_dir)),
    ) {
        Ok(report) if report.ok => AttemptResult::Completed(report),
        Ok(report) => AttemptResult::VerificationFailed(report),
        Err(error) => AttemptResult::Failed(error),
    }
}

fn prepare_writes(spec: &RenderSpec, plan: &RenderPlan) -> EngineResult<()> {
    for (path, content) in &plan.writes {
        if !path.starts_with(Path::new(&spec.temp_dir)) {
            return Err(EngineError::new(
                "invalid_render_spec",
                "caption output escapes the temp directory",
            ));
        }
        fs::write(path, content).map_err(|error| {
            io_error(
                "temp_dir_failed",
                format!("cannot write {}", path.display()),
                &error,
            )
        })?;
    }
    Ok(())
}

pub(super) fn cleanup_failed_outputs(spec: &RenderSpec, plan: &RenderPlan) {
    let _ = fs::remove_file(&spec.output_path);
    for (path, _) in &plan.writes {
        let _ = fs::remove_file(path);
    }
}

fn read_stderr_tail(stderr: Option<ChildStderr>) -> String {
    let Some(stderr) = stderr else {
        return String::new();
    };
    let mut lines: VecDeque<String> = VecDeque::new();
    for line in BufReader::new(stderr).lines() {
        let Ok(line) = line else {
            break;
        };
        if lines.len() == 40 {
            lines.pop_front();
        }
        lines.push_back(events::truncate(&line, 300));
    }
    lines.into_iter().collect::<Vec<_>>().join("\n")
}
