fn report() -> Value {
    json!({
        "qc_id": "qc_9", "path": "renders/launch-short-final-x.mp4", "ready_for_delivery": false,
        "checks_run": ["ebur128_loudness"], "loudness": { "integrated_lufs": -21.8, "true_peak_dbtp": -20.3 },
        "findings": [{ "finding_id": "qc_001", "kind": "loudness_violation", "severity": "block", "at_us": 0, "resolution": "pending" }]
    })
}

#[test]
fn the_delivery_check_reads_the_synthetic_flag_from_the_render_job() {
    let daemon = mock(vec![
        ("POST /v1/media/delivery-check", report()),
        (
            "GET /v1/media/jobs",
            json!([{ "job_id": "job-7", "summary": { "contains_synthetic_media": true } }]),
        ),
    ]);
    let (tx, rx) = spawn(daemon.port);
    tx.send(WorkerCommand::CreatorDeliveryCheck {
        path: "renders/launch-short-final-x.mp4".into(),
        job_id: "job-7".into(),
    })
    .unwrap();
    let Ok(PlanOutcome::Checked { card, notice }) = outcome(&rx) else {
        panic!("expected a check")
    };
    assert_eq!(
        (card.qc_id.as_str(), card.ready, card.synthetic),
        ("qc_9", false, Some(true))
    );
    assert_eq!(notice, "delivery check found things to look at");
    let log = finish(tx, daemon);
    assert_eq!(
        body(&log, "POST /v1/media/delivery-check"),
        &json!({ "path": "renders/launch-short-final-x.mp4" })
    );
}

#[test]
fn a_finding_decision_is_sent_with_the_daemons_resolution_names_and_the_report_is_read_again() {
    let daemon = mock(vec![
        ("POST /v1/media/qc/qc_9/resolve", json!({})),
        ("GET /v1/media/qc/qc_9", report()),
    ]);
    let (tx, rx) = spawn(daemon.port);
    tx.send(WorkerCommand::CreatorQcResolve {
        qc_id: "qc_9".into(),
        finding_id: "qc_001".into(),
        resolution: "dismissed_intentional".into(),
        synthetic: Some(false),
    })
    .unwrap();
    let Ok(PlanOutcome::Checked { card, .. }) = outcome(&rx) else {
        panic!("expected the report")
    };
    assert_eq!(card.synthetic, Some(false), "the flag survives the re-read");
    let log = finish(tx, daemon);
    assert_eq!(
        body(&log, "POST /v1/media/qc/qc_9/resolve"),
        &json!({ "finding_id": "qc_001", "resolution": "dismissed_intentional" })
    );
}

#[test]
fn nle_export_names_the_folder_after_the_clip_and_omits_formats_for_all_three() {
    let reply =
        json!({ "formats": ["fcpxml", "xmeml", "otio"], "output_dir": "exports/nle/launch-short" });
    let daemon = mock(vec![
        ("GET /v1/media/projects/prj_1", project()),
        ("POST /v1/media/projects/prj_1/export-nle", reply),
    ]);
    let (tx, rx) = spawn(daemon.port);
    tx.send(WorkerCommand::CreatorNleExport {
        project_id: "prj_1".into(),
        plan_id: "ep_1".into(),
        qc_id: "qc_9".into(),
        formats: vec![],
    })
    .unwrap();
    let Ok(PlanOutcome::Notice(text)) = outcome(&rx) else {
        panic!("expected a notice")
    };
    assert_eq!(
        text,
        "NLE export: 3 timeline files and a cut report in exports/nle/launch-short"
    );
    tx.send(WorkerCommand::CreatorNleExport {
        project_id: "prj_1".into(),
        plan_id: "ep_1".into(),
        qc_id: String::new(),
        formats: vec!["otio".into()],
    })
    .unwrap();
    outcome(&rx).expect("second export");
    let log = finish(tx, daemon);
    let exports: Vec<&Value> = log
        .iter()
        .filter(|(r, _)| r.ends_with("/export-nle"))
        .map(|(_, b)| b)
        .collect();
    assert_eq!(
        exports[0],
        &json!({ "output_dir": "exports/nle/launch-short", "edit_plan_id": "ep_1", "qc_id": "qc_9" })
    );
    assert_eq!(exports[1]["formats"], json!(["otio"]));
    assert!(exports[1].get("qc_id").is_none());
}

