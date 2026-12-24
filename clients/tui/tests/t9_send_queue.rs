//! Queued and refused messages together, and what happens to them around the
//! rest of the app: the queue waiting behind a refusal, retry going to the same
//! bot, leaving or reopening a chat, compact density, and typing ahead.
mod support;

use crossterm::event::KeyCode;
use hutch_tui::app::Focus;
use hutch_tui::events::{AppEvent, WorkerCommand};
use hutch_tui::transcript::SendState;
use hutch_tui::ui;
use support::send::*;
use support::t3::{drain, keyboard_app, main_run, press, type_text, wired};
use support::*;

#[test]
fn a_message_queued_behind_a_refused_one_waits_instead_of_wiping_it() {
    let (mut app, rx) = sending();
    // While the first is in flight, a second is typed and queued.
    app.dispatch_send("second thought".to_string());
    drain(&rx);
    app.update(AppEvent::RunCreated(Err(refused())));

    assert!(
        drain(&rx).is_empty(),
        "the queued message is not sent on top of the refusal"
    );
    let items = outgoing(&app);
    assert_eq!(items.len(), 2, "{items:?}");
    assert!(matches!(items[0].1, SendState::Failed(_)), "{items:?}");
    assert_eq!(items[1], ("second thought".to_string(), SendState::Queued));

    // Dealing with the refused one lets the queued one go.
    focus_last(&mut app);
    app.stream_focus = Some(app.timeline().len() - 2);
    press(&mut app, KeyCode::Delete);
    let sent = drain(&rx);
    assert!(
        sent.iter().any(|c| matches!(
            c,
            WorkerCommand::SendPrompt { prompt, .. } if prompt == "second thought"
        )),
        "{sent:?}"
    );
}

#[test]
fn retrying_keeps_the_bot_the_message_was_addressed_to() {
    let (mut app, rx) = wired(base_app());
    app.set_viewport(110, 36);
    let mut other = app.main_bot.clone().expect("main bot");
    other.id = "researcher".into();
    other.name = "researcher".into();
    app.bots.push(other);
    app.dispatch_send("@researcher summarise the invoices".to_string());
    drain(&rx);
    app.update(AppEvent::RunCreated(Err(refused())));

    let shown = outgoing(&app);
    assert_eq!(shown[0].0, "@researcher summarise the invoices");
    focus_last(&mut app);
    press(&mut app, KeyCode::Enter);
    let sent = drain(&rx);
    assert!(
        sent.iter().any(|c| matches!(
            c,
            WorkerCommand::SendPrompt { prompt, bot_id, .. }
                if prompt == "summarise the invoices" && bot_id == "researcher"
        )),
        "{sent:?}"
    );
}

#[test]
fn a_refusal_that_arrives_after_leaving_the_chat_does_not_appear_in_another() {
    let (mut app, _rx) = sending();
    let other = main_run("run-b", "default", "elsewhere", "completed", true, None);
    app.runs = vec![other];
    app.open_run_chat("run-b");
    app.update(AppEvent::RunCreated(Err(refused())));
    assert!(outgoing(&app).is_empty(), "{:?}", outgoing(&app));
    assert_eq!(app.chat_prompt, "elsewhere");
}

#[test]
fn a_queued_message_does_not_follow_you_into_another_chat() {
    let (mut app, rx) = wired(base_app());
    app.set_viewport(110, 36);
    let run = main_run("run-1", "default", "first", "running", false, None);
    app.update(AppEvent::RunCreated(Ok(run)));
    drain(&rx);
    app.dispatch_send(TEXT.to_string());
    let other = main_run("run-b", "default", "elsewhere", "completed", true, None);
    app.runs = vec![other];
    app.open_run_chat("run-b");
    assert_eq!(app.queue, None);
    assert!(outgoing(&app).is_empty());
}

