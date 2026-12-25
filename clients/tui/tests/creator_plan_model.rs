//! The plan card, delivery check and hard-no models read what the daemon holds.
//! Nothing here keeps its own copy of a count, a cost or a status.

use hutch_tui::work::creator_plan::{
    Cost, PlanCard, PlanPhase, PlanRow, draft_options, plan_output_path,
};
use hutch_tui::work::creator_qc::{CheckState, QcCard};
use hutch_tui::work::creator_style::{
    StyleCard, default_profile, remove_hard_no, set_severity, with_hard_no,
};
use serde_json::{Value, json};

fn plan(approval: &str, state: &str) -> Value {
    json!({
        "edit_plan_id": "ep_1", "project_id": "prj_1", "state": state, "revision": 2,
        "plan_hash": "sha256:abc",
        "selected_takes": [],
        "cut_list": [
            { "segment_id": "seg_01", "action": "keep", "timeline_in_us": 0, "timeline_out_us": 4_000_000, "reason": "base_cut" },
            { "segment_id": "seg_02", "action": "drop", "timeline_in_us": 4_000_000, "timeline_out_us": 6_000_000, "reason": "silence" },
            { "segment_id": "seg_03", "action": "keep", "timeline_in_us": 6_000_000, "timeline_out_us": 9_000_000, "reason": "base_cut" }
        ],
        "b_roll_slots": [
            { "slot_id": "b1", "source": "generated", "estimated_cost_usd": 0.4 },
            { "slot_id": "b2", "source": "generated", "estimated_cost_usd": 0.25 },
            { "slot_id": "b3", "source": "library" }
        ],
        "chapter_markers": [{ "at_us": 0, "label": "Intro" }, { "at_us": 5_000_000, "label": "Demo" }],
        "proposed_shorts": [
            { "short_id": "short_01", "hook_text": "The hook", "start_us": 0, "end_us": 3_000_000, "aspect": "9:16",
              "target_platforms": ["youtube_short", "tiktok_video"] },
            { "short_id": "short_02", "hook_text": "Second", "start_us": 1_000_000, "end_us": 2_000_000, "aspect": "9:16", "enabled": false }
        ],
        "approval": { "state": approval },
        "hard_no_audit": { "passed": true, "violations": [], "warnings": [] }
    })
}

#[test]
fn a_plan_card_reports_cuts_shorts_chapters_and_runtime_from_the_plan() {
    let card = PlanCard::from_json(&plan("pending", "awaiting_confirmation"));
    assert_eq!(card.plan_id, "ep_1");
    assert_eq!(card.project_id, "prj_1");
    assert_eq!(card.revision, 2);
    assert_eq!(card.phase, PlanPhase::NeedsYou);
    assert_eq!((card.takes_kept(), card.takes_total()), (2, 3));
    assert_eq!(
        card.runtime_us(),
        7_000_000,
        "dropped segments do not count"
    );
    assert_eq!(
        card.shorts_on(),
        1,
        "a Short that is switched off is not counted"
    );
    assert_eq!(card.chapters.len(), 2);
    assert_eq!(card.broll_slots, 3);
}

#[test]
fn generated_cost_is_a_sum_only_when_every_generated_slot_has_a_price() {
    let card = PlanCard::from_json(&plan("pending", "awaiting_confirmation"));
    assert_eq!(card.cost, Cost::Usd(0.65));
    let mut unpriced = plan("pending", "awaiting_confirmation");
    unpriced["b_roll_slots"][1]["estimated_cost_usd"] = Value::Null;
    assert_eq!(PlanCard::from_json(&unpriced).cost, Cost::Unavailable);
    let mut none = plan("pending", "awaiting_confirmation");
    none["b_roll_slots"] = json!([{ "slot_id": "b3", "source": "library" }]);
    assert_eq!(PlanCard::from_json(&none).cost, Cost::None);
}

#[test]
fn phase_follows_the_daemons_approval_never_a_local_flag() {
    assert_eq!(
        PlanCard::from_json(&plan("approved", "approved")).phase,
        PlanPhase::Approved
    );
    assert_eq!(
        PlanCard::from_json(&plan("denied", "rejected")).phase,
        PlanPhase::Rejected
    );
    assert_eq!(
        PlanCard::from_json(&plan("approved", "awaiting_confirmation")).phase,
        PlanPhase::NeedsYou,
        "approval that no longer matches the plan state does not count"
    );
}

