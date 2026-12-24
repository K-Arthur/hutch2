mod support;

use crossterm::event::{KeyCode, KeyModifiers};
use hutch_tui::app::{App, Overlay, Screen};
use hutch_tui::events::{AppEvent, WorkerCommand};
use hutch_tui::model::{ConnectResult, DaemonFailure, DaemonStatus, Problem};
use hutch_tui::ui;
use hutch_tui::work::feed::FeedInstructionsView;
use serde_json::json;
use support::t3::*;
use support::t4::cloud_model;
use support::t5::*;
use support::t5_data::brief_value;
use support::*;

fn instructions_view() -> FeedInstructionsView {
    serde_json::from_value(json!({
        "exists": true,
        "content": "Design jobs near me",
        "updated_at": "2026-12-23T01:00:00Z",
        "versions": [
            {"id": "v-2", "label": "First draft", "saved_at": "2026-12-23T01:00:00Z"},
            {"id": "v-1", "label": "Starter", "saved_at": "2026-12-22T01:00:00Z"}
        ]
    }))
    .expect("instructions")
}

fn running_status() -> DaemonStatus {
    DaemonStatus {
        state: "running".into(),
        word: "Hutch is running".into(),
        detail: "The engine answered its initialize handshake in 28 ms.".into(),
        intended: "running".into(),
        pid: Some(4242),
        failure: None,
        log_path: "/tmp/hutch/engine.log".into(),
        restart_count: 1,
    }
}

fn feed_app_with_instructions() -> (App, std::sync::mpsc::Receiver<WorkerCommand>) {
    let (mut app, rx) = wired(feed_app());
    app.open_feed();
    assert!(
        drain(&rx)
            .iter()
            .any(|c| matches!(c, WorkerCommand::RefreshFeedInstructions))
    );
    app.update(AppEvent::FeedInstructions(Ok(instructions_view())));
    app.update(AppEvent::Brief(Ok(brief_value())));
    (app, rx)
}

fn saved_view() -> FeedInstructionsView {
    let mut updated = instructions_view();
    updated.content = "Design jobs near me and coffee".into();
    updated.versions.insert(
        0,
        serde_json::from_value(json!({
            "id": "v-3", "label": "Saved", "saved_at": "2026-12-23T02:00:00Z"
        }))
        .expect("version"),
    );
    updated
}

#[test]
fn feed_instructions_edit_and_save_use_the_daemon() {
    let (mut app, rx) = feed_app_with_instructions();
    let loaded = text(&ui::render(&app, 120, 40));
    assert!(loaded.contains("WHAT HUTCH LOOKS FOR"), "{loaded}");
    assert!(loaded.contains("instructions · Design"), "{loaded}");
    assert!(loaded.contains("jobs near me"), "{loaded}");
    press(&mut app, KeyCode::Char('e'));
    let editor = text(&ui::render(&app, 120, 40));
    assert!(editor.contains("Feed instructions"), "{editor}");
    assert!(editor.contains("EARLIER VERSIONS"), "{editor}");
    assert!(editor.contains("Starter"), "{editor}");
    type_text(&mut app, " and coffee");
    let dirty = text(&ui::render(&app, 120, 40));
    assert!(dirty.contains("Design jobs near me and coffee"), "{dirty}");
    press_mod(&mut app, KeyCode::Char('s'), KeyModifiers::CONTROL);
    let saved = drain(&rx);
    let content = saved
        .iter()
        .find_map(|c| match c {
            WorkerCommand::SaveFeedInstructions { content, label } => {
                Some((content.clone(), label.clone()))
            }
            _ => None,
        })
        .expect("save command");
    assert_eq!(content.0, "Design jobs near me and coffee");
    assert_eq!(content.1, None);
    assert!(matches!(app.overlay, Overlay::FeedEditor { .. }));
    app.update(AppEvent::FeedInstructionsSaved(Err(Problem::new(
        400,
        "invalid_instructions",
        "instructions are too long",
    ))));
    assert!(matches!(
        &app.overlay,
        Overlay::FeedEditor { error: Some(error), .. } if error.contains("too long")
    ));
    app.update(AppEvent::FeedInstructionsSaved(Ok(saved_view())));
    assert_eq!(app.overlay, Overlay::None);
    assert!(
        app.notice
            .as_deref()
            .unwrap_or("")
            .contains("feed instructions saved")
    );
}

