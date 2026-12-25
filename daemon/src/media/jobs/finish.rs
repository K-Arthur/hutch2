//! Job terminal transition: field merge, output rename, cleanup, transcript.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::json::Json;
use crate::media::MediaService;
use crate::media::jobs::{JobRecord, cleanup_job_paths, lock};

struct TerminalFields {
    state: String,
    error: Option<Json>,
    verification: Option<Json>,
    artifacts: Vec<(String, String)>,
}

impl MediaService {
    pub(crate) fn finish_job(self: &Arc<Self>, job_id: &str, terminal: &Json) {
        let base = {
            let mut inner = lock(&self.inner);
            let crate::media::Inner { jobs, running, .. } = &mut *inner;
            let Some(job) = jobs.get_mut(job_id) else {
                return;
            };
            apply_terminal(job, terminal);
            let base = job.event_base();
            *running = running.saturating_sub(1);
            base
        };
        self.changed.notify_all();
        if base.get("state").and_then(Json::as_str) == Some("completed")
            && let Some(output) = base.get("output").and_then(Json::as_str)
            && let Some(summary) = base.get("summary")
            && summary
                .get("contains_synthetic_media")
                .and_then(Json::as_bool)
                == Some(true)
        {
            let project_id = base.get("project_id").and_then(Json::as_str).unwrap_or("");
            let sources = summary
                .get("synthetic_sources")
                .cloned()
                .unwrap_or_else(|| Json::Array(Vec::new()));
            let _ = crate::media::provenance::record_output_provenance(
                &self.app_data,
                output,
                project_id,
                sources,
            );
        }
        let _ = self.publish_job_event(job_id, base.clone());
        self.record_terminal(job_id, &base);
        self.dispatch_next();
    }

    pub(crate) fn record_terminal(&self, job_id: &str, base: &Json) {
        let raw = terminal_raw_record(base);
        let state = base.get("state").and_then(Json::as_str).unwrap_or("failed");
        if let Err(error) = self.store.append_session_unmapped(
            "media",
            "hutch:media",
            &format!("media job {state}"),
            raw,
        ) {
            self.log_media(&format!(
                "media job {job_id}: transcript record failed: {error}"
            ));
        }
    }
}

fn terminal_raw_record(base: &Json) -> Json {
    let allowed = [
        "job_id",
        "project_id",
        "kind",
        "state",
        "output",
        "error",
        "elapsed_ms",
        "encoder",
        "mode",
        "fallbacks",
        "artifacts",
    ];
    let mut entries = Vec::new();
    if let Some(items) = base.as_object() {
        for (key, value) in items {
            if allowed.contains(&key.as_str()) {
                entries.push((key.clone(), value.clone()));
            }
        }
    }
    if let Some(flag) = base
        .get("summary")
        .and_then(|s| s.get("contains_synthetic_media"))
        .and_then(Json::as_bool)
        && flag
    {
        entries.push(("contains_synthetic_media".to_string(), Json::from(true)));
    }
    Json::Object(entries)
}

fn apply_terminal(job: &mut JobRecord, terminal: &Json) {
    merge_terminal_meta(job, terminal);
    let host_state = terminal
        .get("state")
        .and_then(Json::as_str)
        .unwrap_or("failed");
    let mut fields = TerminalFields {
        state: if matches!(host_state, "completed" | "failed" | "cancelled") {
            host_state.to_string()
        } else {
            "failed".to_string()
        },
        error: terminal.get("error").cloned(),
        verification: terminal.get("verification").cloned(),
        artifacts: Vec::new(),
    };
    if fields.state == "completed" && verification_failed(&fields.verification) {
        fields.state = "failed".to_string();
        fields.error = Some(error_json(
            "verification_failed",
            "output verification failed",
        ));
    }
    if fields.state == "completed" {
        finalize_completed_state(job, terminal, &mut fields);
    }
    if fields.state != "completed" {
        settle_failed_state(job, &mut fields);
    }
    job.state = fields.state;
    job.error = fields.error;
    job.verification = fields.verification;
    job.artifacts = fields.artifacts;
    job.cancelling = false;
    job.control = None;
    job.ended_at = Some(crate::time::now_rfc3339());
    if job.elapsed_ms.is_none() {
        job.elapsed_ms = job
            .started_instant
            .map(|started| started.elapsed().as_millis() as u64);
    }
}