#[test]
fn a_failed_hard_no_audit_blocks_approval_and_says_why() {
    let mut blocked = plan("pending", "awaiting_confirmation");
    blocked["hard_no_audit"] = json!({
        "passed": false,
        "violations": [{ "rule": "no_all_caps_captions", "detail": "Captions are in all caps" }, { "rule": "no_fast_zoom_cuts" }]
    });
    let card = PlanCard::from_json(&blocked);
    assert!(card.audit_blocked);
    assert_eq!(
        card.violations,
        ["Captions are in all caps", "no_fast_zoom_cuts"]
    );
    assert!(!PlanCard::from_json(&plan("pending", "awaiting_confirmation")).audit_blocked);
}

#[test]
fn rows_list_every_segment_then_every_short_and_toggle_builds_the_daemons_change() {
    let card = PlanCard::from_json(&plan("pending", "awaiting_confirmation"));
    assert_eq!(
        card.rows(),
        [
            PlanRow::Cut(0),
            PlanRow::Cut(1),
            PlanRow::Cut(2),
            PlanRow::Short(0),
            PlanRow::Short(1)
        ]
    );
    assert_eq!(
        card.toggle_change(PlanRow::Cut(0)),
        json!({ "op": "update_cut", "segment_id": "seg_01", "action": "drop" })
    );
    assert_eq!(
        card.toggle_change(PlanRow::Cut(1)),
        json!({ "op": "update_cut", "segment_id": "seg_02", "action": "keep" })
    );
    assert_eq!(
        card.toggle_change(PlanRow::Short(1)),
        json!({ "op": "toggle_short", "short_id": "short_02", "enabled": true })
    );
}

#[test]
fn a_render_is_named_after_the_first_clip_in_the_real_project_shape() {
    // The daemon keys assets by id and lists clips on tracks.
    let project = json!({
        "name": "Shapes",
        "canvas": { "width": 1920, "height": 1080 },
        "assets": {
            "a0": { "kind": "audio", "path": "audio/music/bed.wav" },
            "a1": { "kind": "video", "path": "footage/raw/Launch Day.mov" }
        },
        "tracks": [{ "id": "v1", "kind": "video", "clips": [{ "id": "clip_1", "asset": "a1" }] }]
    });
    assert_eq!(
        plan_output_path(&project, true, 1_800_000_000),
        "renders/Launch-Day-final-tro8w0.mp4"
    );
    let no_tracks = json!({ "name": "Shapes", "assets": { "a1": { "path": "clips/one.mp4" } } });
    assert_eq!(
        plan_output_path(&no_tracks, true, 0),
        "renders/one-final-0.mp4"
    );
    let nothing = json!({ "name": "My Launch!" });
    assert_eq!(
        plan_output_path(&nothing, true, 0),
        "renders/My-Launch-final-0.mp4"
    );
}

#[test]
fn render_names_and_draft_options_match_the_desktop() {
    let project = json!({ "assets": [{ "path": "footage/raw/Launch Day.mov" }], "canvas": { "width": 1920, "height": 1080 } });
    assert_eq!(
        plan_output_path(&project, false, 1_800_000_000),
        "renders/Launch-Day-draft-480p-tro8w0.mp4"
    );
    assert_eq!(
        plan_output_path(&project, true, 1_800_000_000),
        "renders/Launch-Day-final-tro8w0.mp4"
    );
    assert_eq!(
        draft_options(&project),
        json!({ "hw": "auto", "preview_max_width": 854 })
    );
    let vertical = json!({ "canvas": { "width": 1080, "height": 1920 } });
    assert_eq!(draft_options(&vertical)["preview_max_width"], 480);
    assert_eq!(
        plan_output_path(&vertical, false, 0),
        "renders/video-draft-480p-0.mp4"
    );
}

fn report(findings: Value) -> Value {
    json!({
        "qc_id": "qc_9", "path": "renders/a-final.mp4", "ready_for_delivery": false,
        "checks_run": ["av_sync_drift", "ebur128_loudness"],
        "sync_offset_ms": 12.0,
        "loudness": { "integrated_lufs": -21.8, "true_peak_dbtp": -20.3 },
        "findings": findings
    })
}

