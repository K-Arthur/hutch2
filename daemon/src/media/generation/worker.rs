//! Generation worker: submit (never retried after an ambiguous send), poll
//! with backoff and Retry-After, cancel, download, validate, store artifacts,
//! record usage/provenance and finalize the durable job record.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::media::MediaService;
use crate::media::generation::adapters::{self, MediaAdapter, ProviderOutput, RemoteHandle};
use crate::media::generation::context;
use crate::media::generation::error::GenError;
use crate::media::generation::finalize::{
    fail_job, finalize_output, finish_cancelled, finish_cancelled_with_note, mark_state,
};
use crate::media::generation::store::JobRecord;
use crate::media::generation::types::{self, GenerationRequest};
use crate::provider::{SystemCredentials, SystemHttp};

const INITIAL_POLL_MS: u64 = 400;
const MAX_POLL_MS: u64 = 15_000;

pub fn run_generation_job(service: Arc<MediaService>, job_id: String, cancel: Arc<AtomicBool>) {
    let Some(job) = service.generation_job_record(&job_id) else {
        return;
    };
    let provider = job.provider.clone();
    match service.generation_acquire_slot(&job_id, &provider, &cancel) {
        Ok(()) => {}
        Err(reason) if reason == "cancelled" => {
            let _ = finish_cancelled(&service, &job_id);
            service.generation_flag_done(&job_id);
            return;
        }
        Err(_) => {
            let _ = fail_job(
                &service,
                &job_id,
                &GenError::new(
                    409,
                    "daemon_shutting_down",
                    "daemon shut down before the job started",
                ),
            );
            service.generation_flag_done(&job_id);
            return;
        }
    }
    let result = execute(&service, &job, &cancel);
    if let Err(error) = result {
        let _ = fail_job(&service, &job_id, &error);
    }
    service.generation_release_slot(&provider);
    service.generation_flag_done(&job_id);
}

fn execute(
    service: &Arc<MediaService>,
    job: &JobRecord,
    cancel: &AtomicBool,
) -> Result<(), GenError> {
    let PreparedJob {
        workspace,
        request,
        target,
    } = prepare_job(service, job)?;
    let adapter = adapter_for_job(&job.provider)?;
    let transport = SystemHttp;
    let kind = request.operation.output_kind();
    let ctx = target.context(&transport, kind.max_download_bytes());

    let handle = match resume_or_submit(service, job, &request, adapter.as_ref(), &ctx, cancel)? {
        SubmitStep::Finalized(output) => {
            return finalize_output(
                service,
                job,
                &request,
                adapter.as_ref(),
                &ctx,
                output,
                &workspace,
            );
        }
        SubmitStep::Pending(handle) => handle,
        SubmitStep::Cancelled => return Ok(()),
    };
    let output = poll_until_done(
        service,
        job,
        &request,
        adapter.as_ref(),
        &ctx,
        &handle,
        cancel,
    )?;
    if let Some(output) = output {
        finalize_output(
            service,
            job,
            &request,
            adapter.as_ref(),
            &ctx,
            output,
            &workspace,
        )
    } else {
        Ok(())
    }
}

struct PreparedJob {
    workspace: std::path::PathBuf,
    request: GenerationRequest,
    target: context::ResolvedTarget,
}

fn prepare_job(service: &Arc<MediaService>, job: &JobRecord) -> Result<PreparedJob, GenError> {
    let workspace = service
        .workspace_root()
        .map_err(|error| GenError::new(error.0, &error.1, error.2))?;
    let request = types::parse_request(&service.app_data, &workspace, &job.request)
        .map_err(|error| GenError::new(error.0, &error.1, error.2))?;
    let credentials = SystemCredentials::for_app_data(&service.app_data);
    let target = context::resolve_for_request(&service.app_data, &request, &credentials)?;
    Ok(PreparedJob {
        workspace,
        request,
        target,
    })
}

fn adapter_for_job(provider: &str) -> Result<Box<dyn MediaAdapter>, GenError> {
    let adapter = adapters::adapter_for(provider).ok_or_else(|| {
        GenError::new(
            501,
            "media_adapter_missing",
            format!("no adapter for {provider}"),
        )
    })?;
    if adapter.id() != provider {
        return Err(GenError::new(
            500,
            "media_adapter_mismatch",
            format!(
                "adapter {} does not match provider {provider}",
                adapter.id()
            ),
        ));
    }
    Ok(adapter)
}

enum SubmitStep {
    Pending(RemoteHandle),
    Finalized(ProviderOutput),
    Cancelled,
}

fn resume_or_submit(
    service: &Arc<MediaService>,
    job: &JobRecord,
    request: &GenerationRequest,
    adapter: &dyn MediaAdapter,
    ctx: &adapters::AdapterContext<'_>,
    cancel: &AtomicBool,
) -> Result<SubmitStep, GenError> {
    if let Some(remote) = &job.remote {
        let handle = RemoteHandle::from_json(remote).ok_or_else(|| {
            GenError::new(
                500,
                "generation_job_invalid",
                "stored remote handle is malformed",
            )
        })?;
        return Ok(SubmitStep::Pending(handle));
    }
    if cancel.load(Ordering::SeqCst) {
        finish_cancelled(service, &job.id)?;
        return Ok(SubmitStep::Cancelled);
    }
    mark_state(service, &job.id, "submitting", None, |record| {
        record.started_at = Some(crate::time::now_rfc3339());
    });
    match adapter.submit(request, ctx) {
        Ok(adapters::SubmitOutcome::Completed(output)) => Ok(SubmitStep::Finalized(output)),
        Ok(adapters::SubmitOutcome::Pending(handle)) => {
            mark_state(service, &job.id, "pending", None, |record| {
                record.remote = Some(handle.to_json());
            });
            Ok(SubmitStep::Pending(handle))
        }
        Err(error) => Err(submit_error(error)),
    }
}

