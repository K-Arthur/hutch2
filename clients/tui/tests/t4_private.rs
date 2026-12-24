mod support;

use crossterm::event::{KeyCode, KeyModifiers};
use hutch_tui::app::{Focus, Screen};
use hutch_tui::events::{AppEvent, WorkerCommand};
use hutch_tui::ui;
use hutch_tui::work::private::{PRIVATE_FRAME_LABEL, PrivateModelView};
use support::t3::*;
use support::t4::*;
use support::*;

#[test]
fn private_screen_blocks_send_until_model_state_is_shown() {
    let mut app = t3_app();
    app.screen = Screen::Chat;
    app.active_chat_id = "main".into();
    let (mut app, rx) = wired(app);
    press_mod(
        &mut app,
        KeyCode::Char('p'),
        KeyModifiers::CONTROL | KeyModifiers::SHIFT,
    );
    assert_eq!(app.screen, Screen::PrivateChat);
    let commands = drain(&rx);
    assert!(commands.iter().any(|command| matches!(
        command,
        WorkerCommand::FetchPrivateModel { bot_id, .. } if bot_id == "default"
    )));
    let loading = text(&ui::render(&app, 120, 40));
    assert!(loading.contains(PRIVATE_FRAME_LABEL), "{loading}");
    assert!(
        loading.contains('\u{2504}'),
        "dashed frame missing\n{loading}"
    );
    assert!(
        loading.contains("reading GET /v1/private/model"),
        "{loading}"
    );

    type_text(&mut app, "private question");
    press(&mut app, KeyCode::Enter);
    assert!(
        !drain(&rx)
            .iter()
            .any(|command| matches!(command, WorkerCommand::StartPrivateRun { .. })),
        "nothing may be sent before the model state is shown"
    );
    assert!(
        app.notice
            .as_deref()
            .unwrap_or("")
            .contains("model state is not ready"),
        "{:?}",
        app.notice
    );
    assert!(!app.composer.is_empty(), "prompt kept in the composer");
}

#[test]
fn private_warning_state_shows_daemon_fields_and_no_save_affordances() {
    let app = t3_app();
    let (mut app, rx) = wired(app);
    app.open_private_chat();
    drain(&rx);
    app.update(AppEvent::PrivateModel(Ok(cloud_model())));
    let wide = text(&ui::render(&app, 120, 40));
    for needle in [
        PRIVATE_FRAME_LABEL,
        "proof-model",
        "Proof Cloud",
        "cloud",
        "This private chat sends your messages to Proof Cloud.",
        "nothing typed here is saved",
        "Approval content is dropped when the run ends.",
    ] {
        assert!(wide.contains(needle), "missing {needle:?}\n{wide}");
    }
    assert!(!wide.contains("export"), "{wide}");
    assert!(!wide.contains("Share"), "{wide}");
    let compact_buffer = ui::render(&app, 80, 24);
    let compact = text(&compact_buffer);
    assert!(compact.contains(PRIVATE_FRAME_LABEL), "{compact}");
    assert!(compact.contains("Proof Cloud sees the"), "{compact}");
    assert!(compact.contains("conversation."), "{compact}");
    assert!(compact.contains("nothing typed here is saved"), "{compact}");
    for line in compact_buffer.lines() {
        assert_eq!(line.chars().count(), 80);
    }

    type_text(&mut app, "private question");
    press(&mut app, KeyCode::Enter);
    let start = drain(&rx)
        .into_iter()
        .find_map(|command| match command {
            WorkerCommand::StartPrivateRun {
                prompt,
                bot_id,
                provider,
                model,
            } => Some((prompt, bot_id, provider, model)),
            _ => None,
        })
        .expect("StartPrivateRun");
    assert_eq!(
        start,
        (
            "private question".to_string(),
            "default".to_string(),
            "proofcloud".to_string(),
            "proof-model".to_string()
        )
    );
}

#[test]
fn private_local_model_state_has_no_cloud_warning() {
    let mut app = t3_app();
    app.open_private_chat();
    let local = PrivateModelView {
        model: "llama3.2:3b".into(),
        provider: "ollama".into(),
        provider_name: "Ollama".into(),
        provider_kind: "ollama".into(),
        local: true,
        fully_private: true,
        warning: None,
        local_option: "A model on this computer is the only fully private option.".into(),
    };
    app.update(AppEvent::PrivateModel(Ok(local)));
    let frame = text(&ui::render(&app, 120, 40));
    assert!(
        frame.contains("local · fully private") || frame.contains("Ollama"),
        "{frame}"
    );
    assert!(frame.contains("only fully private option"), "{frame}");
    assert!(!frame.contains("not private from"), "{frame}");
}

#[test]
fn palette_and_ctrl_shift_p_and_sidebar_row_reach_private_chat() {
    let mut app = t3_app();
    app.screen = Screen::Chat;
    let (mut app, rx) = wired(app);
    let frame = text(&ui::render(&app, 120, 40));
    assert!(frame.contains("Private chat"), "{frame}");
    assert!(frame.contains("ctrl+shift+p"), "{frame}");
    press_mod(&mut app, KeyCode::Char('k'), KeyModifiers::CONTROL);
    type_text(&mut app, "private chat");
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.screen, Screen::PrivateChat);
    assert!(
        drain(&rx)
            .iter()
            .any(|command| matches!(command, WorkerCommand::FetchPrivateModel { .. }))
    );
    press(&mut app, KeyCode::Esc);
    assert_ne!(app.screen, Screen::PrivateChat);

    app.screen = Screen::Chat;
    press_mod(
        &mut app,
        KeyCode::Char('p'),
        KeyModifiers::CONTROL | KeyModifiers::SHIFT,
    );
    assert_eq!(app.screen, Screen::PrivateChat);
    drain(&rx);
    press_mod(&mut app, KeyCode::Char('w'), KeyModifiers::CONTROL);
    assert_ne!(app.screen, Screen::PrivateChat);
}

#[test]
fn closing_an_active_private_run_requests_cancel() {
    let app = t3_app();
    let (mut app, rx) = wired(app);
    app.open_private_chat();
    app.update(AppEvent::PrivateModel(Ok(cloud_model())));
    type_text(&mut app, "running private");
    press(&mut app, KeyCode::Enter);
    let run = private_run_summary("private-200-1", "running", false, "running private");
    app.update(AppEvent::PrivateRunCreated(Ok(run)));
    drain(&rx);
    press_mod(&mut app, KeyCode::Char('w'), KeyModifiers::CONTROL);
    assert!(drain(&rx).iter().any(|command| matches!(
        command,
        WorkerCommand::CancelRun { run_id } if run_id == "private-200-1"
    )));
    assert_eq!(app.focus, Focus::Composer);
}
