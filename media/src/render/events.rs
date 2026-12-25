//! Render event emission, outcome construction and summary helpers.

use std::time::Instant;

use serde_json::{Value, json};

use crate::compile::{RenderPlan, RenderSpec};
use crate::error::EngineError;
use crate::verify::VerifyReport;

use super::progress::ProgressSample;
use super::{Artifact, RenderOutcome};

pub(super) fn emit_progress(
    emit: &mut dyn FnMut(Value),
    spec: &RenderSpec,
    plan: &RenderPlan,
    progress_us: u64,
    sample: &ProgressSample,
) {
    let percent = if plan.total_us > 0 {
        (progress_us as f64 * 100.0 / plan.total_us as f64).min(100.0)
    } else {
        0.0
    };
    let eta_seconds = eta_seconds(plan.total_us, progress_us, sample.speed);
    emit(json!({
        "v": 1,
        "job_id": spec.job_id,
        "ev": "progress",
        "state": "rendering",
        "progress_us": progress_us,
        "total_us": plan.total_us,
        "percent": (percent * 10.0).round() / 10.0,
        "fps": sample.fps.map(|value| (value * 100.0).round() / 100.0),
        "speed": sample.speed.map(|value| (value * 100.0).round() / 100.0),
        "eta_seconds": eta_seconds,
        "encoder": plan.encoder.name,
        "mode": plan.mode,
    }));
}

fn eta_seconds(total_us: u64, progress_us: u64, speed: Option<f64>) -> Option<f64> {
    let speed = speed.filter(|value| *value > 0.0)?;
    let remaining = total_us.saturating_sub(progress_us) as f64 / 1_000_000.0;
    Some((remaining / speed * 10.0).round() / 10.0)
}

pub(super) fn emit_state(
    emit: &mut dyn FnMut(Value),
    job_id: &str,
    state: &str,
    plan: Option<&RenderPlan>,
) {
    let mut value = json!({"v": 1, "job_id": job_id, "ev": "state", "state": state});
    if let Some(plan) = plan {
        value["encoder"] = json!(plan.encoder.name);
        value["encoder_type"] = json!(plan.encoder.kind);
        value["mode"] = json!(plan.mode);
        value["total_us"] = json!(plan.total_us);
        value["width"] = json!(plan.output_width);
        value["height"] = json!(plan.output_height);
        value["captions"] = json!(plan.captions_mode);
        value["loudnorm_lufs"] = json!(plan.loudnorm_lufs);
    }
    emit(value);
}

pub(super) fn emit_terminal(emit: &mut dyn FnMut(Value), job_id: &str, outcome: &RenderOutcome) {
    emit(json!({
        "v": 1,
        "job_id": job_id,
        "ev": "terminal",
        "state": outcome.state,
        "error": outcome.error,
        "verification": outcome.verification,
        "artifacts": outcome.artifacts,
        "elapsed_ms": outcome.elapsed_ms,
        "encoder": outcome.encoder,
        "mode": outcome.mode,
        "fallbacks": outcome.fallbacks,
        "output_path": outcome.output_path,
        "summary": outcome.summary,
    }));
}

pub(super) fn completed_outcome(
    spec: &RenderSpec,
    plan: &RenderPlan,
    verification: VerifyReport,
    fallbacks: &[String],
    started: Instant,
) -> RenderOutcome {
    let mut summary = plan.summary.clone();
    let synthetic = spec.project.contains_synthetic_media();
    let sources = spec.project.synthetic_sources();
    if let Value::Object(ref mut map) = summary {
        map.insert("contains_synthetic_media".to_string(), json!(synthetic));
        if !sources.is_empty() {
            map.insert("synthetic_sources".to_string(), json!(sources));
        }
    } else if synthetic {
        summary = json!({
            "contains_synthetic_media": true,
            "synthetic_sources": sources,
        });
    }
    RenderOutcome {
        state: "completed".to_string(),
        error: None,
        verification: Some(verification),
        artifacts: artifacts_from(plan),
        elapsed_ms: started.elapsed().as_millis() as u64,
        encoder: plan.encoder.name.clone(),
        mode: plan.mode.clone(),
        fallbacks: fallbacks.to_vec(),
        output_path: Some(spec.output_path.clone()),
        summary,
    }
}

pub(super) fn cancelled_outcome(
    reason: Option<&str>,
    plan: &RenderPlan,
    fallbacks: &[String],
    started: Instant,
) -> RenderOutcome {
    let timed_out = matches!(reason, Some("engine_timeout") | Some("no_progress_timeout"));
    let code = if timed_out {
        reason.unwrap_or("engine_timeout")
    } else {
        "cancelled"
    };
    RenderOutcome {
        state: if timed_out {
            "failed".to_string()
        } else {
            "cancelled".to_string()
        },
        error: timed_out.then(|| EngineError::new(code, format!("render stopped: {code}"))),
        verification: None,
        artifacts: Vec::new(),
        elapsed_ms: started.elapsed().as_millis() as u64,
        encoder: plan.encoder.name.clone(),
        mode: plan.mode.clone(),
        fallbacks: fallbacks.to_vec(),
        output_path: None,
        summary: plan.summary.clone(),
    }
}

pub(super) fn failed_outcome(
    error: Option<EngineError>,
    verification: Option<VerifyReport>,
    plan: &RenderPlan,
    fallbacks: &[String],
    started: Instant,
) -> RenderOutcome {
    RenderOutcome {
        state: "failed".to_string(),
        error,
        verification,
        artifacts: Vec::new(),
        elapsed_ms: started.elapsed().as_millis() as u64,
        encoder: plan.encoder.name.clone(),
        mode: plan.mode.clone(),
        fallbacks: fallbacks.to_vec(),
        output_path: None,
        summary: plan.summary.clone(),
    }
}

pub(super) fn failed_without_plan(
    error: EngineError,
    fallbacks: Vec<String>,
    started: Instant,
) -> RenderOutcome {
    RenderOutcome {
        state: "failed".to_string(),
        error: Some(error),
        verification: None,
        artifacts: Vec::new(),
        elapsed_ms: started.elapsed().as_millis() as u64,
        encoder: "none".to_string(),
        mode: "none".to_string(),
        fallbacks,
        output_path: None,
        summary: Value::Null,
    }
}

fn artifacts_from(plan: &RenderPlan) -> Vec<Artifact> {
    plan.artifacts
        .iter()
        .map(|(kind, path)| Artifact {
            kind: kind.clone(),
            path: path.clone(),
        })
        .collect()
}

pub(super) fn failure_summary(report: &VerifyReport) -> String {
    let failed: Vec<String> = report
        .checks
        .iter()
        .filter(|check| !check.passed)
        .map(|check| format!("{}: {}", check.name, check.detail))
        .collect();
    let text = if failed.is_empty() {
        "verification failed".to_string()
    } else {
        format!("verification failed: {}", failed.join("; "))
    };
    truncate(&text, 1200)
}

pub(super) fn empty_verification() -> VerifyReport {
    VerifyReport {
        ok: true,
        checks: Vec::new(),
        duration_us: None,
        width: None,
        height: None,
        has_audio: true,
        loudness_lufs: None,
        probe: None,
    }
}

pub(super) fn truncate(text: &str, chars: usize) -> String {
    let trimmed = text.trim();
    let count = trimmed.chars().count();
    if count <= chars {
        trimmed.to_string()
    } else {
        trimmed.chars().skip(count - chars).collect()
    }
}
