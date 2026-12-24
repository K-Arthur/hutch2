use std::collections::BTreeMap;

use hutch_tui::app::{App, Focus, Screen};
use hutch_tui::cell::CellBuffer;
use hutch_tui::model::{BotModel, Caps, CapsView, Cost, DaemonStatus, RunSummary, SpendSummary};
use hutch_tui::ui;
use serde_json::json;

fn running_status() -> DaemonStatus {
    DaemonStatus {
        state: "running".into(),
        word: "Hutch is running".into(),
        detail: "The engine answered its initialize handshake in 28 ms.".into(),
        intended: "running".into(),
        pid: Some(1234),
        failure: None,
        log_path: "/tmp/hutch-tui-test-engine.log".into(),
        restart_count: 0,
    }
}

fn bot(configured: bool) -> hutch_tui::model::BotView {
    hutch_tui::model::BotView {
        id: "default".into(),
        configured,
        name: "Hutch".into(),
        workspace: Some("~/notes-archive".into()),
        model: Some(BotModel {
            provider: Some("openrouter".into()),
            model: Some("deepseek-v4-flash".into()),
            zdr: false,
            persistent: false,
        }),
        ..Default::default()
    }
}

fn spend() -> SpendSummary {
    SpendSummary {
        today_usd: Some(0.31),
        today_unknown: false,
        day_cap_usd: Some(2.0),
        cost_records: 2,
        unpriced_records: 0,
    }
}

fn caps() -> CapsView {
    let mut per_action_head: BTreeMap<String, f64> = BTreeMap::new();
    per_action_head.insert("read".into(), 0.5);
    CapsView {
        available: true,
        unavailable_reason: None,
        caps: Caps {
            per_run_usd: None,
            per_day_usd: Some(2.0),
            per_action_class_usd: per_action_head,
        },
    }
}

fn base_app() -> App {
    let mut app = App::new(true);
    app.channel_connected = true;
    app.status = Some(running_status());
    app.main_bot = Some(bot(true));
    app.bots = vec![bot(true)];
    app.spend = Some(spend());
    app.caps = Some(caps());
    app.focus = Focus::Composer;
    app
}

