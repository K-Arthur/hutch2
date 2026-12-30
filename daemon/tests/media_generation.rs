//! End-to-end generation job tests through the real daemon channel, media
//! service and local HTTP transport against a loopback ComfyUI test server.
//! These tests prove the job/artifact/cancellation paths, not a live external
//! provider account (live provider verification is tracked separately).

#[path = "media_generation_support/mod.rs"]
mod gen_support;
#[path = "media_support/mod.rs"]
mod media;
#[path = "support/mod.rs"]
mod support;

use std::sync::atomic::Ordering;
use std::thread;
use std::time::{Duration, Instant};

use hutch_daemon::json::Json;
use media::{Harness, call, get_json, post_json};

use gen_support::*;

#[test]
fn comfyui_image_job_completes_with_validated_artifact_and_idempotency() {
    let stub = ComfyStub::start(StubMode::Image(fake_png(320, 180)));
    let harness = Harness::new("gen-complete");
    configure_comfy(&harness, &stub.endpoint());
    let (status, job) = submit(&harness, workflow_json(), Some("idem-1"));
    assert_eq!(status, 202, "{job}");
    let job_id = job
        .get("job_id")
        .and_then(Json::as_str)
        .expect("job id")
        .to_string();
    let (status, again) = submit(&harness, workflow_json(), Some("idem-1"));
    assert_eq!(status, 202);
    assert_eq!(
        again.get("job_id").and_then(Json::as_str),
        Some(job_id.as_str()),
        "idempotency key must return the same job"
    );
    let terminal = wait_terminal(harness.port, &job_id);
    assert_eq!(
        terminal.get("state").and_then(Json::as_str),
        Some("completed"),
        "{terminal}"
    );
    assert_eq!(
        stub.requests
            .lock()
            .expect("requests")
            .iter()
            .filter(|line| line.as_str() == "POST /prompt")
            .count(),
        1,
        "a duplicate submit must not bill the provider twice"
    );
    assert_completed_artifact(&harness, &terminal);
}

#[test]
fn idempotency_key_reuse_with_a_different_request_is_refused() {
    let stub = ComfyStub::start(StubMode::Image(fake_png(32, 32)));
    let harness = Harness::new("gen-idem-mismatch");
    configure_comfy(&harness, &stub.endpoint());
    let (status, first) = submit(&harness, workflow_json(), Some("idem-same"));
    assert_eq!(status, 202, "{first}");
    let first_id = first
        .get("job_id")
        .and_then(Json::as_str)
        .expect("job id")
        .to_string();
    let terminal = wait_terminal(harness.port, &first_id);
    assert_eq!(
        terminal.get("state").and_then(Json::as_str),
        Some("completed"),
        "{terminal}"
    );
    let altered = workflow_json().replace("hutch", "hutch-other");
    let (status, body) = submit(&harness, &altered, Some("idem-same"));
    assert_eq!(status, 409, "{body}");
    assert_eq!(
        body.get("code").and_then(Json::as_str),
        Some("idempotency_key_reused"),
        "{body}"
    );
    assert_eq!(
        stub.requests
            .lock()
            .expect("requests")
            .iter()
            .filter(|line| line.as_str() == "POST /prompt")
            .count(),
        1,
        "refused reuse must not submit a second billable render"
    );
}

#[test]
fn failed_output_validation_never_exposes_completed_artifact() {
    let stub = ComfyStub::start(StubMode::Image(b"<html>upstream error</html>".to_vec()));
    let harness = Harness::new("gen-invalid-output");
    configure_comfy(&harness, &stub.endpoint());
    let (status, job) = submit(&harness, workflow_json(), None);
    assert_eq!(status, 202, "{job}");
    let job_id = job
        .get("job_id")
        .and_then(Json::as_str)
        .expect("job id")
        .to_string();
    let terminal = wait_terminal(harness.port, &job_id);
    assert_eq!(
        terminal.get("state").and_then(Json::as_str),
        Some("failed"),
        "{terminal}"
    );
    assert_eq!(
        terminal
            .get("error")
            .and_then(|error| error.get("code"))
            .and_then(Json::as_str),
        Some("output_unsupported_media")
    );
    assert!(matches!(terminal.get("output"), Some(Json::Null)));
    let artifacts = harness.app_data.join("media").join("artifacts");
    assert!(
        !artifacts.exists()
            || std::fs::read_dir(&artifacts)
                .map(|mut dir| dir.next().is_none())
                .unwrap_or(true),
        "unvalidated bytes must not be stored as an artifact"
    );
}

