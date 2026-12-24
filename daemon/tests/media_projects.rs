#[path = "support/mod.rs"]
mod support;

#[path = "media_support/mod.rs"]
mod media;

use hutch_daemon::json::Json;
use media::{
    Harness, array, create_project, field_str, field_u64, get_json, post_json, project_id,
};

fn clips_of(project: &Json) -> &[Json] {
    array(&array(project, "tracks")[0], "clips")
}

fn ops_body(project_id: &str, revision: u64, op: &str) -> String {
    format!(r#"{{"project_id":"{project_id}","expected_revision":{revision},"op":{op}}}"#)
}

#[test]
fn project_create_validation_assets_and_listing() {
    let harness = Harness::new("media-project");
    harness.write_file("clip_a.mp4", b"fake-media-a");
    harness.write_file("clip_b.mp4", b"fake-media-b");
    let (status, escaped) = post_json(
        harness.port,
        "/v1/media/projects",
        r#"{"assets":[{"path":"../escape.mp4"}]}"#,
    );
    assert_eq!(status, 400, "{escaped}");
    let (status, missing) = post_json(
        harness.port,
        "/v1/media/projects",
        r#"{"assets":[{"path":"nope.mp4"}]}"#,
    );
    assert_eq!(status, 404, "{missing}");

    let project = create_project(&harness, &["clip_a.mp4", "clip_b.mp4"]);
    let id = project_id(&project);
    assert_eq!(field_u64(&project, "revision"), 1);
    assert_eq!(field_str(&project, "schema_version"), "1.0.0");
    let a1 = project
        .get("assets")
        .and_then(|assets| assets.get("a1"))
        .expect("a1");
    assert_eq!(field_str(a1, "path"), "clip_a.mp4");
    assert_eq!(field_str(a1, "sha256").len(), 64);
    let clips = clips_of(&project);
    assert_eq!(clips.len(), 2);
    assert_eq!(field_u64(&clips[0], "timeline_in_us"), 0);
    assert_eq!(field_u64(&clips[1], "timeline_in_us"), 2_000_000);
    let (status, list) = get_json(harness.port, "/v1/media/projects");
    assert_eq!(status, 200, "{list}");
    assert!(
        list.as_array()
            .is_some_and(|items| items.iter().any(|item| field_str(item, "project_id") == id))
    );
    let (status, _) = get_json(harness.port, "/v1/media/projects/nope");
    assert_eq!(status, 404);
}

#[test]
fn trim_split_delete_and_revision_conflict() {
    let harness = Harness::new("media-revisions");
    harness.write_file("clip_a.mp4", b"fake-media-a");
    let project = create_project(&harness, &["clip_a.mp4"]);
    let id = project_id(&project);
    let base = format!("/v1/media/projects/{id}/ops");
    let (status, next) = post_json(
        harness.port,
        &base,
        r#"{"expected_revision":1,"op":{"type":"trim_clip","clip_id":"clip_1","source_out_us":1000000}}"#,
    );
    assert_eq!(status, 200, "{next}");
    assert_eq!(field_u64(&next, "revision"), 2);
    assert_eq!(field_u64(&clips_of(&next)[0], "source_out_us"), 1_000_000);
    let (status, conflict) = post_json(
        harness.port,
        &base,
        r#"{"expected_revision":1,"op":{"type":"trim_clip","clip_id":"clip_1","source_out_us":900000}}"#,
    );
    assert_eq!(status, 409, "{conflict}");
    assert_eq!(field_str(&conflict, "code"), "revision_conflict");
    let (status, split) = post_json(
        harness.port,
        &base,
        r#"{"expected_revision":2,"op":{"type":"split_clip","clip_id":"clip_1","at_us":500000}}"#,
    );
    assert_eq!(status, 200, "{split}");
    let clips = clips_of(&split);
    assert_eq!(clips.len(), 2);
    assert_eq!(field_str(&clips[0], "id"), "clip_1");
    assert_eq!(field_str(&clips[1], "id"), "clip_1_b");
    assert_eq!(field_u64(&clips[1], "timeline_in_us"), 500_000);
    let (status, deleted) = post_json(
        harness.port,
        &base,
        r#"{"expected_revision":3,"op":{"type":"delete_clip","clip_id":"clip_1_b"}}"#,
    );
    assert_eq!(status, 200, "{deleted}");
    assert_eq!(clips_of(&deleted).len(), 1);
}

#[test]
fn ripple_delete_shifts_later_clips_and_undo_restores() {
    let harness = Harness::new("media-undo");
    harness.write_file("clip_a.mp4", b"fake-media-a");
    harness.write_file("clip_b.mp4", b"fake-media-b");
    let project = create_project(&harness, &["clip_a.mp4", "clip_b.mp4"]);
    let id = project_id(&project);
    let base = format!("/v1/media/projects/{id}/ops");
    let (status, trimmed) = post_json(
        harness.port,
        &base,
        r#"{"expected_revision":1,"op":{"type":"trim_clip","clip_id":"clip_1","source_out_us":1000000}}"#,
    );
    assert_eq!(status, 200, "{trimmed}");
    let (status, deleted) = post_json(
        harness.port,
        &base,
        r#"{"expected_revision":2,"op":{"type":"delete_clip","clip_id":"clip_1","ripple":true}}"#,
    );
    assert_eq!(status, 200, "{deleted}");
    assert_eq!(clips_of(&deleted).len(), 1);
    assert_eq!(
        field_u64(&clips_of(&deleted)[0], "timeline_in_us"),
        1_000_000
    );
    let (status, undone) = post_json(
        harness.port,
        &format!("/v1/media/projects/{id}/undo"),
        r#"{"expected_revision":3}"#,
    );
    assert_eq!(status, 200, "{undone}");
    assert_eq!(field_u64(&undone, "revision"), 4);
    assert_eq!(clips_of(&undone).len(), 2);
    let (status, again) = post_json(
        harness.port,
        &format!("/v1/media/projects/{id}/undo"),
        r#"{"expected_revision":4}"#,
    );
    assert_eq!(status, 200, "{again}");
    assert_eq!(field_u64(&again, "revision"), 5);
}

#[test]
fn timeline_tools_set_captions_reframe_audio_and_canvas() {
    let harness = Harness::new("media-ops-tools");
    harness.write_file("clip_a.mp4", b"fake-media-a");
    let project = create_project(&harness, &["clip_a.mp4"]);
    let id = project_id(&project);
    let tool = "/v1/media/tools/media_timeline_apply";
    let apply = |op: &str, rev: u64| post_json(harness.port, tool, &ops_body(&id, rev, op));

    let (status, value) = apply(
        r#"{"type":"set_captions","words":[{"text":"Hello","start_us":0,"end_us":400000},{"text":"world.","start_us":400000,"end_us":800000}]}"#,
        1,
    );
    assert_eq!(status, 200, "{value}");
    let subtitle = array(&value, "tracks")
        .iter()
        .find(|track| field_str(track, "kind") == "subtitle")
        .cloned()
        .expect("subtitle track");
    let cues = array(&subtitle, "cues");
    assert_eq!(cues.len(), 1);
    assert_eq!(field_str(&cues[0], "text"), "Hello world.");
    assert_eq!(field_str(&cues[0], "id"), "cue_1");

    let (status, value) = apply(
        r#"{"type":"set_reframe","clip_id":"clip_1","focus_x":0.25,"focus_y":0.5}"#,
        2,
    );
    assert_eq!(status, 200, "{value}");
    let clip = &clips_of(&value)[0];
    assert_eq!(field_str(clip.get("reframe").unwrap(), "mode"), "center");
    assert_eq!(
        clip.get("reframe")
            .unwrap()
            .get("focus_x")
            .and_then(Json::as_f64),
        Some(0.25)
    );
    let (status, value) = apply(
        r#"{"type":"set_audio","clip_id":"clip_1","gain_db":-3,"loudness_target_lufs":-14}"#,
        3,
    );
    assert_eq!(status, 200, "{value}");
    let clip = &clips_of(&value)[0];
    assert_eq!(clip.get("gain_db").and_then(Json::as_f64), Some(-3.0));
    let (status, value) = apply(r#"{"type":"set_canvas","width":180,"height":320}"#, 4);
    assert_eq!(status, 200, "{value}");
    assert_eq!(field_u64(value.get("canvas").unwrap(), "width"), 180);
    let (status, read) = post_json(
        harness.port,
        "/v1/media/tools/media_project_get",
        &format!(r#"{{"project_id":"{id}"}}"#),
    );
    assert_eq!(status, 200, "{read}");
    assert_eq!(field_u64(&read, "revision"), 5);
}

#[test]
fn insert_reorder_and_manual_silence_cut() {
    let harness = Harness::new("media-ops-edit");
    harness.write_file("clip_a.mp4", b"fake-media-a");
    let project = create_project(&harness, &["clip_a.mp4"]);
    let id = project_id(&project);
    let tool = "/v1/media/tools/media_timeline_apply";
    let apply = |op: &str, rev: u64| post_json(harness.port, tool, &ops_body(&id, rev, op));
    let (status, value) = apply(
        r#"{"type":"insert_clip","track_id":"v1","clip":{"asset":"a1","source_in_us":0,"source_out_us":500000,"timeline_in_us":0}}"#,
        1,
    );
    assert_eq!(status, 200, "{value}");
    let clips = clips_of(&value);
    assert_eq!(clips.len(), 2);
    let new_id = field_str(&clips[0], "id").to_string();
    assert_eq!(field_u64(&clips[1], "timeline_in_us"), 500_000);

    let order =
        format!(r#"{{"type":"reorder_clips","track_id":"v1","order":["clip_1","{new_id}"]}}"#);
    let (status, value) = apply(&order, 2);
    assert_eq!(status, 200, "{value}");
    let clips = clips_of(&value);
    assert_eq!(field_str(&clips[0], "id"), "clip_1");
    assert_eq!(field_u64(&clips[1], "timeline_in_us"), 2_000_000);

    let (status, value) = apply(
        r#"{"type":"remove_silence","silences":[{"start_us":500000,"end_us":1000000}],"margin_us":0}"#,
        3,
    );
    assert_eq!(status, 200, "{value}");
    let clips = clips_of(&value);
    assert_eq!(clips.len(), 3);
    assert_eq!(field_u64(&clips[0], "source_out_us"), 500_000);
    assert_eq!(field_u64(&clips[1], "source_in_us"), 1_000_000);
    assert_eq!(field_u64(&clips[1], "timeline_in_us"), 500_000);
    assert_eq!(field_u64(&clips[2], "timeline_in_us"), 1_500_000);
}

#[test]
fn silence_detection_op_uses_analyze_result() {
    let harness = Harness::new("media-detect");
    harness.write_file("clip_a.mp4", b"fake-media-a");
    let project = create_project(&harness, &["clip_a.mp4"]);
    let id = project_id(&project);
    harness.test_config(
        r#"{"analyze":{"silences":[{"start_us":200000,"end_us":600000}],"scenes":[],"transcript":{"available":false,"source":"none","words":[],"cues":[],"reason":"whisper_not_configured"}}}"#,
    );
    let (status, detected) = post_json(
        harness.port,
        &format!("/v1/media/projects/{id}/ops"),
        r#"{"expected_revision":1,"op":{"type":"remove_silence","margin_us":0}}"#,
    );
    assert_eq!(status, 200, "{detected}");
    let clips = clips_of(&detected);
    assert_eq!(clips.len(), 2);
    assert_eq!(field_u64(&clips[0], "source_out_us"), 200_000);
    assert_eq!(field_u64(&clips[1], "source_in_us"), 600_000);
    assert_eq!(field_u64(&clips[1], "timeline_in_us"), 200_000);
}
