mod support;

use crossterm::event::KeyCode;
use hutch_tui::app::{App, Focus, Overlay, Screen};
use hutch_tui::events::{AppEvent, WorkerCommand};
use hutch_tui::model::Problem;
use serde_json::json;
use support::t3::*;
use support::t5::*;
use support::t5_data::*;
use support::*;

fn waiting_detail(app: &App) -> hutch_tui::model::RunDetail {
    let run = app.runs[0].clone();
    let approval = app.work.approvals[0].clone();
    made_detail(
        run.clone(),
        vec![
            run_started_event(1, 1, "waiting work", "alpha", false),
            approval_event(2, 2, &approval),
        ],
        vec![],
    )
}

fn feed_with_brief(
    _prefix: &str,
) -> (
    hutch_tui::app::App,
    std::sync::mpsc::Receiver<WorkerCommand>,
) {
    let mut app = feed_app();
    let detail = waiting_detail(&app);
    app.work.details.insert(detail.run.id.clone(), detail);
    let (mut app, rx) = wired(app);
    load_brief(&mut app, brief_value());
    let drained = drain(&rx);
    assert!(
        drained
            .iter()
            .any(|command| matches!(command, WorkerCommand::RefreshBrief))
    );
    assert!(
        drained
            .iter()
            .any(|command| matches!(command, WorkerCommand::RefreshSpend))
    );
    (app, rx)
}

#[test]
fn feed_approval_card_opens_the_t2_approvals_moment_and_decides() {
    let (mut app, rx) = feed_with_brief("feed-approval");
    assert_eq!(app.screen, Screen::Feed);
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.screen, Screen::Chat);
    assert_eq!(app.overlay, Overlay::None);
    assert_eq!(
        app.current_run.as_ref().map(|run| run.id.as_str()),
        Some("run-wait")
    );
    assert_eq!(app.focus, Focus::Stream);
    assert!(
        app.notice
            .as_deref()
            .unwrap_or("")
            .contains("waiting on you")
    );
    let index = approval_index(&app, "a-1");
    assert_eq!(app.stream_focus, Some(index));
    press(&mut app, KeyCode::Char('a'));
    let commands = drain(&rx);
    let decision = commands
        .iter()
        .find_map(|command| match command {
            WorkerCommand::DecideApproval {
                approval,
                decision,
                key,
            } => Some((approval.id.clone(), decision.clone(), key.clone())),
            _ => None,
        })
        .expect("DecideApproval command");
    assert_eq!(decision.0, "a-1");
    assert_eq!(decision.1, "approve_once");
    assert!(decision.2.len() >= 8);
}

#[test]
fn feed_watcher_card_resolves_its_store_record_and_run_card_opens_detail() {
    let (mut app, _rx) = feed_with_brief("feed-source");
    press(&mut app, KeyCode::Char('j'));
    assert_eq!(app.work.feed_selected, 1);
    press(&mut app, KeyCode::Enter);
    match &app.overlay {
        Overlay::Source { title, lines, .. } => {
            assert!(title.contains("Source ·"), "{title}");
            assert!(
                lines.iter().any(|line| line.contains("watched-docs")),
                "{lines:?}"
            );
            assert!(
                lines.iter().any(|line| line.contains("diff-1")),
                "{lines:?}"
            );
            assert!(
                lines.iter().any(|line| line.contains("hutch:watcher")),
                "{lines:?}"
            );
            assert!(
                lines.iter().any(|line| line.contains("store record #11")),
                "{lines:?}"
            );
        }
        other => panic!("expected source overlay, got {other:?}"),
    }
    let overlay = text(&hutch_tui::ui::render(&app, 120, 40));
    for needle in ["store record #11", "watch diff", "watched-docs"] {
        assert!(overlay.contains(needle), "missing {needle:?}\n{overlay}");
    }
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.overlay, Overlay::None);
    press(&mut app, KeyCode::Char('j'));
    assert_eq!(app.work.feed_selected, 2);
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.screen, Screen::RunDetail);
    assert_eq!(app.work.run_detail_run.as_deref(), Some("run-sched"));
}