#[test]
fn queued_drafts_are_drafts_only_and_the_post_is_never_submitted_scheduled_or_published() {
    let daemon = mock(vec![
        ("POST /v1/studio/plans", json!({ "plan_id": "plan_5" })),
        (
            "POST /v1/studio/plans/plan_5/items",
            json!({ "item_id": "i" }),
        ),
    ]);
    let (tx, rx) = spawn(daemon.port);
    tx.send(WorkerCommand::CreatorQueueDrafts {
        path: "renders/launch-short-final-x.mp4".into(),
    })
    .unwrap();
    let Ok(PlanOutcome::Notice(text)) = outcome(&rx) else {
        panic!("expected a notice")
    };
    assert!(text.starts_with("3 drafts queued"), "{text}");
    let log = finish(tx, daemon);
    assert_eq!(
        body(&log, "POST /v1/studio/plans"),
        &json!({ "campaign": { "name": "Drafts: launch-short-final-x.mp4" } })
    );
    let modes: Vec<(String, String)> = log
        .iter()
        .filter(|(r, _)| r.ends_with("/items"))
        .map(|(_, b)| {
            (
                b["platform"].as_str().unwrap().to_string(),
                b["publish_mode"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    assert_eq!(
        modes,
        [
            ("youtube_short".into(), "dry_run".into()),
            ("instagram_reel".into(), "dry_run".into()),
            ("tiktok_video".into(), "inbox".into())
        ]
    );
    assert!(
        log.iter().all(|(_, b)| b["media"].is_null()
            || b["media"]["path"] == "renders/launch-short-final-x.mp4")
    );
    for forbidden in ["submit", "schedule", "approve", "publish", "reschedule"] {
        assert!(
            requests(&log).iter().all(|r| !r.ends_with(forbidden)),
            "{forbidden} must never be called"
        );
    }
}

#[test]
fn a_draft_that_cannot_be_added_says_how_many_were_queued() {
    let daemon = mock(vec![(
        "POST /v1/studio/plans",
        json!({ "plan_id": "plan_5" }),
    )]);
    let (tx, rx) = spawn(daemon.port);
    tx.send(WorkerCommand::CreatorQueueDrafts {
        path: "renders/a.mp4".into(),
    })
    .unwrap();
    let error = outcome(&rx).expect_err("items route is missing");
    assert!(error.contains("queued 0 of 3 drafts"), "{error}");
    finish(tx, daemon);
}

fn saved_style() -> Value {
    json!({
        "profile_id": "style_default", "name": "Mine", "version": 3, "confirmed_at": "t", "confirmed_hash": "h",
        "pacing": { "min_silence_ms": 350 }, "future_key": { "kept": true },
        "hard_no": [{ "id": "hn_caps", "rule": "no_all_caps_captions", "scope": "captions", "severity": "block" }]
    })
}

#[test]
fn a_hard_no_edit_saves_the_whole_profile_unconfirmed_then_confirms_it() {
    let mut confirmed = saved_style();
    confirmed["version"] = json!(4);
    let daemon = mock(vec![
        ("GET /v1/media/style-profiles", json!([saved_style()])),
        ("PUT /v1/media/style-profiles/style_default", saved_style()),
        (
            "POST /v1/media/style-profiles/style_default/confirm",
            confirmed,
        ),
        ("GET /v1/media/edit-plans", json!([])),
    ]);
    let (tx, rx) = spawn(daemon.port);
    tx.send(WorkerCommand::CreatorHardNo {
        edit: HardNoEdit::Add {
            rule: "no_fast_zoom_cuts".into(),
            severity: "warn".into(),
        },
    })
    .unwrap();
    let Ok(PlanOutcome::Style { card, notice }) = outcome(&rx) else {
        panic!("expected a style")
    };
    assert_eq!(
        (card.version, notice.as_str()),
        (4, "saved as v4 and confirmed")
    );
    let log = finish(tx, daemon);
    let sent = body(&log, "PUT /v1/media/style-profiles/style_default");
    assert_eq!(
        sent["future_key"],
        json!({ "kept": true }),
        "keys this client does not show are kept"
    );
    assert_eq!(sent["confirmed_at"], Value::Null);
    assert_eq!(sent["hard_no"][1]["rule"], "no_fast_zoom_cuts");
    assert_eq!(sent["hard_no"][1]["severity"], "warn");
    assert_eq!(
        requests(&log)[..3],
        [
            "GET /v1/media/style-profiles",
            "PUT /v1/media/style-profiles/style_default",
            "POST /v1/media/style-profiles/style_default/confirm"
        ]
    );
}

#[test]
fn a_first_hard_no_creates_the_style_from_the_defaults() {
    let created = json!({ "profile_id": "style_default", "name": "My style", "version": 1, "confirmed_at": null, "hard_no": [] });
    let daemon = mock(vec![
        ("GET /v1/media/style-profiles", json!([])),
        ("POST /v1/media/style-profiles", created.clone()),
        (
            "POST /v1/media/style-profiles/style_default/confirm",
            created,
        ),
        ("GET /v1/media/edit-plans", json!([])),
    ]);
    let (tx, rx) = spawn(daemon.port);
    tx.send(WorkerCommand::CreatorHardNo {
        edit: HardNoEdit::Add {
            rule: "no_all_caps_captions".into(),
            severity: "block".into(),
        },
    })
    .unwrap();
    outcome(&rx).expect("saved");
    let log = finish(tx, daemon);
    let sent = body(&log, "POST /v1/media/style-profiles");
    assert_eq!(sent["audio_and_music"]["target_lufs"], -14);
    assert_eq!(sent["hard_no"][0]["rule"], "no_all_caps_captions");
}

#[test]
fn a_bad_hard_no_edit_is_refused_before_anything_is_saved() {
    let daemon = mock(vec![(
        "GET /v1/media/style-profiles",
        json!([saved_style()]),
    )]);
    let (tx, rx) = spawn(daemon.port);
    tx.send(WorkerCommand::CreatorHardNo {
        edit: HardNoEdit::Remove {
            rule: "no_fast_zoom_cuts".into(),
        },
    })
    .unwrap();
    let error = outcome(&rx).expect_err("not on the list");
    assert!(error.contains("not on the list"), "{error}");
    let log = finish(tx, daemon);
    assert!(
        requests(&log)
            .iter()
            .all(|r| !r.starts_with("PUT") && !r.starts_with("POST"))
    );
}

#[test]
fn a_plan_refresh_reads_plans_and_style_and_lists_a_failure_instead_of_hiding_it() {
    let daemon = mock(vec![(
        "GET /v1/media/style-profiles",
        json!([saved_style()]),
    )]);
    let (tx, rx) = spawn(daemon.port);
    tx.send(WorkerCommand::CreatorPlanRefresh).unwrap();
    let snapshot = loop {
        if let AppEvent::CreatorPlanSnapshot(result) =
            rx.recv_timeout(Duration::from_secs(5)).expect("a snapshot")
        {
            break result.expect("a snapshot, not an error");
        }
    };
    assert_eq!(
        snapshot.style.as_ref().map(|s| s.name.as_str()),
        Some("Mine"),
        "the style still loads"
    );
    assert_eq!(snapshot.errors.len(), 1, "{:?}", snapshot.errors);
    assert!(
        snapshot.errors[0].starts_with("edit plans:"),
        "{:?}",
        snapshot.errors
    );
    let log = finish(tx, daemon);
    assert_eq!(
        requests(&log),
        ["GET /v1/media/edit-plans", "GET /v1/media/style-profiles"]
    );
}

#[test]
fn an_idle_worker_makes_no_plan_requests() {
    let daemon = mock(vec![]);
    let (tx, _rx) = spawn(daemon.port);
    thread::sleep(Duration::from_millis(250));
    assert!(finish(tx, daemon).is_empty(), "0 req/s idle");
}