#[test]
fn a_delivery_check_summarises_sync_loudness_peak_and_safe_zone_honestly() {
    let finding = json!([
        { "finding_id": "qc_001", "kind": "loudness_violation", "severity": "block", "at_us": 0, "resolution": "pending",
          "detail": "integrated loudness -21.8 LUFS", "evidence": { "frame_timestamps_us": [0, 150000], "contact_sheet": "/x/contact-0.png" } },
        { "finding_id": "qc_002", "kind": "frozen_frame", "severity": "warn", "at_us": 1_500_000, "resolution": "dismissed_intentional" }
    ]);
    let qc = QcCard::from_report(&report(finding), Some(true));
    assert_eq!(qc.qc_id, "qc_9");
    assert_eq!(qc.path, "renders/a-final.mp4");
    assert!(!qc.ready);
    assert_eq!((qc.blocking(), qc.warnings(), qc.dismissed()), (1, 0, 1));
    let by = |id: &str| {
        qc.checks
            .iter()
            .find(|c| c.id == id)
            .unwrap_or_else(|| panic!("check {id}"))
    };
    assert_eq!(
        (by("sync").value.as_str(), by("sync").state),
        ("12 ms", CheckState::Pass)
    );
    assert_eq!(
        (by("loudness").value.as_str(), by("loudness").state),
        ("−21.8 LUFS", CheckState::Fail)
    );
    assert_eq!(by("peak").state, CheckState::Pass);
    assert_eq!(
        by("safe_zone").state,
        CheckState::Unchecked,
        "the check did not run, so it is not claimed"
    );
    assert_eq!(qc.synthetic, Some(true));
    assert_eq!(qc.findings[0].label, "Loudness off target");
    assert_eq!(
        qc.findings[1].at, "0:02",
        "1.5 s rounds up, like the Desktop clock"
    );
    assert_eq!(qc.findings[0].sheet, "/x/contact-0.png");
}

#[test]
fn unmeasured_values_say_not_measured_and_a_hit_in_the_safe_zone_check_fails() {
    let mut value = report(json!([]));
    value["sync_offset_ms"] = Value::Null;
    value["loudness"] = Value::Null;
    value["checks_run"] = json!(["safe_zone_overlap"]);
    value["findings"] = json!([{ "finding_id": "q1", "kind": "safe_zone_overlap", "severity": "warn", "at_us": 0, "resolution": "pending" }]);
    let qc = QcCard::from_report(&value, None);
    let by = |id: &str| qc.checks.iter().find(|c| c.id == id).unwrap();
    assert_eq!(
        (by("sync").value.as_str(), by("sync").state),
        ("Not measured", CheckState::Unchecked)
    );
    assert_eq!(by("loudness").value, "Not measured");
    assert_eq!(
        (by("safe_zone").value.as_str(), by("safe_zone").state),
        ("Caption overlaps", CheckState::Fail)
    );
    assert_eq!(
        qc.synthetic, None,
        "unknown stays unknown instead of becoming no"
    );
}

#[test]
fn hard_no_edits_keep_every_other_key_and_never_duplicate_a_rule() {
    let mut profile = json!({
        "profile_id": "style_default", "name": "Mine", "version": 3, "confirmed_at": "t",
        "pacing": { "min_silence_ms": 350 }, "future_key": { "kept": true },
        "hard_no": [{ "id": "hn_caps", "rule": "no_all_caps_captions", "scope": "captions", "severity": "block" }]
    });
    assert!(
        with_hard_no(&mut profile, "no_all_caps_captions", "block").is_err(),
        "already there"
    );
    with_hard_no(&mut profile, "no_fast_zoom_cuts", "warn").expect("added");
    assert_eq!(profile["hard_no"][1]["rule"], "no_fast_zoom_cuts");
    assert_eq!(profile["hard_no"][1]["severity"], "warn");
    assert_eq!(profile["hard_no"][1]["scope"], "zoom");
    assert_eq!(profile["future_key"], json!({ "kept": true }));
    assert!(
        with_hard_no(&mut profile, "no_such_rule", "block")
            .unwrap_err()
            .contains("no_such_rule")
    );
    set_severity(&mut profile, "no_all_caps_captions", "warn").expect("changed");
    assert_eq!(profile["hard_no"][0]["severity"], "warn");
    assert!(set_severity(&mut profile, "no_all_caps_captions", "maybe").is_err());
    remove_hard_no(&mut profile, "no_all_caps_captions").expect("removed");
    assert_eq!(profile["hard_no"].as_array().unwrap().len(), 1);
    assert!(
        remove_hard_no(&mut profile, "no_all_caps_captions").is_err(),
        "nothing left to remove"
    );
}

#[test]
fn a_style_card_lists_the_rules_and_a_first_style_starts_from_the_engines_defaults() {
    let profile = json!({
        "profile_id": "style_default", "name": "Mine", "version": 3, "confirmed_at": "2026-12-24T00:00:00Z",
        "hard_no": [{ "id": "hn_caps", "rule": "no_all_caps_captions", "scope": "captions", "severity": "warn" }]
    });
    let card = StyleCard::from_json(&profile);
    assert_eq!(
        (card.name.as_str(), card.version, card.confirmed),
        ("Mine", 3, true)
    );
    assert_eq!(card.rules[0].label, "No all-caps captions");
    assert_eq!(card.rules[0].severity, "warn");
    let first = default_profile();
    assert_eq!(first["hard_no"], json!([]));
    assert_eq!(first["audio_and_music"]["target_lufs"], -14);
    assert_eq!(first["pacing"]["min_silence_ms"], 350);
}
