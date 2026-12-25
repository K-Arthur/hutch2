#[test]
fn a_render_the_person_approved_is_checked_once_when_it_finishes_and_never_approves_anything() {
    let (mut app, rx) = app_with(plan("pending", "awaiting_confirmation", true));
    app.apply_creator_plan_outcome(Ok(PlanOutcome::Rendering {
        job_id: "job-7".into(),
        notice: "started".into(),
    }));
    assert!(
        matches!(drain(&rx)[..], [WorkerCommand::CreatorRefresh]),
        "the job list is read once so the progress stream can start"
    );
    app.apply_creator_snapshot(Ok(CreatorSnapshot {
        jobs: vec![job("rendering", "")],
        ..CreatorSnapshot::default()
    }));
    assert!(
        drain(&rx)
            .iter()
            .all(|c| !matches!(c, WorkerCommand::CreatorDeliveryCheck { .. })),
        "not before it finishes"
    );
    app.apply_creator_media_event("media.job", &json!({ "job_id": "job-7", "output": "renders/launch-final-x.mp4", "state": "completed", "percent": 100.0 }));
    let sent: Vec<WorkerCommand> = drain(&rx)
        .into_iter()
        .filter(|c| !matches!(c, WorkerCommand::CreatorStreamStop))
        .collect();
    let [WorkerCommand::CreatorDeliveryCheck { path, job_id }] = &sent[..] else {
        panic!("one check, got {}", sent.len())
    };
    assert_eq!(
        (path.as_str(), job_id.as_str()),
        ("renders/launch-final-x.mp4", "job-7")
    );
    app.apply_creator_media_event("media.job", &json!({ "job_id": "job-7", "output": "renders/launch-final-x.mp4", "state": "completed", "percent": 100.0 }));
    app.apply_creator_snapshot(Ok(CreatorSnapshot {
        jobs: vec![job("completed", "renders/launch-final-x.mp4")],
        ..CreatorSnapshot::default()
    }));
    assert!(
        drain(&rx).iter().all(|c| !matches!(
            c,
            WorkerCommand::CreatorDeliveryCheck { .. } | WorkerCommand::CreatorPlanDecide { .. }
        )),
        "checked once, and no decision from an event"
    );
}

#[test]
fn a_failed_render_is_reported_and_not_checked() {
    let (mut app, rx) = app_with(plan("pending", "awaiting_confirmation", true));
    app.apply_creator_plan_outcome(Ok(PlanOutcome::Rendering {
        job_id: "job-7".into(),
        notice: "started".into(),
    }));
    drain(&rx);
    app.apply_creator_snapshot(Ok(CreatorSnapshot {
        jobs: vec![job("failed", "")],
        ..CreatorSnapshot::default()
    }));
    assert!(drain(&rx).is_empty());
    assert!(
        notice(&app).starts_with("render failed"),
        "{}",
        notice(&app)
    );
}

#[test]
fn a_finished_check_moves_a_person_on_the_plan_pane_to_the_result_and_not_anyone_else() {
    let (mut app, _rx) = app_with(plan("approved", "approved", true));
    app.apply_creator_plan_outcome(Ok(PlanOutcome::Checked {
        card: qc(false),
        notice: "delivery check found things to look at".into(),
    }));
    assert_eq!(app.work.creator.pane, CreatorPane::Check);
    let (mut elsewhere, _rx) = app_with(plan("approved", "approved", true));
    press(&mut elsewhere, '6');
    elsewhere.apply_creator_plan_outcome(Ok(PlanOutcome::Checked {
        card: qc(false),
        notice: "x".into(),
    }));
    assert_eq!(elsewhere.work.creator.pane, CreatorPane::Style);
}

#[test]
fn finding_keys_send_the_daemons_resolution_and_drafts_need_a_passing_check() {
    let (mut app, rx) = app_with(plan("approved", "approved", true));
    app.apply_creator_plan_outcome(Ok(PlanOutcome::Checked {
        card: qc(false),
        notice: String::new(),
    }));
    drain(&rx);
    for (ch, resolution) in [
        ('i', "dismissed_intentional"),
        ('m', "confirmed_defect"),
        ('u', "pending"),
    ] {
        press(&mut app, ch);
        let sent = drain(&rx);
        let [
            WorkerCommand::CreatorQcResolve {
                qc_id,
                finding_id,
                resolution: got,
                synthetic,
            },
        ] = &sent[..]
        else {
            panic!("one resolve for {ch}")
        };
        assert_eq!(
            (
                qc_id.as_str(),
                finding_id.as_str(),
                got.as_str(),
                *synthetic
            ),
            ("qc_9", "qc_001", resolution, Some(true))
        );
    }
    press(&mut app, 'q');
    assert!(
        drain(&rx).is_empty(),
        "a render that did not pass is never queued"
    );
    assert!(
        notice(&app).contains("not ready for delivery"),
        "{}",
        notice(&app)
    );
    app.apply_creator_plan_outcome(Ok(PlanOutcome::Checked {
        card: qc(true),
        notice: String::new(),
    }));
    press(&mut app, 'q');
    assert!(
        matches!(&drain(&rx)[..], [WorkerCommand::CreatorQueueDrafts { path }] if path == "renders/launch-final-x.mp4")
    );
}
