use hutch_tui::app::{App, Focus, Screen, SetupMode};
use hutch_tui::cell::CellBuffer;
use hutch_tui::model::{BotView, DaemonStatus, SetupProvider, SetupView, SetupWorkspace};
use hutch_tui::ui;

fn app() -> App {
    let mut app = App::new(true);
    app.channel_connected = true;
    app.status = Some(DaemonStatus {
        state: "running".into(),
        word: "Hutch is running".into(),
        intended: "running".into(),
        ..Default::default()
    });
    app.focus = Focus::Composer;
    app.screen = Screen::FirstRun;
    let main_bot = BotView {
        id: "default".into(),
        configured: false,
        name: "Hutch".into(),
        ..Default::default()
    };
    app.main_bot = Some(main_bot.clone());
    app.setup = Some(SetupView {
        setup_complete: false,
        provider: SetupProvider {
            connected: true,
            provider: Some("openrouter".into()),
            model: Some("deepseek-v4-flash".into()),
            ..Default::default()
        },
        workspace: SetupWorkspace {
            path: Some("/home/me/notes".into()),
            exists: true,
        },
        default_workspace: SetupWorkspace {
            path: Some("/home/me/Hutch".into()),
            exists: false,
        },
        bot: Some(main_bot),
    });
    app
}

fn text(buffer: &CellBuffer) -> String {
    buffer.lines().join("\n")
}

fn assert_contains(out: &str, labels: &[&str]) {
    for label in labels {
        assert!(out.contains(label), "missing text {label:?}\n{out}");
    }
}

#[test]
fn setup_ready_state_offers_the_name_field_and_masks_the_key() {
    let mut app = app();
    app.rename_input = "Miles".into();
    let out = text(&ui::render(&app, 120, 40));
    assert_contains(
        &out,
        &[
            "connected: openrouter / deepseek-v4-flash",
            "workspace: /home/me/notes",
            "type a name below and press enter to create",
            "Miles",
            "create assistant",
        ],
    );
    assert!(!out.contains("waiting:"));

    app.rename_input.clear();
    if let Some(setup) = &mut app.setup {
        setup.provider.connected = false;
    }
    app.setup_mode = SetupMode::ProviderKey;
    app.setup_input = "sk-secret-123".into();
    let out = text(&ui::render(&app, 120, 40));
    assert!(!out.contains("sk-secret-123"));
    assert_contains(
        &out,
        &[
            "provider: OpenRouter (openrouter)",
            "enter connects",
            "\u{2022}\u{2022}",
        ],
    );
}