#[test]
fn feed_instructions_label_versions_and_restore_use_the_daemon() {
    let (mut app, rx) = feed_app_with_instructions();
    app.update(AppEvent::FeedInstructionsSaved(Ok(saved_view())));
    press(&mut app, KeyCode::Char('e'));
    press(&mut app, KeyCode::Tab);
    type_text(&mut app, "weekly");
    let label_frame = text(&ui::render(&app, 120, 40));
    assert!(label_frame.contains("weekly"), "{label_frame}");
    press(&mut app, KeyCode::Tab);
    let versions_frame = text(&ui::render(&app, 120, 40));
    assert!(
        versions_frame.contains("editing earlier versions"),
        "{versions_frame}"
    );
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    let restored = drain(&rx);
    assert!(
        restored.iter().any(
            |c| matches!(c, WorkerCommand::RestoreFeedInstructions { version_id } if version_id == "v-1")
        ),
        "{restored:?}"
    );
    app.update(AppEvent::FeedInstructionsRestored(Err(Problem::new(
        404,
        "version_not_found",
        "missing version",
    ))));
    assert!(matches!(
        &app.overlay,
        Overlay::FeedEditor { error: Some(error), .. } if error.contains("missing version")
    ));
    app.update(AppEvent::FeedInstructionsRestored(Ok(instructions_view())));
    assert_eq!(app.overlay, Overlay::None);
    assert!(
        app.notice
            .as_deref()
            .unwrap_or("")
            .contains("restored as a new version")
    );
}

fn provider_key_app() -> (App, std::sync::mpsc::Receiver<WorkerCommand>) {
    let (mut app, rx) = wired(t5_app("provider-key"));
    write_provider_fixture(&app.app_data);
    app.providers = Some(provider_keys_fixture());
    app.open_providers();
    let _ = drain(&rx);
    (app, rx)
}

#[test]
fn provider_key_overlay_masks_the_key_and_sends_it_to_the_daemon() {
    let (mut app, rx) = provider_key_app();
    press(&mut app, KeyCode::Char('n'));
    assert!(matches!(
        &app.overlay,
        Overlay::ProviderKey { provider, input, .. } if provider == "openrouter" && input.is_empty()
    ));
    let secret = "sk-or-v1-test-secret";
    type_text(&mut app, secret);
    let frame = text(&ui::render(&app, 120, 40));
    assert!(frame.contains("Add or replace provider key"), "{frame}");
    assert!(!frame.contains(secret), "secret shown on screen:\n{frame}");
    assert!(frame.contains('\u{2022}'), "{frame}");
    press(&mut app, KeyCode::Tab);
    assert!(matches!(
        &app.overlay,
        Overlay::ProviderKey { provider, .. } if provider == "anthropic"
    ));
    press(&mut app, KeyCode::Enter);
    let sent = drain(&rx);
    assert!(
        sent.iter().any(|c| matches!(
            c,
            WorkerCommand::ConnectProviderKey { provider, key }
                if provider == "anthropic" && key == secret
        )),
        "{sent:?}"
    );
    let connecting = text(&ui::render(&app, 120, 40));
    assert!(
        connecting.contains("connecting and testing"),
        "{connecting}"
    );
    app.update(AppEvent::ProviderConnected(Ok(ConnectResult {
        connected: true,
        running: true,
        provider: "anthropic".into(),
        model: Some("claude-sonnet".into()),
        kind: None,
        local: false,
        models: Vec::new(),
    })));
    assert_eq!(app.overlay, Overlay::None);
    assert!(
        app.notice
            .as_deref()
            .unwrap_or("")
            .contains("connected: anthropic / claude-sonnet")
    );
}

#[test]
fn provider_key_overlay_keeps_errors_until_dismissed() {
    let (mut app, rx) = provider_key_app();
    press(&mut app, KeyCode::Char('n'));
    type_text(&mut app, "bad-key");
    press(&mut app, KeyCode::Enter);
    let _ = drain(&rx);
    app.update(AppEvent::ProviderConnected(Err(Problem::new(
        400,
        "invalid_key",
        "the provider refused the key",
    ))));
    assert!(matches!(
        &app.overlay,
        Overlay::ProviderKey { error: Some(error), .. } if error.contains("refused the key")
    ));
    let frame = text(&ui::render(&app, 120, 40));
    assert!(frame.contains("refused the key"), "{frame}");
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.overlay, Overlay::None);
}

#[test]
fn search_includes_files_and_opens_the_deliverable() {
    let (mut app, _rx) = wired(keyboard_app());
    write_drafts_fixture(&app.app_data);
    app.open_search();
    app.work.search_query = "Overnight".into();
    app.refresh_search();
    let result = &app.work.search_result;
    assert!(
        result
            .groups
            .iter()
            .any(|group| group.kind.label() == "FILES" && group.hits.len() == 1),
        "{:?}",
        result.groups
    );
    let frame = text(&ui::render(&app, 120, 40));
    assert!(frame.contains("FILES (1)"), "{frame}");
    assert!(frame.contains("Overnight review.md"), "{frame}");
    app.activate_search();
    assert_eq!(app.screen, Screen::Files);
    assert!(matches!(app.overlay, Overlay::Deliverable { index: 0, .. }));
}

