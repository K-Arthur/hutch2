//! Job finalization: artifact validation/storage, usage and provenance,
//! cancellation and failure transitions.

use std::sync::Arc;

use crate::json::Json;
use crate::media::MediaService;
use crate::media::generation::adapters::{self, MediaAdapter, ProviderOutput};
use crate::media::generation::artifacts;
use crate::media::generation::error::GenError;
use crate::media::generation::store::JobRecord;
use crate::media::generation::types::{GenerationRequest, OutputKind};

pub(super) fn finalize_output(
    service: &Arc<MediaService>,
    job: &JobRecord,
    request: &GenerationRequest,
    adapter: &dyn MediaAdapter,
    ctx: &adapters::AdapterContext<'_>,
    output: ProviderOutput,
    workspace: &std::path::Path,
) -> Result<(), GenError> {
    let kind = request.operation.output_kind();
    if kind == OutputKind::Text {
        return complete_text_output(service, job, &output);
    }
    mark_state(service, &job.id, "downloading", Some(100.0), |_| {});
    let bytes = fetch_bytes(adapter, ctx, &output)?;
    let (clean, meta) = artifacts::validate_output(service, kind, &bytes)?;
    let descriptor = artifact_descriptor(job, &output, &meta);
    let artifact =
        artifacts::store_artifact(&service.app_data, workspace, &clean, &meta, &descriptor)?;
    let output_json = Json::object(vec![
        ("kind", Json::string(kind.as_str())),
        ("artifact", artifact),
        (
            "provider_job_id",
            Json::from(output.provider_job_id.clone()),
        ),
    ]);
    complete_job(
        service,
        &job.id,
        output_json,
        output.usage.clone(),
        &output,
        Some(&meta),
    )
}

fn complete_text_output(
    service: &Arc<MediaService>,
    job: &JobRecord,
    output: &ProviderOutput,
) -> Result<(), GenError> {
    let text = output
        .text
        .clone()
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| {
            GenError::new(
                502,
                "generation_missing_output",
                "provider returned no text output",
            )
        })?;
    let output_json = Json::object(vec![
        ("kind", Json::string("text")),
        ("text", Json::string(text)),
    ]);
    complete_job(
        service,
        &job.id,
        output_json,
        output.usage.clone(),
        output,
        None,
    )
}

fn artifact_descriptor(
    job: &JobRecord,
    output: &ProviderOutput,
    meta: &artifacts::ArtifactMeta,
) -> Json {
    let mut descriptor = job.provenance.clone();
    if let Json::Object(entries) = &mut descriptor {
        entries.push((
            "provider_job_id".to_string(),
            Json::from(output.provider_job_id.clone()),
        ));
        entries.push(("seed".to_string(), Json::from(output.seed)));
        entries.push(("usage".to_string(), output.usage.clone()));
        entries.push(("mime".to_string(), Json::string(&meta.mime)));
        entries.push((
            "mime_hint".to_string(),
            Json::from(output.mime_hint.clone()),
        ));
        entries.push(("reported_width".to_string(), Json::from(output.width)));
        entries.push(("reported_height".to_string(), Json::from(output.height)));
    }
    descriptor
}

fn fetch_bytes(
    adapter: &dyn MediaAdapter,
    ctx: &adapters::AdapterContext<'_>,
    output: &ProviderOutput,
) -> Result<Vec<u8>, GenError> {
    if let Some(bytes) = &output.inline_bytes {
        if bytes.is_empty() {
            return Err(GenError::new(
                502,
                "generation_output_empty",
                "provider returned empty inline bytes",
            ));
        }
        return Ok(bytes.clone());
    }
    if let Some(data) = &output.inline_base64 {
        let clean = super::adapters::http::strip_data_uri(data);
        return crate::provider::image::decode_base64(clean).map_err(|_| {
            GenError::new(
                502,
                "provider_invalid_response",
                "provider returned invalid base64 output",
            )
        });
    }
    if output.download_url.is_some() {
        return adapter.download(output, ctx);
    }
    Err(GenError::new(
        502,
        "generation_missing_output",
        "provider completed without a media payload or download URL",
    ))
}