fn submit_error(error: GenError) -> GenError {
    if error.retryable {
        GenError::new(
            502,
            "generation_submit_ambiguous",
            format!(
                "{}; the request may have reached the provider and was NOT retried to prevent duplicate billing",
                error.message
            ),
        )
    } else {
        error
    }
}

enum PollStep {
    Pending(Option<f64>),
    Running(Option<f64>),
    Completed(ProviderOutput),
    Failed(GenError),
    Cancelled,
    Retry(Option<u64>),
}

fn poll_until_done(
    service: &Arc<MediaService>,
    job: &JobRecord,
    request: &GenerationRequest,
    adapter: &dyn MediaAdapter,
    ctx: &adapters::AdapterContext<'_>,
    handle: &RemoteHandle,
    cancel: &AtomicBool,
) -> Result<Option<ProviderOutput>, GenError> {
    let deadline = deadline_instant(job);
    let mut interval_ms = INITIAL_POLL_MS;
    loop {
        if cancel.load(Ordering::SeqCst) {
            let note = cancel_remote(adapter, handle, ctx);
            finish_cancelled_with_note(service, &job.id, note)?;
            return Ok(None);
        }
        if Instant::now() >= deadline {
            let _ = adapter.cancel(handle, ctx);
            return Err(timeout_error(
                "generation job timed out waiting for the provider",
            ));
        }
        if sleep_interruptible(Duration::from_millis(interval_ms), cancel) {
            continue;
        }
        match poll_step(adapter.poll(handle, request, ctx)) {
            PollStep::Pending(progress) => {
                mark_state(service, &job.id, "pending", progress, |_| {});
                interval_ms = (interval_ms * 2).min(MAX_POLL_MS);
            }
            PollStep::Running(progress) => {
                mark_state(service, &job.id, "running", progress, |_| {});
                interval_ms = (interval_ms * 2).min(MAX_POLL_MS);
            }
            PollStep::Completed(output) => return Ok(Some(output)),
            PollStep::Failed(error) => return Err(error),
            PollStep::Cancelled => {
                finish_cancelled(service, &job.id)?;
                return Ok(None);
            }
            PollStep::Retry(retry_after) => {
                let wait_ms = retry_after
                    .map(|seconds| seconds.saturating_mul(1000))
                    .unwrap_or(interval_ms * 2)
                    .min(60_000);
                interval_ms = wait_ms.max(INITIAL_POLL_MS);
                if Instant::now() >= deadline {
                    let _ = adapter.cancel(handle, ctx);
                    return Err(timeout_error(
                        "generation job timed out after retryable provider errors",
                    ));
                }
            }
        }
    }
}

fn poll_step(result: Result<adapters::PollOutcome, GenError>) -> PollStep {
    match result {
        Ok(adapters::PollOutcome::Pending { progress }) => PollStep::Pending(progress),
        Ok(adapters::PollOutcome::Running { progress }) => PollStep::Running(progress),
        Ok(adapters::PollOutcome::Completed(output)) => PollStep::Completed(output),
        Ok(adapters::PollOutcome::Failed {
            code,
            message,
            retryable,
        }) => PollStep::Failed(GenError::new(502, &code, message).retryable_flag(retryable)),
        Ok(adapters::PollOutcome::Cancelled) => PollStep::Cancelled,
        Err(error) if error.retryable => PollStep::Retry(error.retry_after_s),
        Err(error) => PollStep::Failed(error),
    }
}

fn timeout_error(message: &str) -> GenError {
    GenError::new(504, "generation_timeout", message)
}

fn deadline_instant(job: &JobRecord) -> Instant {
    let Some(deadline_ms) = job.deadline_ms else {
        return Instant::now() + Duration::from_secs(900);
    };
    let now_ms = i64::try_from(crate::time::unix_millis()).unwrap_or(i64::MAX);
    let remaining_ms = deadline_ms.saturating_sub(now_ms).max(0) as u64;
    Instant::now() + Duration::from_millis(remaining_ms)
}

fn sleep_interruptible(duration: Duration, cancel: &AtomicBool) -> bool {
    let step = Duration::from_millis(50);
    let mut remaining = duration;
    while !remaining.is_zero() {
        if cancel.load(Ordering::SeqCst) {
            return true;
        }
        let slice = remaining.min(step);
        std::thread::sleep(slice);
        remaining = remaining.saturating_sub(slice);
    }
    cancel.load(Ordering::SeqCst)
}

fn cancel_remote(
    adapter: &dyn MediaAdapter,
    handle: &RemoteHandle,
    ctx: &adapters::AdapterContext<'_>,
) -> Option<String> {
    match adapter.cancel(handle, ctx) {
        Ok(()) => None,
        Err(error) => Some(error.message),
    }
}