#[test]
fn feed_why_panel_toggles_and_scrolls_compactly() {
    let (mut app, _rx) = feed_with_brief("feed-why");
    press(&mut app, KeyCode::Char('i'));
    assert!(app.work.feed_why_open);
    let compact = text(&hutch_tui::ui::render(&app, 80, 24));
    assert!(compact.contains("WHY THIS IS IN YOUR FEED"), "{compact}");
    assert!(!compact.contains("private"), "{compact}");
    press(&mut app, KeyCode::PageDown);
    assert!(app.work.feed_why_scroll > 0);
    let scrolled = text(&hutch_tui::ui::render(&app, 80, 24));
    assert!(scrolled.contains("RECORDED COST"), "{scrolled}");
    assert!(scrolled.contains("not recorded on this card"), "{scrolled}");
    press(&mut app, KeyCode::Char('x'));
    assert!(!app.work.feed_why_open);
    assert_eq!(app.work.feed_why_scroll, 0);
}

#[test]
fn feed_discuss_opens_a_draft_chat_and_gaps_are_honest() {
    let (mut app, rx) = feed_with_brief("feed-discuss");
    press(&mut app, KeyCode::Char('d'));
    assert_eq!(app.screen, Screen::Chat);
    assert!(app.composer.starts_with("Tell me about this feed item:"));
    assert_eq!(
        app.notice.as_deref(),
        Some("discuss draft opened · nothing sent")
    );
    assert!(
        !drain(&rx)
            .iter()
            .any(|command| matches!(command, WorkerCommand::SendPrompt { .. }))
    );
    app.open_feed();
    let _ = drain(&rx);
    for (key, needle) in [
        ('l', "no plan-and-estimate route"),
        ('r', "no reminder store"),
        ('m', "no stopped-showing store"),
    ] {
        press(&mut app, KeyCode::Char(key));
        let notice = app.notice.as_deref().unwrap_or("");
        assert!(notice.contains("blocked:"), "key {key}: {notice}");
        assert!(notice.contains(needle), "key {key}: {notice}");
    }
    press(&mut app, KeyCode::Char('e'));
    assert!(
        app.notice
            .as_deref()
            .unwrap_or("")
            .contains("feed instructions are loading"),
        "{:?}",
        app.notice
    );
    assert!(
        drain(&rx)
            .iter()
            .any(|command| matches!(command, WorkerCommand::RefreshFeedInstructions))
    );
    assert!(
        !drain(&rx)
            .iter()
            .any(|command| matches!(command, WorkerCommand::SendPrompt { .. }))
    );
}

#[test]
fn feed_excludes_private_runs_and_private_approvals_from_every_card() {
    let (mut app, _rx) = feed_with_brief("feed-private");
    let mut brief = brief_value();
    let private_approval = json!({
        "line_id": "approval:approval-private",
        "kind": "approval",
        "text": "Waiting approval approval-private on private salary negotiation",
        "source": {
            "kind": "approval", "id": "approval-private", "run_id": "run-private",
            "store_seq": 99, "summary": "private salary negotiation"
        }
    });
    brief["waiting_approvals"]
        .as_array_mut()
        .expect("waiting")
        .push(private_approval);
    app.update(AppEvent::Brief(Ok(brief)));
    let wide = text(&hutch_tui::ui::render(&app, 120, 40));
    assert!(wide.contains("NEEDS YOU · 1"), "{wide}");
    assert!(!wide.contains("run-private"), "{wide}");
    assert!(!wide.contains("approval-private"), "{wide}");
    assert!(!wide.contains("private salary"), "{wide}");
    assert!(!wide.contains("private"), "{wide}");
    assert!(
        app.feed_cards()
            .iter()
            .all(|card| !card.id.contains("private"))
    );
}

#[test]
fn feed_handles_no_changes_and_invalid_brief_honestly() {
    let mut app = feed_app();
    let mut brief = brief_value();
    brief["no_changes"] = json!(true);
    brief["summary"] = json!("No changes overnight.");
    brief["priorities"] = json!([]);
    brief["waiting_approvals"] = json!([]);
    brief["overnight_changes"] = json!([]);
    load_brief(&mut app, brief);
    let screen = text(&hutch_tui::ui::render(&app, 120, 40));
    assert!(screen.contains("No changes overnight."), "{screen}");
    assert!(screen.contains("STANDING RULES"), "{screen}");
    app.update(AppEvent::Brief(Err(Problem {
        status: 502,
        code: "brief_unavailable".into(),
        message: "store read failed".into(),
        retryable: true,
    })));
    let screen = text(&hutch_tui::ui::render(&app, 120, 40));
    assert!(
        screen.contains("brief refresh error: brief_unavailable"),
        "{screen}"
    );
    let mut bad = feed_app();
    load_brief(&mut bad, json!({"summary": "no id"}));
    let screen = text(&hutch_tui::ui::render(&bad, 120, 40));
    assert!(
        screen.contains("invalid brief: brief has no brief_id"),
        "{screen}"
    );
}
