#[test]
fn nle_slash_commands_map_names_to_the_daemons_formats() {
    let (mut app, rx) = app_with(plan("approved", "approved", true));
    let formats = |app: &mut App, cmd: &str| -> Option<Vec<String>> {
        app.execute_creator_slash(cmd);
        drain(&rx).into_iter().find_map(|c| match c {
            WorkerCommand::CreatorNleExport { formats, .. } => Some(formats),
            _ => None,
        })
    };
    assert_eq!(formats(&mut app, "/nle"), Some(vec![]));
    assert_eq!(
        formats(&mut app, "/nle resolve"),
        Some(vec!["fcpxml".into()])
    );
    assert_eq!(
        formats(&mut app, "/nle premiere"),
        Some(vec!["xmeml".into()])
    );
    assert_eq!(formats(&mut app, "/nle xml"), Some(vec!["xmeml".into()]));
    assert_eq!(formats(&mut app, "/nle otio"), Some(vec!["otio".into()]));
    assert_eq!(formats(&mut app, "/nle sony"), None);
    assert!(
        notice(&app).contains("unknown NLE format sony"),
        "{}",
        notice(&app)
    );
    press(&mut app, 'n');
    assert!(
        matches!(&drain(&rx)[..], [WorkerCommand::CreatorNleExport { project_id, plan_id, formats, .. }] if project_id == "prj_1" && plan_id == "ep_1" && formats.is_empty())
    );
}

#[test]
fn hardno_slash_commands_add_remove_and_change_severity_by_a_short_name() {
    let (mut app, rx) = app_with(plan("approved", "approved", true));
    let edit = |app: &mut App, cmd: &str| -> Option<HardNoEdit> {
        app.execute_creator_slash(cmd);
        drain(&rx).into_iter().find_map(|c| match c {
            WorkerCommand::CreatorHardNo { edit } => Some(edit),
            _ => None,
        })
    };
    let add = |rule: &str, severity: &str| {
        Some(HardNoEdit::Add {
            rule: rule.into(),
            severity: severity.into(),
        })
    };
    assert_eq!(
        edit(&mut app, "/hardno add all_caps_captions"),
        add("no_all_caps_captions", "block")
    );
    assert_eq!(
        edit(&mut app, "/hardno add zoom warn"),
        add("no_fast_zoom_cuts", "warn")
    );
    assert_eq!(
        edit(&mut app, "/hardno remove no_stock_whoosh_sfx"),
        Some(HardNoEdit::Remove {
            rule: "no_stock_whoosh_sfx".into()
        })
    );
    assert_eq!(
        edit(&mut app, "/hardno warn faces"),
        Some(HardNoEdit::Severity {
            rule: "no_ai_generated_faces".into(),
            severity: "warn".into()
        })
    );
    assert_eq!(edit(&mut app, "/hardno add nonsense"), None);
    assert!(
        notice(&app).contains("not a hard-no rule"),
        "{}",
        notice(&app)
    );
    assert_eq!(edit(&mut app, "/hardno add no"), None);
    assert!(notice(&app).contains("matches 7 rules"), "{}", notice(&app));
    assert_eq!(edit(&mut app, "/hardno explode caps"), None);
    app.execute_creator_slash("/hardno");
    assert_eq!(app.work.creator.pane, CreatorPane::Style);
}

#[test]
fn style_pane_keys_toggle_severity_and_remove_the_selected_rule() {
    let (mut app, rx) = app_with(plan("approved", "approved", true));
    press(&mut app, '6');
    press(&mut app, 'j');
    press(&mut app, 's');
    assert!(
        matches!(&drain(&rx)[..], [WorkerCommand::CreatorHardNo { edit: HardNoEdit::Severity { rule, severity } }] if rule == "no_fast_zoom_cuts" && severity == "block")
    );
    press(&mut app, 'x');
    assert!(
        matches!(&drain(&rx)[..], [WorkerCommand::CreatorHardNo { edit: HardNoEdit::Remove { rule } }] if rule == "no_fast_zoom_cuts")
    );
}