#[test]
fn a_refused_message_stays_whole_in_compact_density() {
    let (mut app, _rx) = failed();
    app.set_viewport(80, 24);
    assert!(app.compact_density_for(80, 24), "80 by 24 is compact");
    let shown = ui::render(&app, 80, 24).lines().join("\n");
    assert!(shown.contains("send failed"), "{shown}");
    assert!(shown.contains("not answering"), "the reason: {shown}");
    assert!(shown.contains("enter retry"), "the keys: {shown}");
}

#[test]
fn taking_back_a_refused_message_is_not_wiped_by_the_queued_one_going_out() {
    let (mut app, rx) = refused_with_one_queued();
    let index = failed_item_index(&app);
    focus_item(&mut app, index);
    press(&mut app, KeyCode::Char('e'));
    assert_eq!(
        app.composer, TEXT,
        "the refused text is in the composer to edit"
    );
    assert!(
        drain(&rx).iter().any(|c| matches!(
            c,
            WorkerCommand::SendPrompt { prompt, .. } if prompt == "second thought"
        )),
        "and the queued one went out"
    );
}

#[test]
fn discarding_a_refused_message_does_not_erase_what_is_typed_when_one_is_queued() {
    let (mut app, rx) = refused_with_one_queued();
    app.focus = Focus::Composer;
    type_text(&mut app, "draft in progress");
    let index = failed_item_index(&app);
    focus_item(&mut app, index);
    press(&mut app, KeyCode::Delete);
    assert_eq!(app.composer, "draft in progress");
    assert!(
        drain(&rx)
            .iter()
            .any(|c| matches!(c, WorkerCommand::SendPrompt { .. })),
        "the queued one went out"
    );
}

#[test]
fn a_queued_message_going_out_leaves_what_you_typed_ahead() {
    let (mut app, rx) = wired(base_app());
    app.set_viewport(110, 36);
    let run = main_run("run-1", "default", "first", "running", false, None);
    app.update(AppEvent::RunCreated(Ok(run)));
    drain(&rx);
    app.dispatch_send(TEXT.to_string());
    app.focus = Focus::Composer;
    type_text(&mut app, "typed ahead");

    let done = main_run("run-1", "default", "first", "completed", true, None);
    app.update(AppEvent::RunCreated(Ok(done)));
    assert!(
        drain(&rx).iter().any(|c| matches!(
            c,
            WorkerCommand::SendPrompt { prompt, .. } if prompt == TEXT
        )),
        "the queued message went out"
    );
    assert_eq!(app.composer, "typed ahead");
}

#[test]
fn a_second_message_is_not_queued_over_the_first() {
    let (mut app, rx) = wired(base_app());
    app.set_viewport(110, 36);
    let run = main_run("run-1", "default", "first", "running", false, None);
    app.update(AppEvent::RunCreated(Ok(run)));
    drain(&rx);
    app.dispatch_send("first queued".to_string());
    app.focus = Focus::Composer;
    type_text(&mut app, "second queued");
    press(&mut app, KeyCode::Enter);
    assert_eq!(
        app.queue.as_deref(),
        Some("first queued"),
        "the first stays"
    );
    assert_eq!(
        app.composer, "second queued",
        "and nothing you typed is lost"
    );
}

#[test]
fn reopening_the_chat_you_are_in_keeps_a_message_in_flight_and_a_queued_one() {
    let (mut app, rx) = wired(keyboard_app());
    app.set_viewport(110, 36);
    app.open_chat("main");
    assert_eq!(
        app.current_run.as_ref().map(|run| run.id.as_str()),
        Some("run-main"),
        "the chat opened (notice: {:?})",
        app.notice
    );
    app.dispatch_send(TEXT.to_string());
    drain(&rx);
    app.dispatch_send("and then this".to_string());
    app.open_chat("main");
    assert_eq!(app.queue.as_deref(), Some("and then this"));
    app.update(AppEvent::RunCreated(Err(refused())));
    assert!(
        outgoing(&app)
            .iter()
            .any(|(text, state)| text == TEXT && matches!(state, SendState::Failed(_))),
        "the refusal still shows: {:?}",
        outgoing(&app)
    );
}
