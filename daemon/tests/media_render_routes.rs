#[path = "support/mod.rs"]
mod support;

#[path = "media_support/mod.rs"]
mod media;

use std::fs;
use std::time::Duration;

use hutch_daemon::json::Json;
use media::{
    Harness, array, call, create_project, field_str, field_u64, find_named, get_json, post_json,
    post_with_key, project_id, read_sse, wait_terminal,
};

fn render_config() -> &'static str {
    r#"{"render":{"progress_steps":3,"progress_interval_ms":20,"delay_terminal_ms":20,
        "artifacts":[{"kind":"srt","name":"captions.srt","content":"1\n00:00:00,000 --> 00:00:01,000\nHi\n"},
                     {"kind":"ass","name":"captions.ass","content":"[Script Info]\n"}],
        "verification":{"ok":true,"checks":[{"name":"video_stream","passed":true,"detail":"ok"}],
          "duration_us":2000000,"width":320,"height":180,"has_audio":true,"loudness_lufs":-14.0,"probe":null}}}"#
}

fn setup_harness(name: &str) -> (Harness, String) {
    let harness = Harness::new(name);
    harness.write_file("clip_a.mp4", b"fake-media-a");
    let project = create_project(&harness, &["clip_a.mp4"]);
    let id = project_id(&project);
    (harness, id)
}

fn submit_final(harness: &Harness, id: &str, key: &str) -> String {
    let (status, submitted) = post_with_key(
        harness.port,
        &format!("/v1/media/projects/{id}/render"),
        r#"{"kind":"final","options":{"captions":"both"}}"#,
        key,
    );
    assert_eq!(status, 202, "{submitted}");
    field_str(&submitted, "job_id").to_string()
}

#[test]
fn render_job_completes_with_sse_sidecars_verify_and_cleanup() {
    let (harness, id) = setup_harness("media-render");
    harness.test_config(render_config());
    let job_id = submit_final(&harness, &id, "render-idem-key-1");
    let (status, replay) = post_with_key(
        harness.port,
        &format!("/v1/media/projects/{id}/render"),
        r#"{"kind":"final","options":{"captions":"both"}}"#,
        "render-idem-key-1",
    );
    assert_eq!(status, 202, "{replay}");
    assert_eq!(field_str(&replay, "job_id"), job_id);
    let terminal = wait_terminal(harness.port, &job_id, Duration::from_secs(5));
    assert_eq!(field_str(&terminal, "state"), "completed", "{terminal}");
    assert_eq!(terminal.get("percent").and_then(Json::as_f64), Some(100.0));
    assert_eq!(field_str(&terminal, "encoder"), "libx264");
    let output = field_str(&terminal, "output").to_string();
    assert!(output.ends_with(".mp4"), "{output}");
    let output_path = harness.workspace.join(&output);
    assert!(
        fs::read(&output_path)
            .expect("output")
            .starts_with(b"FAKE-MP4-")
    );
    assert!(
        fs::read_to_string(output_path.with_extension("srt"))
            .unwrap()
            .contains("Hi")
    );
    assert!(
        fs::read_to_string(output_path.with_extension("ass"))
            .unwrap()
            .contains("[Script Info]")
    );
    let artifacts = array(&terminal, "artifacts");
    assert_eq!(artifacts.len(), 2);
    assert_eq!(
        field_str(&artifacts[0], "path"),
        output.replace(".mp4", ".srt")
    );
    assert!(
        !harness
            .app_data
            .join("media")
            .join("tmp")
            .join(&job_id)
            .exists()
    );
    let (status, verification) = get_json(harness.port, &format!("/v1/media/jobs/{job_id}/verify"));
    assert_eq!(status, 200, "{verification}");
    assert_eq!(verification.get("ok").and_then(Json::as_bool), Some(true));
    assert_eq!(
        verification.get("loudness_lufs").and_then(Json::as_f64),
        Some(-14.0)
    );
    let _ = find_named;
    assert_render_events(&harness, &job_id);
}

fn assert_render_events(harness: &Harness, job_id: &str) {
    let events = read_sse(
        harness.port,
        &format!("/v1/media/jobs/{job_id}/events?after=0"),
    );
    assert!(!events.is_empty());
    let payloads: Vec<&Json> = events.iter().map(|(_, payload)| payload).collect();
    let states: Vec<&str> = payloads
        .iter()
        .filter_map(|item| item.get("state").and_then(Json::as_str))
        .collect();
    for expected in ["queued", "probing", "rendering", "completed"] {
        assert!(states.contains(&expected), "states={states:?}");
    }
    let seqs: Vec<u64> = payloads.iter().map(|item| field_u64(item, "seq")).collect();
    assert!(seqs.windows(2).all(|pair| pair[0] < pair[1]), "{seqs:?}");
    let progress = payloads
        .iter()
        .find(|item| {
            item.get("percent").and_then(Json::as_f64).is_some()
                && item.get("progress_us").and_then(Json::as_u64).unwrap_or(0) > 0
        })
        .expect("progress event");
    assert!(progress.get("fps").and_then(Json::as_f64).is_some());
    assert!(progress.get("eta_seconds").and_then(Json::as_f64).is_some());
    assert_eq!(field_str(progress, "encoder"), "libx264");
    let terminal_event = payloads.last().expect("terminal event");
    assert_eq!(field_str(terminal_event, "state"), "completed");
    assert!(
        terminal_event
            .get("output")
            .and_then(Json::as_str)
            .is_some()
    );
    assert!(
        payloads
            .iter()
            .all(|item| field_str(item, "job_id") == job_id)
    );
    let later = read_sse(
        harness.port,
        &format!("/v1/media/jobs/{job_id}/events?after=1"),
    );
    assert!(
        later
            .iter()
            .all(|(_, payload)| field_u64(payload, "seq") > 1)
    );
}

