//! Daemon integration tests for Creator Mode Upgrade B:
//! - CreatorStyleProfile persistence, workspace merge preserving hard_no, & hard_no enforcement
//! - Fast cached video_tool_preflight
//! - EditPlan approval gate blocking unapproved renders + revision diff
//! - Studio delivery-check gate blocking draft -> review until resolved

#[path = "support/mod.rs"]
mod support;

#[path = "media_support/mod.rs"]
mod media;

use std::fs;
use std::time::Duration;

use hutch_daemon::json::Json;
use media::{Harness, create_project, field_str, get_json, post_json, project_id, wait_terminal};

#[test]
fn style_profile_persists_merges_and_enforces_hard_no() {
    let harness = Harness::new("upgrade-b-style");
    harness.write_file("clip_a.mp4", b"fake-media-a");
    let ws_dir = harness.workspace.join(".hutch");
    fs::create_dir_all(&ws_dir).expect(".hutch");
    fs::write(
        ws_dir.join("creator-style.json"),
        r#"{"safe_zone_default":"tiktok","hard_no":[{"id":"ws_1","rule":"no_fast_zoom_cuts","severity":"warn"}]}"#,
    )
    .expect("ws override");

    let profile_body = r#"{
        "profile_id": "style_default",
        "name": "Main Style",
        "safe_zone_default": "youtube_short",
        "hard_no": [{"id":"hn_caps","rule":"no_all_caps_captions","scope":"captions","severity":"block"}]
    }"#;
    let (status, saved) = post_json(harness.port, "/v1/media/style-profiles", profile_body);
    assert_eq!(status, 201, "{saved}");
    assert_eq!(saved.get("version").and_then(Json::as_u64), Some(1));

    let (status, confirmed) = post_json(
        harness.port,
        "/v1/media/style-profiles/style_default/confirm",
        "{}",
    );
    assert_eq!(status, 200, "{confirmed}");
    assert!(
        confirmed
            .get("confirmed_hash")
            .and_then(Json::as_str)
            .is_some()
    );

    let (status, eff) = get_json(harness.port, "/v1/media/style-profiles/style_default");
    assert_eq!(status, 200, "{eff}");
    assert_eq!(field_str(&eff, "safe_zone_default"), "tiktok");
    let rules = eff.get("hard_no").and_then(Json::as_array).expect("rules");
    assert!(rules.len() >= 2, "user + workspace hard_no merged: {eff}");

    let project = create_project(&harness, &["clip_a.mp4"]);
    let pid = project_id(&project);
    let bad_op = r#"{"expected_revision":1,"op":{"type":"set_captions","cues":[{"id":"c1","start_us":0,"end_us":1000000,"text":"LOUD ALLCAPS TEXT"}]}}"#;
    let (status, blocked) = post_json(
        harness.port,
        &format!("/v1/media/projects/{pid}/ops"),
        bad_op,
    );
    assert_eq!(status, 409, "{blocked}");
    assert_eq!(field_str(&blocked, "code"), "hard_no_violation");
}

#[test]
fn video_tool_preflight_is_cached_and_reports_fallbacks() {
    let harness = Harness::new("upgrade-b-preflight");
    let (status, cold) = get_json(harness.port, "/v1/media/preflight");
    assert_eq!(status, 200, "{cold}");
    assert_eq!(cold.get("ok").and_then(Json::as_bool), Some(true));
    assert_eq!(cold.get("cached").and_then(Json::as_bool), Some(false));
    assert!(cold.get("optional_tools").is_some());

    let (status, warm) = get_json(harness.port, "/v1/media/preflight");
    assert_eq!(status, 200, "{warm}");
    assert_eq!(warm.get("cached").and_then(Json::as_bool), Some(true));
}

fn assert_unapproved_blocked(port: u16, pid: &str, ep_id: &str) {
    let (status, blocked_cut) = post_json(
        port,
        &format!("/v1/media/edit-plans/{ep_id}/cut-and-render"),
        "{}",
    );
    assert_eq!(status, 409, "{blocked_cut}");
    assert_eq!(field_str(&blocked_cut, "code"), "edit_plan_not_approved");
    let (status, blocked_render) = post_json(
        port,
        &format!("/v1/media/projects/{pid}/render"),
        r#"{"kind":"final"}"#,
    );
    assert_eq!(status, 409, "{blocked_render}");
    assert_eq!(field_str(&blocked_render, "code"), "edit_plan_not_approved");
}

