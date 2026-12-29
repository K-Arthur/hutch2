//! Recovery, worker spawning and request sanitization helpers for the
//! generation job manager.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use crate::json::Json;
use crate::media::generation::store::{self, JobRecord};
use crate::media::generation::types::GenerationRequest;
use crate::media::{MediaService, RouteError};

use super::context::ResolvedTarget;
use super::error::GenError;
use super::manager::{JOB_TIMEOUT_MS, lock};
use super::types::OutputKind;

/// Load persisted jobs, mark unacknowledged bills as failed without resubmit,
/// and resume polling for jobs that already hold a remote handle.
pub(super) fn recover_generation_jobs(service: &Arc<MediaService>) {
    let swept = crate::media::generation::artifacts::sweep_temp(&service.app_data);
    if swept > 0 {
        service.log_media(&format!("swept {swept} abandoned generation temp file(s)"));
    }
    let loaded = store::load_jobs(&service.app_data);
    let mut idempotency: Vec<(String, String)> = store::load_idempotency(&service.app_data);
    let mut resume = Vec::new();
    for mut job in loaded {
        if let Some(key) = &job.idempotency_key
            && !idempotency.iter().any(|(existing, _)| existing == key)
        {
            idempotency.push((key.clone(), job.id.clone()));
        }
        if !job.is_terminal() {
            if job.remote.is_some()
                && matches!(job.state.as_str(), "pending" | "running" | "downloading")
            {
                job.state = "pending".to_string();
                job.updated_at = crate::time::now_rfc3339();
                let _ = store::save_job(&service.app_data, &job);
                resume.push(job.id.clone());
            } else {
                job.state = "failed".to_string();
                job.error = Some(
                    GenError::new(
                        409,
                        "generation_interrupted",
                        "daemon restarted before the provider acknowledged the request; the job was not resubmitted to prevent duplicate billing",
                    )
                    .to_job_error(),
                );
                let ended = crate::time::now_rfc3339();
                job.ended_at = Some(ended.clone());
                job.updated_at = ended;
                let _ = store::save_job(&service.app_data, &job);
            }
        }
        let mut inner = lock(&service.generation.inner);
        inner.jobs.insert(job.id.clone(), job);
    }
    {
        let mut inner = lock(&service.generation.inner);
        inner.idempotency = idempotency.iter().cloned().collect();
    }
    let _ = store::save_idempotency(&service.app_data, &idempotency);
    for job_id in resume {
        spawn_worker(service, &job_id);
    }
}

pub(super) fn spawn_worker(service: &Arc<MediaService>, job_id: &str) {
    let cancel = Arc::new(AtomicBool::new(false));
    let mut inner = lock(&service.generation.inner);
    if inner.shutting_down || !inner.jobs.contains_key(job_id) {
        return;
    }
    let previous = inner
        .cancel_flags
        .insert(job_id.to_string(), Arc::clone(&cancel));
    if previous.is_some() {
        return;
    }
    let service = Arc::clone(service);
    let id = job_id.to_string();
    let handle = std::thread::spawn(move || {
        crate::media::generation::worker::run_generation_job(service, id, cancel);
    });
    inner.handles.push(handle);
}

pub(crate) fn sanitized_request_json(request: &GenerationRequest) -> Json {
    let mut fields = vec![
        ("provider", Json::string(&request.provider)),
        ("operation", Json::string(request.operation.as_str())),
        ("confirm_billable", Json::from(request.confirm_billable)),
    ];
    if let Some(account) = &request.account_id {
        fields.push(("account_id", Json::string(account)));
    }
    if let Some(model) = &request.model {
        fields.push(("model", Json::string(model)));
    }
    if !request.prompt.is_empty() {
        fields.push(("prompt", Json::string(&request.prompt)));
    }
    fields.extend(request_controls(request));
    fields.extend(request_inputs(request));
    Json::object(fields)
}