fn assert_plan_pane(app: &App) {
    for (w, h) in [(80, 24), (120, 40)] {
        let text = screen(app, w, h);
        for want in [
            "CREATOR STUDIO",
            "NEEDS YOU",
            "keep",
            "seg_02",
            "Short short_01",
            "Hard-no check passed",
            "Nothing posts without you",
        ] {
            assert!(
                text.contains(want),
                "{w}x{h} plan pane is missing {want:?}:\n{text}"
            );
        }
    }
    for (w, h) in [(80, 24), (120, 40)] {
        let text = screen(app, w, h);
        assert!(text.contains("1 of 2 takes kept"), "{w}x{h}:\n{text}");
        assert!(
            text.contains("1 Short")
                && !text.contains("1 Shorts")
                && text.contains("1 chapter")
                && !text.contains("1 chapters"),
            "{w}x{h}: singular nouns:\n{text}"
        );
        assert!(
            text.contains("generated B-roll est. $0.40"),
            "{w}x{h}: the cost comes from the plan:\n{text}"
        );
        assert!(
            text.contains("d draft at 480p") && text.contains("a approve and render"),
            "{w}x{h}: the keys are spelled out:\n{text}"
        );
    }
}

fn assert_check_and_style_panes(app: &mut App) {
    app.apply_creator_plan_outcome(Ok(PlanOutcome::Checked {
        card: qc(false),
        notice: String::new(),
    }));
    for (w, h) in [(80, 24), (120, 40)] {
        let text = screen(app, w, h);
        for want in [
            "NOT READY",
            "1 blocking",
            "Loudness",
            "FAIL",
            "Loudness off target",
            "Synthetic media: yes",
        ] {
            assert!(
                text.contains(want),
                "{w}x{h} check pane is missing {want:?}:\n{text}"
            );
        }
    }
    press(app, '6');
    for (w, h) in [(80, 24), (120, 40)] {
        let text = screen(app, w, h);
        for want in ["Mine", "v3", "No all-caps captions", "warns", "/hardno add"] {
            assert!(
                text.contains(want),
                "{w}x{h} style pane is missing {want:?}:\n{text}"
            );
        }
    }
}

#[test]
fn the_panes_render_cleanly_at_80x24_and_120x40() {
    let (mut app, _rx) = app_with(plan("pending", "awaiting_confirmation", true));
    assert_plan_pane(&app);
    assert_check_and_style_panes(&mut app);
}

#[test]
fn a_blocked_plan_and_a_failed_read_are_shown_not_hidden() {
    let (app, _rx) = app_with(plan("pending", "awaiting_confirmation", false));
    let text = screen(&app, 120, 40);
    assert!(
        text.contains("Hard-no check blocked: Captions are in all caps"),
        "{text}"
    );
    let mut broken = App::new(true);
    broken.open_creator(Some(CreatorPane::Plan));
    broken.apply_creator_plan_snapshot(Ok(PlanSnapshot {
        errors: vec!["edit plans: daemon down".into()],
        ..PlanSnapshot::default()
    }));
    let text = screen(&broken, 120, 40);
    assert!(
        text.contains("Could not read edit plans: daemon down"),
        "{text}"
    );
    assert!(
        notice(&broken).contains("could not read edit plans"),
        "{}",
        notice(&broken)
    );
    let loading = App::new(true);
    assert!(!screen(&loading, 80, 24).contains("NEEDS YOU"));
}

#[test]
fn the_palette_lists_the_new_creator_actions() {
    let app = App::new(true);
    let labels: Vec<String> = app
        .palette_entries("creator")
        .into_iter()
        .map(|(label, _)| label)
        .collect();
    for want in [
        "edit plan review",
        "delivery check",
        "export NLE timeline",
        "hard-no rules",
    ] {
        assert!(
            labels.iter().any(|l| l.contains(want)),
            "{want} missing from {labels:?}"
        );
    }
    let _: Value = json!(null);
}
