//! Terminal screen 64: a computer approval in words, with the picture opened
//! in the system viewer and never drawn in the terminal.
mod support;

use crossterm::event::KeyCode;
use hutch_tui::app::{Focus, Screen};
use hutch_tui::events::WorkerCommand;
use hutch_tui::ui;
use hutch_tui::work::approval::ApprovalView;
use serde_json::json;
use support::t3::{press, wired};
use support::*;

fn computer_approval() -> ApprovalView {
    serde_json::from_value(json!({
        "id": "hutch-approval-2214",
        "run_id": "run-12",
        "state": "pending",
        "kind": "computer",
        "action": {"class": "network", "tool": "hutch.computer_click"},
        "target": {"kind": "url", "value": "https://shop.example.com/item/42"},
        "command": null,
        "summary": "click button \"Add to cart\"",
        "summary_truncated": false,
        "cost_so_far": {"known": false, "amount_usd": null, "basis": "unknown"},
        "source": {"backend": "zeroclaw", "source_approval_id": "bridge-1",
            "correlated_tool_call_id": "bridge-1", "correlation": "sequence"},
        "options": [
            {"decision": "approve_once", "label": "Allow once"},
            {"decision": "allow_run", "label": "Allow on this site for this run"},
            {"decision": "deny", "label": "Deny"}
        ],
        "requested_at": "2026-12-28T14:02:00.000Z",
        "expires_at": "2099-12-31T14:32:00.000Z",
        "policy_reason": "park_new_consequential_action",
        "decision_id": "pd-2214",
        "computer": {
            "sentence": "Click \u{201c}Add to cart\u{201d} on shop.example.com",
            "class": "network",
            "actor": "Research",
            "intent": "check if the oak desk is in stock and put it in the cart",
            "target": {"role": "button", "name": "Add to cart",
                "url": "https://shop.example.com/item/42"},
            "box": {"x": 10, "y": 20, "width": 80, "height": 22},
            "screenshot": {"artifact_id": "shot-1-1", "sha256": "a",
                "bytes": 1024, "width": 1280, "height": 720,
                "expires_at": "2099-01-04T14:02:00.000Z", "redacted": true}
        }
    }))
    .expect("computer approval view")
}

fn chat_with_computer_approval(app: &mut hutch_tui::app::App) -> String {
    let approval = computer_approval();
    let events = vec![
        policy_event(1, 1, &approval.id, "pd-2214"),
        approval_event(2, 2, &approval),
    ];
    set_chat_run(
        app,
        detail(
            run_summary("run-12", "waiting_approval", false, "check the oak desk"),
            events,
        ),
        vec![approval.clone()],
    );
    app.work.batch_setting = false;
    let index = approval_index(app, &approval.id);
    app.focus = Focus::Stream;
    app.stream_focus = Some(index);
    approval.id
}

#[test]
fn screen_64_describes_the_computer_approval_and_never_draws_the_picture() {
    let mut app = base_app();
    chat_with_computer_approval(&mut app);
    let screen = text(&ui::render(&app, 120, 40));
    for want in [
        "WAITING ON YOU",
        "approval",
        "Click \u{201c}Add to cart\u{201d} on shop.example.com",
        "element",
        "button · \u{201c}Add to cart\u{201d}",
        "page",
        "shop.example.com/item/42",
        "class",
        "changes something · Hutch browser, level 0",
        "asked",
        "\u{201c}check if the oak desk is in stock and put it in the cart\u{201d}",
        "allow once",
        "this site, this run",
        "deny",
        "open picture",
        "v opens the redacted picture in your image viewer; the terminal itself never",
        "draws it.",
    ] {
        assert!(screen.contains(want), "missing {want:?}\n{screen}");
    }
    assert!(
        !screen.contains("data:image"),
        "terminal drew picture data\n{screen}"
    );
    assert!(
        !screen.contains("iVBOR"),
        "terminal drew picture bytes\n{screen}"
    );
}

#[test]
fn keys_decide_once_or_this_site_and_v_asks_for_the_picture() {
    let (mut app, rx) = wired(base_app());
    let id = chat_with_computer_approval(&mut app);
    press(&mut app, KeyCode::Char('s'));
    match rx.try_recv().expect("allow_run command") {
        WorkerCommand::DecideApproval {
            approval,
            decision,
            key,
        } => {
            assert_eq!(approval.id, id);
            assert_eq!(decision, "allow_run");
            assert!(key.starts_with("hutch-tui-decision-"));
        }
        other => panic!("expected DecideApproval, got {other:?}"),
    }
    let (mut app, rx) = wired(base_app());
    chat_with_computer_approval(&mut app);
    press(&mut app, KeyCode::Char('v'));
    match rx.try_recv().expect("picture command") {
        WorkerCommand::OpenApprovalPicture { approval_id } => assert_eq!(approval_id, id),
        other => panic!("expected OpenApprovalPicture, got {other:?}"),
    }
    let (mut app, rx) = wired(base_app());
    chat_with_computer_approval(&mut app);
    press(&mut app, KeyCode::Char('c'));
    assert!(
        rx.try_recv().is_err(),
        "approve class must not be sent for a computer approval"
    );
}

#[test]
fn a_computer_approval_is_never_batched_into_the_morning_brief() {
    let mut app = base_app();
    chat_with_computer_approval(&mut app);
    app.work.batch_setting = true;
    let card = app.card_by_id("hutch-approval-2214").expect("card");
    assert!(!card.batching.batched);
    assert!(!card.batching.low_risk);
    assert_eq!(app.screen, Screen::Chat);
}
