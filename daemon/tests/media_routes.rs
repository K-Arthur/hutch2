#[path = "support/mod.rs"]
mod support;

#[path = "media_support/mod.rs"]
mod media;

use hutch_daemon::json::Json;
use media::{
    Harness, array, create_project, field_str, field_u64, find_named, get_json, post_json,
    project_id,
};

fn assert_tool_catalog(port: u16) {
    let (status, tools) = get_json(port, "/v1/media/tools");
    assert_eq!(status, 200, "{tools}");
    let list = tools.as_array().expect("tool array");
    for name in [
        "media_probe",
        "media_analyze",
        "media_project_create",
        "media_timeline_apply",
        "media_timeline_undo",
        "media_render_preview",
        "media_render_final",
        "media_job_status",
        "media_job_cancel",
        "media_verify",
        "media_thumbnail",
    ] {
        let tool = find_named(list, name).unwrap_or_else(|| panic!("missing tool {name}"));
        assert!(tool.get("input_schema").is_some(), "{tool}");
        assert!(tool.get("action_class").is_some(), "{tool}");
    }
}

#[test]
fn status_capabilities_probe_and_tool_catalog() {
    let harness = Harness::new("media-status");
    harness.write_file("clip_a.mp4", b"fake-media-a");
    let (status, view) = get_json(harness.port, "/v1/media/status");
    assert_eq!(status, 200, "{view}");
    assert_eq!(view.get("available").and_then(Json::as_bool), Some(true));
    assert!(
        view.get("host_bin").and_then(Json::as_str).is_some(),
        "{view}"
    );
    assert_eq!(
        field_u64(view.get("config").expect("config"), "max_jobs"),
        1
    );
    assert!(
        view.get("engine")
            .is_some_and(|engine| !matches!(engine, Json::Null))
    );
    assert_tool_catalog(harness.port);

    let (status, probe) = post_json(harness.port, "/v1/media/probe", r#"{"path":"clip_a.mp4"}"#);
    assert_eq!(status, 200, "{probe}");
    assert_eq!(field_str(&probe, "path"), "clip_a.mp4");
    assert_eq!(field_str(probe.get("video").unwrap(), "codec"), "h264");
    assert_eq!(field_u64(probe.get("video").unwrap(), "width"), 320);
    assert_eq!(field_u64(&probe, "duration_us"), 2_000_000);

    let (status, escape) = post_json(
        harness.port,
        "/v1/media/probe",
        r#"{"path":"../outside.mp4"}"#,
    );
    assert_eq!(status, 400, "{escape}");
    let (status, missing) = post_json(harness.port, "/v1/media/probe", r#"{"path":"missing.mp4"}"#);
    assert_eq!(status, 404, "{missing}");
    harness.test_config(
        r#"{"probe_error":{"code":"unsupported_media","message":"corrupt or unsupported media","retryable":false}}"#,
    );
    let (status, corrupt) = post_json(harness.port, "/v1/media/probe", r#"{"path":"clip_a.mp4"}"#);
    assert_eq!(status, 422, "{corrupt}");
    assert_eq!(field_str(&corrupt, "code"), "unsupported_media");
    let (status, _) = post_json(harness.port, "/v1/media/tools/not_a_tool", "{}");
    assert_eq!(status, 404);
}

#[test]
fn analyze_and_verify_routes() {
    let harness = Harness::new("media-inspect");
    harness.write_file("clip_a.mp4", b"fake-media-a");
    harness.test_config(
        r#"{"analyze":{"silences":[{"start_us":400000,"end_us":900000}],"scenes":[1000000],"transcript":{"available":true,"source":"provided","words":[{"text":"hi","start_us":0,"end_us":200000}],"cues":[]}}}"#,
    );
    let (status, report) = post_json(
        harness.port,
        "/v1/media/analyze",
        r#"{"path":"clip_a.mp4"}"#,
    );
    assert_eq!(status, 200, "{report}");
    assert_eq!(array(&report, "silences").len(), 1);
    assert_eq!(array(&report, "scenes")[0].as_u64(), Some(1_000_000));
    let transcript = report.get("transcript").expect("transcript");
    assert_eq!(
        transcript.get("available").and_then(Json::as_bool),
        Some(true)
    );

    let (status, report) = post_json(
        harness.port,
        "/v1/media/verify",
        r#"{"path":"clip_a.mp4","width":320,"height":180,"duration_us":2000000,"loudness_lufs":-14}"#,
    );
    assert_eq!(status, 200, "{report}");
    assert_eq!(report.get("ok").and_then(Json::as_bool), Some(true));
    harness.test_config(r#"{"verify_ok":false}"#);
    let (status, report) = post_json(harness.port, "/v1/media/verify", r#"{"path":"clip_a.mp4"}"#);
    assert_eq!(status, 200, "{report}");
    assert_eq!(report.get("ok").and_then(Json::as_bool), Some(false));
}

#[test]
fn thumbnail_and_otio_routes() {
    let harness = Harness::new("media-thumb-otio");
    harness.write_file("clip_a.mp4", b"fake-media-a");
    let (status, grab) = post_json(
        harness.port,
        "/v1/media/thumbnail",
        r#"{"path":"clip_a.mp4","at_us":500000,"output":"thumbs/frame.png"}"#,
    );
    assert_eq!(status, 200, "{grab}");
    assert_eq!(field_str(&grab, "path"), "thumbs/frame.png");
    assert!(harness.workspace.join("thumbs/frame.png").is_file());
    let (status, conflict) = post_json(
        harness.port,
        "/v1/media/thumbnail",
        r#"{"path":"clip_a.mp4","at_us":500000,"output":"thumbs/frame.png"}"#,
    );
    assert_eq!(status, 409, "{conflict}");

    let project = create_project(&harness, &["clip_a.mp4"]);
    let id = project_id(&project);
    let (status, otio) = get_json(harness.port, &format!("/v1/media/projects/{id}/otio"));
    assert_eq!(status, 200, "{otio}");
    assert_eq!(field_str(&otio, "OTIO_SCHEMA"), "Timeline.1");
    let (status, error) = post_json(
        harness.port,
        "/v1/media/otio/import",
        r#"{"otio":{"OTIO_SCHEMA":"Timeline.1"}}"#,
    );
    assert_eq!(status, 400, "{error}");
    assert_eq!(field_str(&error, "code"), "invalid_otio");
}