fn complete_job(
    service: &Arc<MediaService>,
    job_id: &str,
    output: Json,
    usage: Json,
    provider_output: &ProviderOutput,
    meta: Option<&artifacts::ArtifactMeta>,
) -> Result<(), GenError> {
    let ended = crate::time::now_rfc3339();
    let job = service
        .generation_mark(job_id, |record| {
            record.state = "completed".to_string();
            record.progress = Some(100.0);
            record.output = Some(output.clone());
            record.usage = usage.clone();
            record.error = None;
            record.ended_at = Some(ended.clone());
            record.cancel_requested = false;
            if let Json::Object(entries) = &mut record.provenance {
                entries.push(("completed_at".to_string(), Json::string(&ended)));
                entries.push((
                    "provider_job_id".to_string(),
                    Json::from(provider_output.provider_job_id.clone()),
                ));
                entries.push(("seed".to_string(), Json::from(provider_output.seed)));
                entries.push((
                    "width".to_string(),
                    Json::from(meta.and_then(|meta| meta.width).or(provider_output.width)),
                ));
                entries.push((
                    "height".to_string(),
                    Json::from(meta.and_then(|meta| meta.height).or(provider_output.height)),
                ));
                entries.push((
                    "duration_s".to_string(),
                    Json::from(
                        meta.and_then(|meta| meta.duration_s)
                            .or(provider_output.duration_s),
                    ),
                ));
                entries.push(("usage".to_string(), usage.clone()));
            }
        })
        .ok_or_else(|| GenError::new(500, "generation_job_missing", "job disappeared"))?;
    service.generation_publish(&job, "completed");
    service.generation_record_terminal(&job);
    Ok(())
}

pub(super) fn fail_job(
    service: &Arc<MediaService>,
    job_id: &str,
    error: &GenError,
) -> Result<(), GenError> {
    let ended = crate::time::now_rfc3339();
    let Some(job) = service.generation_mark(job_id, |record| {
        if record.is_terminal() {
            return;
        }
        record.state = "failed".to_string();
        record.error = Some(error.to_job_error());
        record.ended_at = Some(ended.clone());
        record.cancel_requested = false;
    }) else {
        return Ok(());
    };
    service.generation_publish(&job, "failed");
    service.generation_record_terminal(&job);
    Ok(())
}

pub(super) fn finish_cancelled(service: &Arc<MediaService>, job_id: &str) -> Result<(), GenError> {
    finish_cancelled_with_note(service, job_id, None)
}

pub(super) fn finish_cancelled_with_note(
    service: &Arc<MediaService>,
    job_id: &str,
    note: Option<String>,
) -> Result<(), GenError> {
    let ended = crate::time::now_rfc3339();
    let Some(job) = service.generation_mark(job_id, |record| {
        record.state = "cancelled".to_string();
        record.ended_at = Some(ended.clone());
        record.cancel_requested = false;
        if let Some(note) = &note
            && let Json::Object(entries) = &mut record.provenance
        {
            entries.push(("cancel_warning".to_string(), Json::string(note)));
        }
    }) else {
        return Ok(());
    };
    service.generation_publish(&job, "cancelled");
    service.generation_record_terminal(&job);
    Ok(())
}

pub(super) fn mark_state(
    service: &Arc<MediaService>,
    job_id: &str,
    state: &str,
    progress: Option<f64>,
    update: impl FnOnce(&mut JobRecord),
) {
    service.generation_mark(job_id, |record| {
        if record.is_terminal() {
            return;
        }
        record.state = state.to_string();
        if let Some(progress) = progress {
            record.progress = Some(progress.clamp(0.0, 100.0));
        }
        update(record);
    });
}