#[test]
fn edit_plan_blocks_unapproved_render_and_supports_revision_diff() {
    let harness = Harness::new("upgrade-b-edit-plan");
    harness.write_file("clip_a.mp4", b"fake-media-a");
    let project = create_project(&harness, &["clip_a.mp4"]);
    let pid = project_id(&project);
    let body = format!(
        r#"{{"project_id":"{pid}","zooms_and_punch_ins":[{{"zoom_id":"zm_01","segment_id":"seg_01","at_us":1000000,"duration_us":1000000,"scale":1.15,"focus_x":0.5,"focus_y":0.5}}]}}"#
    );
    let (status, plan) = post_json(harness.port, "/v1/media/edit-plans", &body);
    assert_eq!(status, 201, "{plan}");
    let ep_id = field_str(&plan, "edit_plan_id").to_string();
    assert_eq!(field_str(&plan, "state"), "awaiting_confirmation");
    assert!(
        plan.get("proposed_shorts")
            .and_then(Json::as_array)
            .is_some()
    );
    assert_unapproved_blocked(harness.port, &pid, &ep_id);
    let (status, approved) = post_json(
        harness.port,
        &format!("/v1/media/edit-plans/{ep_id}/approve"),
        r#"{"approved":true,"decided_by":"creator"}"#,
    );
    assert_eq!(status, 200, "{approved}");
    let approved_hash = field_str(&approved, "plan_hash").to_string();
    let diff = format!(
        r#"{{"revision_diff":{{"base_plan_hash":"{approved_hash}","changes":[{{"op":"shift_zoom","zoom_id":"zm_01","delta_us":-500000}}]}}}}"#
    );
    let (status, cut_resp) = post_json(
        harness.port,
        &format!("/v1/media/edit-plans/{ep_id}/cut-and-render"),
        &diff,
    );
    assert_eq!(status, 202, "{cut_resp}");
    let job_id = field_str(cut_resp.get("job").expect("job"), "job_id").to_string();
    let terminal = wait_terminal(harness.port, &job_id, Duration::from_secs(5));
    assert_eq!(field_str(&terminal, "state"), "completed", "{terminal}");
    let rerender = cut_resp
        .get("rerender_segments")
        .and_then(Json::as_array)
        .expect("rerender_segments");
    assert_eq!(rerender[0].as_str(), Some("seg_01"));
}

#[test]
fn qc_report_gates_studio_submit_until_resolved() {
    let harness = Harness::new("upgrade-b-qc-gate");
    harness.write_file("renders/short.mp4", b"video-bytes");
    let qc_id = "qc_gate_test";
    let qc_dir = harness.app_data.join("media").join("qc").join(qc_id);
    fs::create_dir_all(&qc_dir).expect("qc dir");
    fs::write(
        qc_dir.join("report.json"),
        r#"{"qc_id":"qc_gate_test","ok":false,"ready_for_delivery":false,"findings":[{"finding_id":"qc_001","kind":"black_frame","at_us":500000,"duration_us":200000,"severity":"block","detail":"fade","resolution":"pending"}]}"#,
    )
    .expect("qc report");

    let (status, plan) = post_json(
        harness.port,
        "/v1/studio/plans",
        r#"{"campaign":{"name":"QC Gate"}}"#,
    );
    assert_eq!(status, 201, "{plan}");
    let plan_id = field_str(&plan, "plan_id").to_string();
    let sha = hutch_daemon::sha256::sha256_hex(b"video-bytes");
    let item_body = format!(
        r#"{{"platform":"youtube_short","publish_mode":"dry_run","copy":{{"title":"QC test"}},"media":{{"path":"renders/short.mp4","sha256":"{sha}","duration_us":10000000,"width":1080,"height":1920,"qc_id":"{qc_id}"}}}}"#
    );
    let (status, item) = post_json(
        harness.port,
        &format!("/v1/studio/plans/{plan_id}/items"),
        &item_body,
    );
    assert_eq!(status, 201, "{item}");
    let item_id = field_str(&item, "item_id").to_string();

    let (status, blocked) = post_json(
        harness.port,
        &format!("/v1/studio/plans/{plan_id}/items/{item_id}/submit"),
        "{}",
    );
    assert_eq!(status, 409, "{blocked}");
    assert_eq!(field_str(&blocked, "code"), "delivery_check_failed");

    let (status, resolved) = post_json(
        harness.port,
        &format!("/v1/media/qc/{qc_id}/resolve"),
        r#"{"finding_id":"qc_001","resolution":"dismissed_intentional","note":"dramatic fade"}"#,
    );
    assert_eq!(status, 200, "{resolved}");
    assert_eq!(
        resolved.get("ready_for_delivery").and_then(Json::as_bool),
        Some(true)
    );

    let (status, submitted) = post_json(
        harness.port,
        &format!("/v1/studio/plans/{plan_id}/items/{item_id}/submit"),
        "{}",
    );
    assert_eq!(status, 200, "{submitted}");
    assert_eq!(field_str(&submitted, "state"), "review");
}