#[test]
fn cancellation_interrupts_comfyui_and_marks_terminal() {
    let stub = ComfyStub::start(StubMode::Slow);
    let harness = Harness::new("gen-cancel");
    configure_comfy(&harness, &stub.endpoint());
    let (status, job) = submit(&harness, workflow_json(), None);
    assert_eq!(status, 202, "{job}");
    let job_id = job
        .get("job_id")
        .and_then(Json::as_str)
        .expect("job id")
        .to_string();
    let deadline = Instant::now() + Duration::from_secs(5);
    while stub.polls.load(Ordering::SeqCst) == 0 && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(50));
    }
    let (status, _) = post_json(
        harness.port,
        &format!("/v1/media/generation/jobs/{job_id}/cancel"),
        "",
    );
    assert_eq!(status, 202);
    let terminal = wait_terminal(harness.port, &job_id);
    assert_eq!(
        terminal.get("state").and_then(Json::as_str),
        Some("cancelled"),
        "{terminal}"
    );
    let requests = stub.requests.lock().expect("requests").clone();
    assert!(
        requests.iter().any(|line| line == "POST /interrupt"),
        "{requests:?}"
    );
    let _ = stub.mode;
}

fn assert_completed_artifact(harness: &Harness, terminal: &Json) {
    let artifact = terminal
        .get("output")
        .and_then(|output| output.get("artifact"))
        .expect("artifact");
    assert_eq!(
        artifact.get("mime").and_then(Json::as_str),
        Some("image/png")
    );
    assert_eq!(artifact.get("width").and_then(Json::as_u32), Some(320));
    assert_eq!(artifact.get("height").and_then(Json::as_u32), Some(180));
    let sha = artifact.get("sha256").and_then(Json::as_str).expect("sha");
    assert_eq!(sha.len(), 64);
    let app_file = harness
        .app_data
        .join("media")
        .join("artifacts")
        .join(format!("{sha}.png"));
    assert!(app_file.is_file(), "artifact must exist in app-data");
    let workspace_rel = artifact
        .get("workspace_path")
        .and_then(Json::as_str)
        .expect("workspace artifact");
    assert_eq!(workspace_rel, format!(".hutch/artifacts/media/{sha}.png"));
    assert!(harness.workspace.join(workspace_rel).is_file());
    let record = harness
        .channel
        .as_ref()
        .expect("channel")
        .store()
        .expect("store")
        .records()
        .expect("records")
        .into_iter()
        .find(|record| {
            record.get("source").and_then(Json::as_str) == Some("hutch:media.generation")
                && record.get("reason").and_then(Json::as_str) == Some("media generation completed")
        })
        .expect("generation transcript record");
    let raw = record.get("raw").expect("raw");
    assert_eq!(raw.get("provider").and_then(Json::as_str), Some("comfyui"));
    assert_eq!(
        raw.get("provenance")
            .and_then(|prov| prov.get("request_digest"))
            .and_then(Json::as_str)
            .map(|digest| digest.starts_with("sha256:")),
        Some(true)
    );
}

#[test]
fn comfyui_endpoint_and_check_routes_verify_local_server() {
    let stub = ComfyStub::start(StubMode::Image(fake_png(320, 180)));
    let harness = Harness::new("gen-comfy-check");
    let (status, detail) = get_json(harness.port, "/v1/media/providers/comfyui");
    assert_eq!(status, 200, "{detail}");
    assert_eq!(
        detail.get("connection_state").and_then(Json::as_str),
        Some("unverified")
    );
    let rejected = format!("{{\"base_url\":\"{}\"}}", "http://192.168.1.2:8188");
    let (status, raw) = call(
        harness.port,
        "PUT",
        "/v1/media/providers/comfyui/endpoint",
        &[],
        Some(&rejected),
    );
    assert_eq!(status, 400, "{raw}");
    let body = format!("{{\"base_url\":\"{}\"}}", stub.endpoint());
    let (status, raw) = call(
        harness.port,
        "PUT",
        "/v1/media/providers/comfyui/endpoint",
        &[],
        Some(&body),
    );
    assert_eq!(status, 200, "{raw}");
    let (status, raw) = call(
        harness.port,
        "POST",
        "/v1/media/providers/comfyui/check",
        &[],
        Some("{}"),
    );
    assert_eq!(status, 200, "{raw}");
    let check = hutch_daemon::json::parse(&raw).expect("check json");
    assert_eq!(
        check
            .get("result")
            .and_then(|result| result.get("verified"))
            .and_then(Json::as_bool),
        Some(true)
    );
    let (status, detail) = get_json(harness.port, "/v1/media/providers/comfyui");
    assert_eq!(status, 200);
    assert_eq!(
        detail.get("connection_state").and_then(Json::as_str),
        Some("connected")
    );
    let requests = stub.requests.lock().expect("requests").clone();
    assert!(
        requests.iter().any(|line| line == "GET /system_stats"),
        "{requests:?}"
    );
    assert!(
        requests.iter().any(|line| line == "GET /object_info"),
        "{requests:?}"
    );
}
