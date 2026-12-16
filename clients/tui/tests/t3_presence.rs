mod support;

use hutch_tui::app::{App, Screen};
use hutch_tui::ui;
use hutch_tui::work::presence::Presence;
use support::t3::*;
use support::*;

const EXPECTED: [(&str, &str); 5] = [
    ("Idle", "idle"),
    ("Working", "working"),
    ("Waiting", "waiting on you"),
    ("Done", "done"),
    ("Failed", "failed"),
];

fn presence_app() -> App {
    let mut app = t3_app();
    app.bots = vec![
        bot_view("idle-bot", "Idle", "ghost bell", true),
        bot_view("working-bot", "Working", "gable hutch", true),
        bot_view("waiting-bot", "Waiting", "hopper hare", true),
        bot_view("done-bot", "Done", "lantern dove", true),
        bot_view("failed-bot", "Failed", "beacon sprite", true),
    ];
    app.main_bot = Some(app.bots[0].clone());
    app.runs = vec![
        main_run(
            "run-working",
            "working-bot",
            "work",
            "running",
            false,
            Some(0.01),
        ),
        main_run(
            "run-waiting",
            "waiting-bot",
            "wait",
            "waiting_approval",
            false,
            Some(0.02),
        ),
        main_run(
            "run-done",
            "done-bot",
            "done",
            "completed",
            true,
            Some(0.03),
        ),
        main_run(
            "run-failed",
            "failed-bot",
            "failed",
            "interrupted",
            true,
            Some(0.04),
        ),
    ];
    let pending = approval(
        "a-wait",
        "run-waiting",
        "write",
        "write_file",
        "notes.txt",
        &["approve_once", "deny"],
        "2099-12-31T00:00:00.000Z",
        "pd-wait",
    );
    app.work.approvals = vec![pending];
    app
}

#[test]
fn presence_matches_the_store_snapshot_for_five_states() {
    let app = presence_app();
    assert_eq!(app.presence_for_bot("idle-bot"), Presence::Idle);
    assert_eq!(app.presence_for_bot("working-bot"), Presence::Working);
    assert_eq!(app.presence_for_bot("waiting-bot"), Presence::Waiting);
    assert_eq!(app.presence_for_bot("done-bot"), Presence::Done);
    assert_eq!(app.presence_for_bot("failed-bot"), Presence::Failed);
    for bot in &app.bots {
        let word = app.presence_for_bot(&bot.id).word();
        assert_eq!(
            expected_presence_word(&bot.id, &app.runs, &app.work.approvals),
            word
        );
    }
}

#[test]
fn roster_and_all_bots_render_the_same_presence_as_the_store() {
    let mut app = presence_app();
    app.screen = Screen::Assistants;
    app.work.roster_selected = 0;
    let roster = text(&ui::render(&app, 120, 40));
    assert!(roster.contains("Assistants · 5 bots"), "{roster}");
    for (name, word) in EXPECTED {
        assert!(roster.contains(name), "missing {name}\n{roster}");
        assert!(roster.contains(word), "missing {word}\n{roster}");
    }
    let roster_compact = ui::render(&app, 80, 24);
    assert!(!text(&roster_compact).contains("THIS CHAT"));
    for line in roster_compact.lines() {
        assert_eq!(line.chars().count(), 80);
    }
    app.work.roster_selected = 4;
    assert!(text(&ui::render(&app, 80, 24)).contains("Failed"));

    app.screen = Screen::AllBots;
    let colony = text(&ui::render(&app, 120, 40));
    assert!(colony.contains("Colony · live monitor"), "{colony}");
    for (name, word) in EXPECTED {
        assert!(colony.contains(name), "missing {name}\n{colony}");
        assert!(colony.contains(word), "missing {word}\n{colony}");
    }
    let colony_compact = ui::render(&app, 80, 24);
    for line in colony_compact.lines() {
        assert_eq!(line.chars().count(), 80);
    }
    assert!(text(&colony_compact).contains("Colony"));
}
