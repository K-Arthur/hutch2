#[path = "media_support/mod.rs"]
mod media;
#[path = "support/mod.rs"]
mod support;
use hutch_daemon::json::Json;
use media::{
    Harness, create_project, field_str, get_json, post_json, project_id, snapshot, wait_job,
    wait_terminal,
};
use std::fs;
use std::time::{Duration, Instant};
fn submit(port: u16, project_id: &str, body: &str) -> (u16, Json) {
    post_json(
        port,
        &format!("/v1/media/projects/{project_id}/render"),
        body,
    )
}
fn media_records(harness: &Harness) -> Vec<Json> {
    let store = harness
        .channel
        .as_ref()
        .expect("channel")
        .store()
        .expect("store");
    store
        .records()
        .expect("records")
        .into_iter()
        .filter(|record| record.get("source").and_then(Json::as_str) == Some("hutch:media"))
        .collect()
}
#[test]
fn cancel_running_render_cleans_temp_and_returns_terminal() {
    let harness = Harness::new("media-cancel");
    harness.write_file("clip_a.mp4", b"fake-media-a");
    let project = create_project(&harness, &["clip_a.mp4"]);
    let id = project_id(&project);
    harness.test_config(r#"{"render":{"hang_forever":true,"create_partial":true}}"#);
    let (status, job) = submit(harness.port, &id, r#"{"kind":"final"}"#);
    assert_eq!(status, 202, "{job}");
    let job_id = field_str(&job, "job_id").to_string();
    wait_job(
        harness.port,
        &job_id,
        |value| field_str(value, "state") == "rendering",
        Duration::from_secs(4),
    );
    let cancel_at = Instant::now();
    let (status, _) = post_json(harness.port, &format!("/v1/media/jobs/{job_id}/cancel"), "");
    assert_eq!(status, 202);
    let terminal = wait_terminal(harness.port, &job_id, Duration::from_secs(3));
    assert_eq!(field_str(&terminal, "state"), "cancelled", "{terminal}");
    assert!(
        cancel_at.elapsed() < Duration::from_secs(2),
        "{:?}",
        cancel_at.elapsed()
    );
    assert!(
        terminal
            .get("output")
            .is_some_and(|value| matches!(value, Json::Null))
    );
    assert!(
        !harness
            .app_data
            .join("media")
            .join("tmp")
            .join(&job_id)
            .exists()
    );
    let (status, again) = post_json(harness.port, &format!("/v1/media/jobs/{job_id}/cancel"), "");
    assert_eq!(status, 409, "{again}");
    assert_eq!(field_str(&again, "code"), "job_terminal");
}
/// The host's own child (FFmpeg in production) must die with a forced host
/// kill; a plain SIGKILL of the host alone would orphan it.
fn assert_grandchild_gone(pid_file: &std::path::Path) {
    let pid: u32 = std::fs::read_to_string(pid_file)
        .expect("fake host recorded its child pid")
        .trim()
        .parse()
        .expect("pid");
    let deadline = Instant::now() + Duration::from_secs(3);
    let running = |pid: u32| {
        std::fs::read_to_string(format!("/proc/{pid}/stat"))
            .map(|stat| {
                stat.rsplit(')')
                    .next()
                    .is_some_and(|rest| !rest.trim_start().starts_with('Z'))
            })
            .unwrap_or(false)
    };
    while running(pid) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    let leaked = running(pid);
    if leaked {
        let _ = std::process::Command::new("kill")
            .args(["-s", "KILL", &pid.to_string()])
            .status();
    }
    assert!(!leaked, "forced host kill orphaned its child process {pid}");
}
#[test]
fn cancel_hanging_host_kills_it_and_worker_handles_next_job() {
    let harness = Harness::new("media-cancel-hang");
    harness.write_file("clip_a.mp4", b"fake-media-a");
    let project = create_project(&harness, &["clip_a.mp4"]);
    let id = project_id(&project);
    harness.test_config(
        r#"{"render":{"hang_forever":true,"hang_on_cancel":true,"create_partial":true,"spawn_child":"grandchild.pid"}}"#,
    );
    let (status, job) = submit(harness.port, &id, r#"{"kind":"final"}"#);
    assert_eq!(status, 202, "{job}");
    let job_id = field_str(&job, "job_id").to_string();
    wait_job(
        harness.port,
        &job_id,
        |value| field_str(value, "state") == "rendering",
        Duration::from_secs(4),
    );
    let started = Instant::now();
    let (status, _) = post_json(harness.port, &format!("/v1/media/jobs/{job_id}/cancel"), "");
    assert_eq!(status, 202);
    let terminal = wait_terminal(harness.port, &job_id, Duration::from_secs(4));
    assert_eq!(field_str(&terminal, "state"), "cancelled", "{terminal}");
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "{:?}",
        started.elapsed()
    );
    assert!(
        !harness
            .app_data
            .join("media")
            .join("tmp")
            .join(&job_id)
            .exists()
    );
    assert_grandchild_gone(&harness.app_data.join("grandchild.pid"));
    harness.test_config(r#"{"render":{"progress_steps":1,"progress_interval_ms":5}}"#);
    let (status, job) = submit(harness.port, &id, r#"{"kind":"preview"}"#);
    assert_eq!(status, 202, "{job}");
    let next_id = field_str(&job, "job_id").to_string();
    let terminal = wait_terminal(harness.port, &next_id, Duration::from_secs(5));
    assert_eq!(field_str(&terminal, "state"), "completed", "{terminal}");
    assert!(media_records(&harness).iter().any(|record| {
        record
            .get("raw")
            .and_then(|raw| raw.get("state"))
            .and_then(Json::as_str)
            == Some("cancelled")
    }));
}
#[test]
fn daemon_timeout_fails_and_cleans_running_job() {
    let harness = Harness::with_config(
        "media-timeout",
        r#"{"max_jobs":1,"queue_limit":4,"timeout_ms":300,"no_progress_timeout_ms":300,"hw":"cpu","stream_copy":"never","relaxed_pin":true}"#,
    );
    harness.write_file("clip_a.mp4", b"fake-media-a");
    let project = create_project(&harness, &["clip_a.mp4"]);
    let id = project_id(&project);
    harness.test_config(r#"{"render":{"hang_forever":true,"create_partial":true}}"#);
    let (status, job) = submit(harness.port, &id, r#"{"kind":"final"}"#);
    assert_eq!(status, 202, "{job}");
    let job_id = field_str(&job, "job_id").to_string();
    let terminal = wait_terminal(harness.port, &job_id, Duration::from_secs(4));
    assert_eq!(field_str(&terminal, "state"), "failed", "{terminal}");
    let error = terminal.get("error").expect("error");
    let code = field_str(error, "code");
    assert!(
        matches!(code, "engine_timeout" | "no_progress_timeout"),
        "{terminal}"
    );
    assert!(
        terminal
            .get("output")
            .is_some_and(|value| matches!(value, Json::Null))
    );
    assert!(
        !harness
            .app_data
            .join("media")
            .join("tmp")
            .join(&job_id)
            .exists()
    );
    let (status, verify) = get_json(harness.port, &format!("/v1/media/jobs/{job_id}/verify"));
    assert_eq!(status, 409, "{verify}");
    assert_eq!(field_str(&verify, "code"), "verification_unavailable");
}
#[test]
fn shutdown_cancels_active_render_and_removes_temp_files() {
    let mut harness = Harness::new("media-shutdown");
    harness.write_file("clip_a.mp4", b"fake-media-a");
    let project = create_project(&harness, &["clip_a.mp4"]);
    let id = project_id(&project);
    harness.test_config(r#"{"render":{"hang_forever":true,"create_partial":true}}"#);
    let (status, job) = submit(harness.port, &id, r#"{"kind":"final"}"#);
    assert_eq!(status, 202, "{job}");
    let job_id = field_str(&job, "job_id").to_string();
    let temp_dir = harness.app_data.join("media").join("tmp").join(&job_id);
    let output_rel = format!("media-out/{id}/final-{job_id}.mp4");
    let output_path = harness.workspace.join(&output_rel);
    let temp_output = output_path
        .parent()
        .unwrap()
        .join(format!(".{job_id}.tmp.mp4"));
    // The scratch journal creates the dir at launch; the host writes the
    // partial output a moment later. Wait for what is asserted below.
    let deadline = Instant::now() + Duration::from_secs(4);
    while !(temp_dir.exists() && temp_output.is_file()) {
        assert!(
            Instant::now() < deadline,
            "partial temp output never appeared"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    let channel = harness.channel.take().expect("channel");
    let started = Instant::now();
    channel.shutdown();
    channel.wait();
    assert!(
        started.elapsed() < Duration::from_secs(4),
        "{:?}",
        started.elapsed()
    );
    assert!(!temp_dir.exists(), "shutdown must remove temp dir");
    assert!(!temp_output.exists(), "shutdown must remove temp output");
    assert!(
        !output_path.exists(),
        "shutdown must not publish partial output"
    );
}

fn assert_temp_gone(harness: &Harness, job_id: &str) {
    assert!(
        !harness
            .app_data
            .join("media")
            .join("tmp")
            .join(job_id)
            .exists()
    );
}

#[test]
fn failed_render_propagates_error_and_has_no_verify_report() {
    let harness = Harness::new("media-fail");
    harness.write_file("clip_a.mp4", b"fake-media-a");
    let project = create_project(&harness, &["clip_a.mp4"]);
    let id = project_id(&project);
    harness.test_config(
        r#"{"render":{"progress_steps":1,"progress_interval_ms":5,"terminal_state":"failed",
            "error":{"code":"render_failed","message":"encoder exploded","retryable":false}}}"#,
    );
    let (status, job) = submit(harness.port, &id, r#"{"kind":"final"}"#);
    assert_eq!(status, 202, "{job}");
    let job_id = field_str(&job, "job_id").to_string();
    let terminal = wait_terminal(harness.port, &job_id, Duration::from_secs(5));
    assert_eq!(field_str(&terminal, "state"), "failed", "{terminal}");
    assert_eq!(
        field_str(terminal.get("error").unwrap(), "code"),
        "render_failed"
    );
    assert!(
        terminal
            .get("output")
            .is_some_and(|value| matches!(value, Json::Null))
    );
    assert_temp_gone(&harness, &job_id);
    let (status, verify) = get_json(harness.port, &format!("/v1/media/jobs/{job_id}/verify"));
    assert_eq!(status, 409, "{verify}");
}

#[test]
fn verification_and_finalize_failures_cleanup_outputs() {
    let harness = Harness::new("media-fail-polish");
    harness.write_file("clip_a.mp4", b"fake-media-a");
    let project = create_project(&harness, &["clip_a.mp4"]);
    let id = project_id(&project);
    harness.test_config(
        r#"{"render":{"progress_steps":1,"progress_interval_ms":5,
            "verification":{"ok":false,"checks":[{"name":"duration","passed":false,"detail":"mismatch"}]}}}"#,
    );
    let (status, job) = submit(harness.port, &id, r#"{"kind":"final"}"#);
    assert_eq!(status, 202, "{job}");
    let job_id = field_str(&job, "job_id").to_string();
    let terminal = wait_terminal(harness.port, &job_id, Duration::from_secs(5));
    assert_eq!(field_str(&terminal, "state"), "failed", "{terminal}");
    assert_eq!(
        field_str(terminal.get("error").unwrap(), "code"),
        "verification_failed"
    );
    assert_temp_gone(&harness, &job_id);
    let (status, verify) = get_json(harness.port, &format!("/v1/media/jobs/{job_id}/verify"));
    assert_eq!(status, 200, "{verify}");
    assert_eq!(verify.get("ok").and_then(Json::as_bool), Some(false));

    harness.test_config(
        r#"{"render":{"progress_steps":1,"progress_interval_ms":5,"missing_artifact":true,
            "artifacts":[{"kind":"srt","name":"captions.srt","content":"x"}]}}"#,
    );
    let (status, job) = submit(
        harness.port,
        &id,
        r#"{"kind":"final","output":"finalize-fail.mp4"}"#,
    );
    assert_eq!(status, 202, "{job}");
    let job_id = field_str(&job, "job_id").to_string();
    let terminal = wait_terminal(harness.port, &job_id, Duration::from_secs(5));
    assert_eq!(field_str(&terminal, "state"), "failed", "{terminal}");
    assert_eq!(
        field_str(terminal.get("error").unwrap(), "code"),
        "output_finalize_failed"
    );
    assert!(!harness.workspace.join("finalize-fail.mp4").exists());
    assert_temp_gone(&harness, &job_id);
}

#[test]
fn bounded_queue_returns_queue_full_and_drains_in_order() {
    let harness = Harness::with_config(
        "media-queue",
        r#"{"max_jobs":1,"queue_limit":1,"timeout_ms":8000,"no_progress_timeout_ms":8000,"hw":"cpu","stream_copy":"never","relaxed_pin":true}"#,
    );
    harness.write_file("clip_a.mp4", b"fake-media-a");
    let project = create_project(&harness, &["clip_a.mp4"]);
    let id = project_id(&project);
    harness.test_config(
        r#"{"render":{"progress_steps":1,"progress_interval_ms":5,"delay_terminal_ms":250}}"#,
    );
    let (status, first) = submit(harness.port, &id, r#"{"kind":"final"}"#);
    assert_eq!(status, 202, "{first}");
    let first_id = field_str(&first, "job_id").to_string();
    let (status, second) = submit(harness.port, &id, r#"{"kind":"preview"}"#);
    assert_eq!(status, 202, "{second}");
    let second_id = field_str(&second, "job_id").to_string();
    let second_snapshot = snapshot(harness.port, &second_id);
    assert_eq!(
        field_str(&second_snapshot, "state"),
        "queued",
        "{second_snapshot}"
    );
    let (status, third) = submit(harness.port, &id, r#"{"kind":"final"}"#);
    assert_eq!(status, 429, "{third}");
    assert_eq!(field_str(&third, "code"), "queue_full");
    let first_terminal = wait_terminal(harness.port, &first_id, Duration::from_secs(5));
    let second_terminal = wait_terminal(harness.port, &second_id, Duration::from_secs(5));
    assert_eq!(
        field_str(&first_terminal, "state"),
        "completed",
        "{first_terminal}"
    );
    assert_eq!(
        field_str(&second_terminal, "state"),
        "completed",
        "{second_terminal}"
    );
    let (status, missing) = submit(harness.port, &id, r#"{"output":"../escape.mp4"}"#);
    assert_eq!(status, 400, "{missing}");
    let _ = fs::metadata(harness.workspace.join("clip_a.mp4")).expect("source untouched");
}

#[test]
fn first_render_sweeps_scratch_left_by_a_crashed_daemon() {
    let harness = Harness::new("media-sweep");
    harness.write_file("clip_a.mp4", b"fake-media-a");
    let project = create_project(&harness, &["clip_a.mp4"]);
    let id = project_id(&project);
    // Debris a SIGKILLed daemon would leave: a scratch dir plus the hidden
    // temp output next to the (never written) final file. 4e9 is above any pid.
    let stale = harness.app_data.join("media").join("tmp").join("job-1-9");
    fs::create_dir_all(&stale).unwrap();
    fs::write(stale.join("partial.tmp"), b"partial").unwrap();
    let orphan_output = harness.write_file("media-out/.job-1-9.tmp.mp4", b"partial");
    fs::write(
        stale.join("owner"),
        format!("4000000000\n{}\n", orphan_output.display()),
    )
    .unwrap();
    // A neighbour that is not ours must survive.
    let bystander = harness.write_file("media-out/keep.mp4", b"user data");

    harness.test_config(r#"{"render":{"progress_steps":1,"progress_interval_ms":5}}"#);
    let (status, job) = submit(harness.port, &id, r#"{"kind":"preview"}"#);
    assert_eq!(status, 202, "{job}");
    let terminal = wait_terminal(
        harness.port,
        field_str(&job, "job_id"),
        Duration::from_secs(5),
    );
    assert_eq!(field_str(&terminal, "state"), "completed", "{terminal}");

    assert!(!stale.exists(), "stale scratch dir should be swept");
    assert!(!orphan_output.exists(), "stale temp output should be swept");
    assert!(bystander.exists(), "unrelated workspace files must survive");
}