fn merge_terminal_meta(job: &mut JobRecord, terminal: &Json) {
    if let Some(encoder) = terminal.get("encoder").and_then(Json::as_str) {
        job.encoder = Some(encoder.to_string());
    }
    if let Some(mode) = terminal.get("mode").and_then(Json::as_str) {
        job.mode = Some(mode.to_string());
    }
    if let Some(items) = terminal.get("fallbacks").and_then(Json::as_array) {
        for item in items {
            if let Some(text) = item.as_str()
                && !job.fallbacks.iter().any(|existing| existing == text)
            {
                job.fallbacks.push(text.to_string());
            }
        }
    }
    if let Some(summary) = terminal.get("summary")
        && !matches!(summary, Json::Null)
    {
        job.summary = Some(summary.clone());
    }
    if let Some(elapsed) = terminal.get("elapsed_ms").and_then(Json::as_u64) {
        job.elapsed_ms = Some(elapsed);
    }
}

fn verification_failed(verification: &Option<Json>) -> bool {
    verification
        .as_ref()
        .is_some_and(|report| report.get("ok").and_then(Json::as_bool) != Some(true))
}

fn error_json(code: &str, message: &str) -> Json {
    Json::object(vec![
        ("code", Json::string(code)),
        ("message", Json::string(message)),
        ("retryable", Json::from(false)),
    ])
}

fn finalize_completed_state(job: &mut JobRecord, terminal: &Json, fields: &mut TerminalFields) {
    match finalize_completed(job, terminal) {
        Ok(moved) => {
            fields.artifacts = moved;
            job.output = Some(job.output_rel.clone());
            job.percent = 100.0;
        }
        Err(message) => {
            fields.state = "failed".to_string();
            fields.error = Some(error_json("output_finalize_failed", &message));
            fields.verification = None;
        }
    }
}

fn settle_failed_state(job: &mut JobRecord, fields: &mut TerminalFields) {
    cleanup_job_paths(&job.temp_output, &job.temp_dir);
    job.output = None;
    fields.artifacts.clear();
    if fields.state == "cancelled" {
        fields.error = None;
        fields.verification = None;
    } else if fields.error.is_none() {
        fields.error = Some(error_json(
            "render_failed",
            "render failed without an error",
        ));
    }
}

fn finalize_completed(job: &JobRecord, terminal: &Json) -> Result<Vec<(String, String)>, String> {
    if !job.temp_output.is_file() {
        return Err("host reported completion but the temporary output is missing".to_string());
    }
    let moves = plan_artifact_moves(job, terminal)?;
    replace_output(job)?;
    let mut artifacts = Vec::new();
    for (kind, source, destination, relative) in moves {
        if destination.exists() && job.overwrite {
            let _ = std::fs::remove_file(&destination);
        }
        if let Err(error) = std::fs::rename(&source, &destination) {
            let _ = std::fs::remove_file(&job.output_abs);
            return Err(format!("cannot move caption sidecar: {error}"));
        }
        artifacts.push((kind, relative));
    }
    let _ = std::fs::remove_dir_all(&job.temp_dir);
    Ok(artifacts)
}

fn plan_artifact_moves(
    job: &JobRecord,
    terminal: &Json,
) -> Result<Vec<(String, PathBuf, PathBuf, String)>, String> {
    let items = terminal
        .get("artifacts")
        .and_then(Json::as_array)
        .map(<[Json]>::to_vec)
        .unwrap_or_default();
    let mut moves = Vec::new();
    for item in items {
        let kind = item.get("kind").and_then(Json::as_str).unwrap_or("");
        let source = item.get("path").and_then(Json::as_str).unwrap_or("");
        if !matches!(kind, "srt" | "ass") {
            return Err(format!("unsupported caption artifact kind {kind}"));
        }
        let source_path = PathBuf::from(source);
        if !source_path.starts_with(&job.temp_dir) || !source_path.is_file() {
            return Err(format!(
                "caption artifact is missing or outside temp dir: {source}"
            ));
        }
        let destination = job.output_abs.with_extension(kind);
        if destination.exists() && !job.overwrite {
            return Err(format!(
                "caption sidecar already exists: {}",
                destination.display()
            ));
        }
        let relative = Path::new(&job.output_rel)
            .with_extension(kind)
            .to_string_lossy()
            .to_string();
        moves.push((kind.to_string(), source_path, destination, relative));
    }
    Ok(moves)
}

fn replace_output(job: &JobRecord) -> Result<(), String> {
    if job.output_abs.exists() {
        if job.overwrite {
            std::fs::remove_file(&job.output_abs)
                .map_err(|error| format!("cannot replace existing output: {error}"))?;
        } else {
            return Err("output path already exists".to_string());
        }
    }
    std::fs::rename(&job.temp_output, &job.output_abs)
        .map_err(|error| format!("cannot move output into place: {error}"))
}
