#[path = "support/mod.rs"]
mod support;

#[path = "media_support/mod.rs"]
mod media;

use std::fs;
use std::time::Duration;

use media::{Harness, create_project, field_str, post_json, project_id, wait_terminal};

fn submit(port: u16, project_id: &str, body: &str) -> (u16, hutch_daemon::json::Json) {
    post_json(
        port,
        &format!("/v1/media/projects/{project_id}/render"),
        body,
    )
}

#[test]
fn configured_scratch_dir_is_used_journaled_and_swept() {
    let harness = Harness::with_config(
        "media-custom-scratch",
        r#"{"max_jobs":1,"queue_limit":8,"timeout_ms":8000,"no_progress_timeout_ms":8000,"hw":"cpu","stream_copy":"never","relaxed_pin":true,"scratch_dir":"render-scratch"}"#,
    );
    harness.write_file("clip_a.mp4", b"fake-media-a");
    let project = create_project(&harness, &["clip_a.mp4"]);
    let id = project_id(&project);
    let scratch = harness.app_data.join("render-scratch");
    let stale = scratch.join("job-1-9");
    fs::create_dir_all(&stale).unwrap();
    fs::write(stale.join("partial.tmp"), b"partial").unwrap();
    let orphan_output = harness.write_file("media-out/.job-1-9.tmp.mp4", b"partial");
    fs::write(
        stale.join("owner"),
        format!("4000000000\n{}\n", orphan_output.display()),
    )
    .unwrap();
    harness.test_config(
        r#"{"render":{"progress_steps":1,"progress_interval_ms":5,"create_partial":true}}"#,
    );
    let (status, job) = submit(harness.port, &id, r#"{"kind":"preview"}"#);
    assert_eq!(status, 202, "{job}");
    let job_id = field_str(&job, "job_id").to_string();
    let terminal = wait_terminal(harness.port, &job_id, Duration::from_secs(5));
    assert_eq!(field_str(&terminal, "state"), "completed", "{terminal}");
    assert!(!stale.exists(), "custom scratch stale job must be swept");
    assert!(
        !orphan_output.exists(),
        "custom scratch journal output swept"
    );
    assert!(
        !scratch.join(&job_id).exists(),
        "custom scratch job dir must be cleaned"
    );
    assert!(
        !harness
            .app_data
            .join("media")
            .join("tmp")
            .join(&job_id)
            .exists(),
        "default scratch must stay unused"
    );
}
