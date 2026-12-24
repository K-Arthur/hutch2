mod support;

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use hutch_tui::app::{Overlay, Screen};
use hutch_tui::events::{AppEvent, InputEvent, WorkerCommand};
use hutch_tui::model::Problem;
use hutch_tui::ui;
use serde_json::json;
use support::t3::*;

fn snapshot(state: &str, mode: &str) -> serde_json::Value {
    json!({
        "session_id": "voice-1",
        "state": state,
        "detail": "listening",
        "epoch": 1,
        "session_mode": mode,
        "muted": false,
        "partial": null,
        "error": null,
        "run_id": null,
    })
}

fn sent(
    rx: &std::sync::mpsc::Receiver<WorkerCommand>,
    predicate: impl Fn(&WorkerCommand) -> bool,
) -> bool {
    drain(rx).iter().any(predicate)
}

fn voice_event(app: &mut hutch_tui::app::App, name: &str, data: serde_json::Value) {
    app.update(AppEvent::VoiceEvent {
        name: name.into(),
        data,
    });
}

fn live_voice() -> (
    hutch_tui::app::App,
    std::sync::mpsc::Receiver<WorkerCommand>,
) {
    let (mut app, rx) = wired(keyboard_app());
    app.screen = Screen::Start;
    press_mod(&mut app, KeyCode::Char('v'), KeyModifiers::ALT);
    app.update(AppEvent::VoiceStarted(Ok(snapshot(
        "listening",
        "hands_free",
    ))));
    (app, rx)
}

#[test]
fn voice_keys_start_and_mute_a_live_session() {
    let (mut app, rx) = live_voice();
    assert_eq!(app.screen, Screen::Chat);
    assert!(app.work.voice.visible());
    assert!(sent(
        &rx,
        |command| matches!(command, WorkerCommand::VoiceStart { session_mode } if session_mode == "hands_free")
    ));
    let live = support::text(&ui::render(&app, 120, 40));
    assert!(
        live.contains("Listening") && live.contains("hands-free") && live.contains("voice"),
        "{live}"
    );
    press_mod(&mut app, KeyCode::Char('m'), KeyModifiers::ALT);
    assert!(sent(&rx, |command| matches!(
        command,
        WorkerCommand::VoiceMute { muted: true }
    )));
    voice_event(
        &mut app,
        "voice.state",
        json!({"state":"listening","muted":true,"session_mode":"hands_free"}),
    );
    let muted = support::text(&ui::render(&app, 80, 24));
    assert!(muted.contains("Muted"), "{muted}");
    for line in ui::render(&app, 80, 24).lines() {
        assert_eq!(line.chars().count(), 80);
    }
}

#[test]
fn voice_keys_interrupt_partials_and_stop_the_session() {
    let (mut app, rx) = live_voice();
    drain(&rx);
    press_mod(&mut app, KeyCode::Char('i'), KeyModifiers::ALT);
    assert!(sent(&rx, |command| matches!(
        command,
        WorkerCommand::VoiceInterrupt
    )));
    voice_event(
        &mut app,
        "voice.partial",
        json!({"state":"listening","muted":false,"partial":"move my three o'clock"}),
    );
    let partial = support::text(&ui::render(&app, 120, 40));
    assert!(partial.contains("move my three o'clock"), "{partial}");
    press_mod(&mut app, KeyCode::Char('v'), KeyModifiers::ALT);
    assert!(sent(&rx, |command| matches!(
        command,
        WorkerCommand::VoiceStop
    )));
    app.update(AppEvent::VoiceStopped(Ok(json!({"stopped": true}))));
    assert!(!app.work.voice.visible());
    let idle = support::text(&ui::render(&app, 120, 40));
    assert!(!idle.contains("Listening"), "{idle}");
}

#[test]
fn help_overlay_lists_the_voice_keys() {
    let mut app = keyboard_app();
    app.open_chat("main");
    app.overlay = Overlay::Help;
    let help = support::text(&ui::render(&app, 120, 40));
    for key in [
        "Voice mode",
        "alt+v",
        "ctrl+space",
        "alt+m",
        "alt+i",
        "/voice",
        "press again to send",
    ] {
        assert!(help.contains(key), "missing {key:?}\n{help}");
    }
}

#[test]
fn push_to_talk_hold_and_release_use_talk_route_commands() {
    let app = keyboard_app();
    let (mut app, rx) = wired(app);
    app.open_chat("main");
    press_mod(&mut app, KeyCode::Char(' '), KeyModifiers::CONTROL);
    let commands = drain(&rx);
    assert!(
        commands
            .iter()
            .any(|command| matches!(command, WorkerCommand::VoicePushToTalk { held: true }))
    );
    assert!(app.work.voice.ptt_held);
    assert_eq!(app.work.voice.session_mode, "push_to_talk");
    app.update(AppEvent::VoiceStarted(Ok(snapshot(
        "listening",
        "push_to_talk",
    ))));
    let frame = support::text(&ui::render(&app, 120, 40));
    assert!(frame.contains("push-to-talk"), "{frame}");
    assert!(frame.contains("talking"), "{frame}");

    let release = KeyEvent::new_with_kind(
        KeyCode::Char(' '),
        KeyModifiers::CONTROL,
        KeyEventKind::Release,
    );
    app.handle_input(InputEvent::Key(release));
    assert!(!app.work.voice.ptt_held);
    assert!(
        drain(&rx)
            .iter()
            .any(|command| matches!(command, WorkerCommand::VoicePushToTalk { held: false }))
    );
}