#[test]
fn render_job_records_transcript_and_global_events() {
    let (harness, id) = setup_harness("media-render-store");
    harness.test_config(r#"{"render":{"progress_steps":1,"progress_interval_ms":10}}"#);
    let job_id = submit_final(&harness, &id, "render-key-store-1");
    let terminal = wait_terminal(harness.port, &job_id, Duration::from_secs(5));
    assert_eq!(field_str(&terminal, "state"), "completed", "{terminal}");
    let global = read_sse(harness.port, "/v1/media/events?after=0");
    assert!(
        global
            .iter()
            .any(|(name, payload)| name == "media.job" && field_str(payload, "job_id") == job_id)
    );
    let (status, jobs) = get_json(harness.port, "/v1/media/jobs");
    assert_eq!(status, 200);
    assert!(
        jobs.as_array()
            .is_some_and(|items| items.iter().any(|item| field_str(item, "job_id") == job_id))
    );
    let store = harness
        .channel
        .as_ref()
        .expect("channel")
        .store()
        .expect("store");
    let records = store.records().expect("records");
    let record = records
        .iter()
        .find(|record| {
            record.get("record_kind").and_then(Json::as_str) == Some("unmapped")
                && record.get("source").and_then(Json::as_str) == Some("hutch:media")
                && record
                    .get("raw")
                    .and_then(|raw| raw.get("job_id"))
                    .and_then(Json::as_str)
                    == Some(job_id.as_str())
        })
        .unwrap_or_else(|| panic!("missing hutch:media record for {job_id}"));
    assert_eq!(
        record
            .get("raw")
            .and_then(|raw| raw.get("state"))
            .and_then(Json::as_str),
        Some("completed")
    );
}

#[test]
fn render_tools_preview_and_final_outputs() {
    let (harness, id) = setup_harness("media-tools-render");
    harness.test_config(r#"{"render":{"progress_steps":1,"progress_interval_ms":5}}"#);
    let (status, preview) = post_json(
        harness.port,
        "/v1/media/tools/media_render_preview",
        &format!(r#"{{"project_id":"{id}"}}"#),
    );
    assert_eq!(status, 200, "{preview}");
    assert_eq!(field_str(&preview, "kind"), "preview");
    let preview_job = field_str(&preview, "job_id").to_string();
    let preview_terminal = wait_terminal(harness.port, &preview_job, Duration::from_secs(5));
    assert_eq!(
        field_str(&preview_terminal, "state"),
        "completed",
        "{preview_terminal}"
    );
    assert!(
        harness
            .workspace
            .join(field_str(&preview_terminal, "output"))
            .is_file()
    );

    let (status, final_job) = post_json(
        harness.port,
        "/v1/media/tools/media_render_final",
        &format!(r#"{{"project_id":"{id}","output":"out/custom.mp4"}}"#),
    );
    assert_eq!(status, 200, "{final_job}");
    let final_id = field_str(&final_job, "job_id").to_string();
    let final_terminal = wait_terminal(harness.port, &final_id, Duration::from_secs(5));
    assert_eq!(
        field_str(&final_terminal, "state"),
        "completed",
        "{final_terminal}"
    );
    assert_eq!(field_str(&final_terminal, "output"), "out/custom.mp4");
    assert!(harness.workspace.join("out/custom.mp4").is_file());
}

#[test]
fn render_overwrite_and_request_errors() {
    let (harness, id) = setup_harness("media-overwrite");
    harness.test_config(r#"{"render":{"progress_steps":1,"progress_interval_ms":5}}"#);
    let (status, first) = post_json(
        harness.port,
        &format!("/v1/media/projects/{id}/render"),
        r#"{"output":"out/custom.mp4"}"#,
    );
    assert_eq!(status, 202, "{first}");
    let first_id = field_str(&first, "job_id").to_string();
    wait_terminal(harness.port, &first_id, Duration::from_secs(5));
    let (status, conflict) = post_json(
        harness.port,
        &format!("/v1/media/projects/{id}/render"),
        r#"{"output":"out/custom.mp4"}"#,
    );
    assert_eq!(status, 409, "{conflict}");
    assert_eq!(field_str(&conflict, "code"), "output_exists");
    let (status, overwritten) = post_json(
        harness.port,
        &format!("/v1/media/projects/{id}/render"),
        r#"{"output":"out/custom.mp4","overwrite":true}"#,
    );
    assert_eq!(status, 202, "{overwritten}");
    let overwrite_id = field_str(&overwritten, "job_id").to_string();
    let terminal = wait_terminal(harness.port, &overwrite_id, Duration::from_secs(5));
    assert_eq!(field_str(&terminal, "state"), "completed", "{terminal}");

    let (status, _) = post_json(harness.port, "/v1/media/projects/missing/render", "{}");
    assert_eq!(status, 404);
    let (status, _) = post_json(
        harness.port,
        &format!("/v1/media/projects/{id}/render"),
        r#"{"bogus":true}"#,
    );
    assert_eq!(status, 400);
    let (status, _) = call(
        harness.port,
        "POST",
        &format!("/v1/media/projects/{id}/render"),
        &[],
        Some(r#"{"output":"../../escape.mp4"}"#),
    );
    assert_eq!(status, 400);
}