fn chat_app() -> App {
    let mut app = base_app();
    app.screen = Screen::Chat;
    app.chat_prompt = "Summarize my November receipts".into();
    app.current_run = Some(RunSummary {
        id: "run-1765700000000-12".into(),
        bot_id: "default".into(),
        state: "running".into(),
        terminal: false,
        prompt: "Summarize my November receipts".into(),
        model: Some("deepseek-v4-flash".into()),
        provider: Some("openrouter".into()),
        created_at: "2026-12-15T12:00:00.000Z".into(),
        event_cursor: 4,
        cost: Cost {
            known: true,
            amount_usd: Some(0.0042),
            basis: Some("hutch_computed".into()),
        },
        ..RunSummary::default()
    });
    app.records = vec![
        json!({
            "type": "tool.proposed",
            "run_seq": 1,
            "occurred_at": "2026-12-15T12:00:02.000Z",
            "payload": {
                "tool_call_id": "t1",
                "tool_name": "file.read",
                "raw_input": {"path": "receipts-nov.pdf"}
            }
        }),
        json!({
            "type": "tool.executed",
            "run_seq": 2,
            "occurred_at": "2026-12-15T12:00:03.000Z",
            "payload": {
                "tool_call_id": "t1",
                "tool_name": "file.read",
                "result": {"output": "3 duplicates found"},
                "receipt": {
                    "tool_call_id": "t1",
                    "kind": "execution",
                    "outcome": "executed",
                    "output": "3 duplicates found"
                }
            }
        }),
        json!({
            "record_kind": "unmapped",
            "run_seq": 3,
            "occurred_at": "2026-12-15T12:00:04.000Z",
            "raw": {"params": {"update": {
                "sessionUpdate": "agent_message_chunk",
                "content": {"text": "Found three duplicates in your November"}
            }}}
        }),
    ];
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
fn chat_frame_120x40_renders_designed_content() {
    let app = chat_app();
    let buffer = ui::render(&app, 120, 40);
    assert_eq!((buffer.width, buffer.height), (120, 40));
    let out = text(&buffer);
    assert_contains(
        &out,
        &[
            "Summarize my November receipts",
            "file.read",
            "done",
            "3 duplicates found",
            "Found three duplicates in your November",
            "working",
            "run $0.0042",
            "today $0.31 / $2.00",
            "THIS CHAT",
            "deepseek-v4-flash",
            "openrouter",
            "enter",
            "send",
            "esc",
            "stop",
        ],
    );
}

#[test]
fn chat_frame_80x24_compact_holds_the_same_chat_without_clipping() {
    let app = chat_app();
    let buffer = ui::render(&app, 80, 24);
    assert_eq!((buffer.width, buffer.height), (80, 24));
    let out = text(&buffer);
    assert_contains(
        &out,
        &[
            "Summarize my November receipts",
            "file.read",
            "done",
            "3 duplicates found",
            "Found three duplicates in your November",
            "working",
            "run $0.0042",
            "enter",
            "send",
            "esc",
            "stop",
            "sidebar",
        ],
    );
    assert!(
        !out.contains("THIS CHAT"),
        "sidebar should be hidden in compact"
    );
    for line in buffer.lines() {
        assert_eq!(line.chars().count(), 80);
    }
}

#[test]
fn start_frame_120x40_and_80x24_render_status_and_hints() {
    let mut app = base_app();
    app.screen = Screen::Start;
    let full = text(&ui::render(&app, 120, 40));
    assert_contains(
        &full,
        &[
            "your assistant, on your machine",
            "daemon connected",
            "workspace ~/notes-archive",
            "model deepseek-v4-flash",
            "provider openrouter",
            "today $0.31 of $2.00",
            "Ask Hutch",
            "ctrl+k",
            "commands",
            "ctrl+p",
            "switch chat",
            "ctrl+shift+t",
            "theme",
            "ctrl+/",
            "help",
        ],
    );
    let compact = text(&ui::render(&app, 80, 24));
    assert_contains(
        &compact,
        &[
            "your assistant, on your machine",
            "daemon connected",
            "workspace ~/notes-archive",
            "deepseek-v4-flash",
            "today $0.31 of $2.00",
            "Ask Hutch",
            "ctrl+k",
            "ctrl+p",
            "ctrl+shift+t",
            "ctrl+/",
        ],
    );
}

#[test]
fn stopped_daemon_shows_its_own_words_and_start_action() {
    let mut app = base_app();
    app.status = Some(DaemonStatus {
        state: "stopped".into(),
        word: "Engine stopped".into(),
        intended: "stopped".into(),
        ..DaemonStatus::default()
    });
    app.focus = Focus::StartAction;
    app.screen = Screen::Start;
    let out = text(&ui::render(&app, 120, 40));
    assert_contains(&out, &["Engine stopped", "start engine", "enter"]);
    assert!(!out.contains("daemon stopped"));
}

#[test]
fn first_run_steps_are_honest_about_channel_support() {
    let mut app = base_app();
    app.screen = Screen::FirstRun;
    app.main_bot = Some(hutch_tui::model::BotView {
        id: "default".into(),
        configured: false,
        name: "Hutch".into(),
        workspace: None,
        model: None,
        ..Default::default()
    });
    app.bots = vec![app.main_bot.clone().expect("bot")];
    let full = text(&ui::render(&app, 120, 40));
    assert_contains(
        &full,
        &[
            "FIRST RUN \u{00b7} CONNECT HUTCH",
            "Daemon found on this machine (127.0.0.1)",
            "Connect a model",
            "a  paste a provider key",
            "b  sign in with OpenCode Go or Command Code plan key",
            "c  use a local model",
            "Choose the workspace folder",
            "press w to type a folder path",
            "Name your main assistant",
            "waiting: connect a model and choose a workspace first",
            "back",
            "keys stay in the keychain; a hosted model gets one test call",
        ],
    );
    assert!(!full.contains("not available through this channel"));
    assert!(!full.contains("blocked: the main bot is implicit"));
    assert!(!full.contains("nothing here leaves the machine"));
    let compact = text(&ui::render(&app, 80, 24));
    assert_contains(
        &compact,
        &[
            "FIRST RUN",
            "Daemon found on this machine",
            "Connect a model",
            "paste a provider key",
            "OpenCode Go or Command Code",
            "Choose the workspace folder",
            "waiting: connect a model",
            "keys stay in the keychain",
            "esc",
        ],
    );
    assert!(!compact.contains("save name"));
    assert!(!compact.contains("blocked: the main bot"));
}

#[test]
fn configured_main_bot_allows_the_name_field_without_claiming_a_connection() {
    let mut app = base_app();
    app.screen = Screen::FirstRun;
    app.rename_input = "Miles".into();
    let out = text(&ui::render(&app, 120, 40));
    assert_contains(
        &out,
        &[
            "not verified here",
            "configured: openrouter / deepseek-v4-flash",
            "Miles",
            "save name",
            "enter",
        ],
    );
}

#[test]
fn below_80x24_shows_the_minimum_size_notice_instead_of_a_clipped_screen() {
    let app = chat_app();
    let small = text(&ui::render(&app, 79, 23));
    assert!(small.contains("Hutch needs at least 80 by 24 cells (now 79 by 23)"));
    assert!(!small.contains("file.read"));
    let edge = text(&ui::render(&app, 80, 24));
    assert!(!edge.contains("Hutch needs at least 80 by 24 cells"));
    assert!(edge.contains("file.read"));
}