#[test]
fn voice_errors_render_in_the_compact_bar_and_dismiss_with_esc() {
    let app = keyboard_app();
    let (mut app, _rx) = wired(app);
    app.work.voice.begin("hands_free");
    app.update(AppEvent::VoiceStarted(Err(Problem::new(
        503,
        "voice_model_missing",
        "no installed asr voice model; install one explicitly first",
    ))));
    assert_eq!(app.screen, Screen::Chat);
    assert!(app.work.voice.visible());
    let buffer = ui::render(&app, 80, 24);
    let frame = support::text(&buffer);
    assert!(frame.contains("Voice error"), "{frame}");
    assert!(frame.contains("voice_model_missing"), "{frame}");
    assert!(frame.contains("esc dismiss"), "{frame}");
    for line in buffer.lines() {
        assert_eq!(line.chars().count(), 80);
    }
    press(&mut app, KeyCode::Esc);
    assert!(!app.work.voice.visible());
    let dismissed = support::text(&ui::render(&app, 80, 24));
    assert!(!dismissed.contains("Voice error"), "{dismissed}");
}

#[test]
fn inactive_voice_leaves_chat_rendering_unchanged() {
    let mut app = keyboard_app();
    app.open_chat("main");
    let before = support::text(&ui::render(&app, 80, 24));
    assert!(!before.contains("Listening"));
    assert_eq!(hutch_tui::ui::voice::height(&app), 0);
}

#[test]
fn older_chord_forms_still_work_as_aliases() {
    let (mut app, rx) = wired(keyboard_app());
    app.open_chat("main");
    press_mod(
        &mut app,
        KeyCode::Char('v'),
        KeyModifiers::CONTROL | KeyModifiers::SHIFT,
    );
    assert!(sent(&rx, |command| matches!(
        command,
        WorkerCommand::VoiceStart { .. }
    )));
    app.update(AppEvent::VoiceStarted(Ok(snapshot(
        "listening",
        "hands_free",
    ))));
    press_mod(
        &mut app,
        KeyCode::Char('m'),
        KeyModifiers::CONTROL | KeyModifiers::ALT,
    );
    assert!(sent(&rx, |command| matches!(
        command,
        WorkerCommand::VoiceMute { muted: true }
    )));
}

#[test]
fn slash_voice_commands_reach_terminals_that_swallow_alt() {
    let (mut app, rx) = wired(keyboard_app());
    app.open_chat("main");
    app.execute_slash_command("/voice");
    assert!(sent(&rx, |command| matches!(
        command,
        WorkerCommand::VoiceStart { session_mode } if session_mode == "hands_free"
    )));
    app.update(AppEvent::VoiceStarted(Ok(snapshot(
        "listening",
        "hands_free",
    ))));
    app.execute_slash_command("/voice mute");
    assert!(sent(&rx, |command| matches!(
        command,
        WorkerCommand::VoiceMute { muted: true }
    )));
    app.execute_slash_command("/voice interrupt");
    assert!(sent(&rx, |command| matches!(
        command,
        WorkerCommand::VoiceInterrupt
    )));
    app.execute_slash_command("/voice talk");
    assert!(sent(&rx, |command| matches!(
        command,
        WorkerCommand::VoicePushToTalk { held: true }
    )));
    app.execute_slash_command("/voice nonsense");
    assert!(
        app.notice
            .as_deref()
            .is_some_and(|notice| notice.contains("unknown voice command")),
        "{:?}",
        app.notice
    );
}

#[test]
fn muting_while_hutch_speaks_keeps_showing_speaking() {
    let (mut app, _rx) = live_voice();
    voice_event(
        &mut app,
        "voice.state",
        json!({"state":"speaking","muted":true,"session_mode":"hands_free"}),
    );
    let frame = support::text(&ui::render(&app, 80, 24));
    assert!(frame.contains("Speaking"), "{frame}");
    assert!(frame.contains("mic muted"), "{frame}");
    assert!(!frame.contains("Muted"), "{frame}");
}

#[test]
fn missing_model_guidance_fits_the_80_column_bar() {
    let (mut app, _rx) = wired(keyboard_app());
    app.work.voice.begin("hands_free");
    app.update(AppEvent::VoiceStarted(Err(Problem::new(
        409,
        "voice_model_missing",
        "no installed asr voice model; install one explicitly first",
    ))));
    let frame = support::text(&ui::render(&app, 80, 24));
    assert!(frame.contains("Settings > Voice"), "{frame}");
    assert!(frame.contains("voice_model_missing"), "{frame}");
}