fn request_controls(request: &GenerationRequest) -> Vec<(&'static str, Json)> {
    let mut fields = Vec::new();
    if let Some(duration) = request.duration_s {
        fields.push(("duration_s", Json::from(duration)));
    }
    if let Some(value) = &request.resolution {
        fields.push(("resolution", Json::string(value)));
    }
    if let Some(value) = &request.aspect_ratio {
        fields.push(("aspect_ratio", Json::string(value)));
    }
    if let Some(value) = &request.voice {
        fields.push(("voice", Json::string(value)));
    }
    if let Some(value) = &request.language {
        fields.push(("language", Json::string(value)));
    }
    if let Some(value) = request.speakers {
        fields.push(("speakers", Json::from(u64::from(value))));
    }
    if request.diarize {
        fields.push(("diarize", Json::from(true)));
    }
    if let Some(value) = &request.style {
        fields.push(("style", Json::string(value)));
    }
    if let Some(value) = request.instrumental {
        fields.push(("instrumental", Json::from(value)));
    }
    if let Some(value) = &request.vocal {
        fields.push(("vocal", Json::string(value)));
    }
    if let Some(value) = &request.workflow {
        fields.push(("workflow", value.clone()));
    }
    fields
}

fn request_inputs(request: &GenerationRequest) -> Vec<(&'static str, Json)> {
    let mut fields = Vec::new();
    if let Some(input) = &request.input_image {
        fields.push(("input_image", Json::string(&input.relative)));
    }
    if !request.reference_images.is_empty() {
        fields.push((
            "reference_images",
            Json::Array(
                request
                    .reference_images
                    .iter()
                    .map(|input| Json::string(&input.relative))
                    .collect(),
            ),
        ));
    }
    if let Some(input) = &request.first_frame {
        fields.push(("first_frame", Json::string(&input.relative)));
    }
    if let Some(input) = &request.last_frame {
        fields.push(("last_frame", Json::string(&input.relative)));
    }
    if let Some(input) = &request.input_video {
        fields.push(("input_video", Json::string(&input.relative)));
    }
    if let Some(input) = &request.audio {
        fields.push(("audio", Json::string(&input.relative)));
    }
    if let Some(seed) = request.seed {
        fields.push(("seed", Json::from(seed)));
    }
    if let Some(key) = &request.idempotency_key {
        fields.push(("idempotency_key", Json::string(key)));
    }
    fields
}

pub(super) fn resolve_idempotency_key(
    request: &mut GenerationRequest,
    header_key: Option<String>,
) -> Result<Option<String>, RouteError> {
    let key = match header_key {
        Some(value) if !value.trim().is_empty() => Some(value.trim().to_string()),
        _ => request.idempotency_key.clone(),
    };
    if let Some(key) = &key
        && (key.len() > 128 || key.chars().any(|ch| ch.is_control() || ch.is_whitespace()))
    {
        return Err((
            400,
            "invalid_idempotency_key".to_string(),
            "idempotency key is malformed".to_string(),
        ));
    }
    request.idempotency_key = key.clone();
    Ok(key)
}

pub(super) fn build_new_job(
    request: &GenerationRequest,
    target: &ResolvedTarget,
    key: Option<String>,
    request_json: Json,
    digest: String,
) -> JobRecord {
    let now_ms = i64::try_from(crate::time::unix_millis()).unwrap_or(i64::MAX);
    let now = crate::time::now_rfc3339();
    JobRecord {
        id: JobRecord::new_id(),
        provider: target.provider.id.to_string(),
        account_id: target.account_id.clone(),
        operation: request.operation,
        model: request.model.clone(),
        state: "queued".to_string(),
        progress: None,
        request: request_json,
        request_digest: digest.clone(),
        idempotency_key: key,
        created_at: now.clone(),
        started_at: None,
        ended_at: None,
        updated_at: now.clone(),
        deadline_ms: Some(now_ms.saturating_add(JOB_TIMEOUT_MS)),
        remote: None,
        output: None,
        usage: Json::Null,
        error: None,
        provenance: Json::object(vec![
            ("provider", Json::string(target.provider.id)),
            ("operation", Json::string(request.operation.as_str())),
            ("model", Json::from(request.model.clone())),
            ("request_digest", Json::string(&digest)),
            (
                "account_id",
                Json::string(if target.provider.requires_key() {
                    target.account_id.clone()
                } else {
                    "local".to_string()
                }),
            ),
            ("requested_at", Json::string(now)),
            (
                "synthetic_media",
                Json::from(request.operation.output_kind() != OutputKind::Text),
            ),
        ]),
        cancel_requested: false,
    }
}