#[test]
fn private_model_picker_fetches_provider_choice_and_shows_cloud_warning() {
    let (mut app, rx) = wired(keyboard_app());
    app.open_private_chat();
    let opened = drain(&rx);
    assert!(opened.iter().any(|c| matches!(
        c,
        WorkerCommand::FetchPrivateModel {
            provider: None,
            model: None,
            ..
        }
    )));
    press_mod(&mut app, KeyCode::Char('m'), KeyModifiers::CONTROL);
    assert!(matches!(app.overlay, Overlay::PrivateModelPicker { .. }));
    let picker = text(&ui::render(&app, 120, 40));
    assert!(picker.contains("Private model"), "{picker}");
    assert!(picker.contains("Nothing is saved"), "{picker}");
    type_text(&mut app, "haiku");
    let filtered = text(&ui::render(&app, 120, 40));
    assert!(filtered.contains("claude-haiku-4.5"), "{filtered}");
    assert!(!filtered.contains("llama3.2:3b"), "{filtered}");
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.overlay, Overlay::None);
    let fetched = drain(&rx);
    assert!(
        fetched.iter().any(|c| matches!(
            c,
            WorkerCommand::FetchPrivateModel {
                provider: Some(provider),
                model: Some(model),
                ..
            } if provider == "openrouter" && model == "claude-haiku-4.5"
        )),
        "{fetched:?}"
    );
    app.update(AppEvent::PrivateModel(Ok(cloud_model())));
    let frame = text(&ui::render(&app, 120, 40));
    assert!(frame.contains("ctrl+m chooses"), "{frame}");
    assert!(frame.contains("not private from Proof Cloud"), "{frame}");
}

fn open_engine_overlay(app: &mut App) {
    press_mod(
        app,
        KeyCode::Char('E'),
        KeyModifiers::CONTROL | KeyModifiers::SHIFT,
    );
    assert!(matches!(app.overlay, Overlay::Engine { selected: 0 }));
}

#[test]
fn engine_overlay_shows_diagnostics_for_a_crashed_engine() {
    let (mut app, _rx) = wired(keyboard_app());
    open_engine_overlay(&mut app);
    let mut failed = running_status();
    failed.state = "crashed".into();
    failed.word = "Engine crashed".into();
    failed.pid = None;
    failed.failure = Some(DaemonFailure {
        kind: "unexpected_exit".into(),
        message: "engine exited with code 1".into(),
        log_tail: vec!["tail-one".into(), "tail-two".into()],
        at: "2026-12-23T03:00:00Z".into(),
    });
    app.status = Some(failed);
    let frame = text(&ui::render(&app, 120, 40));
    for needle in [
        "Engine · start, stop, restart and diagnostics",
        "DIAGNOSTICS · GET /v1/daemon/status",
        "state: crashed · Engine crashed",
        "pid not recorded · restarts 1 · log /tmp/hutch/engine.log",
        "failure unexpected_exit · engine exited with code 1",
        "tail-two",
    ] {
        assert!(frame.contains(needle), "missing {needle:?}\n{frame}");
    }
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.overlay, Overlay::None);
}

#[test]
fn engine_overlay_starts_stops_restarts_and_refreshes() {
    let (mut app, rx) = wired(keyboard_app());
    app.status = Some(running_status());
    open_engine_overlay(&mut app);
    app.status.as_mut().expect("status").state = "stopped".into();
    press(&mut app, KeyCode::Enter);
    assert!(
        drain(&rx)
            .iter()
            .any(|c| matches!(c, WorkerCommand::StartDaemon))
    );
    app.status = Some(running_status());
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    assert!(
        drain(&rx)
            .iter()
            .any(|c| matches!(c, WorkerCommand::StopDaemon))
    );
    app.update(AppEvent::DaemonStopped(Ok(DaemonStatus {
        state: "stopped".into(),
        word: "Engine stopped".into(),
        ..Default::default()
    })));
    assert!(
        app.notice
            .as_deref()
            .unwrap_or("")
            .contains("Engine stopped")
    );
    app.status = Some(running_status());
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    assert!(
        drain(&rx)
            .iter()
            .any(|c| matches!(c, WorkerCommand::RestartDaemon))
    );
    press(&mut app, KeyCode::Char('r'));
    assert!(
        drain(&rx)
            .iter()
            .any(|c| matches!(c, WorkerCommand::RefreshStatus))
    );
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.overlay, Overlay::None);
    let _ = Screen::Start;
}
