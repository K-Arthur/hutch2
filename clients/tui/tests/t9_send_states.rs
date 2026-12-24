//! Your message on its way (Figma: "Telling your messages from the bot's work",
//! the message states). While it is being handed to the channel it says
//! "sending"; behind a running run it waits as "queued"; when the channel
//! refuses it, it stays on screen as "send failed" with the reason and what to
//! do next, instead of looking sent or vanishing into a notice.
mod support;

use crossterm::event::KeyCode;
use hutch_tui::app::{App, Focus};
use hutch_tui::events::{AppEvent, WorkerCommand};
use hutch_tui::model::Problem;
use hutch_tui::transcript::{ItemKind, SendState};
use hutch_tui::ui;
use support::t3::{drain, main_run, press, type_text, wired};
use support::*;

const TEXT: &str = "Archive last year's invoices";

fn frame(app: &App) -> String {
    ui::render(app, 110, 36).lines().join("\n")
}

fn refused() -> Problem {
    Problem::new(503, "channel_unavailable", "the channel is not answering")
}

/// A wired app that has sent `TEXT` and is waiting for the channel to answer.
fn sending() -> (App, std::sync::mpsc::Receiver<WorkerCommand>) {
    let (mut app, rx) = wired(base_app());
    app.set_viewport(110, 36);
    app.dispatch_send(TEXT.to_string());
    (app, rx)
}

/// The same, after the channel refused it.
fn failed() -> (App, std::sync::mpsc::Receiver<WorkerCommand>) {
    let (mut app, rx) = sending();
    app.update(AppEvent::RunCreated(Err(refused())));
    (app, rx)
}

fn outgoing(app: &App) -> Vec<(String, SendState)> {
    app.timeline()
        .iter()
        .filter_map(|item| match &item.kind {
            ItemKind::Outgoing(out) => Some((out.text.clone(), out.state.clone())),
            _ => None,
        })
        .collect()
}

fn focus_last(app: &mut App) {
    app.focus = Focus::Stream;
    app.stream_focus = None;
}

#[test]
fn a_message_being_sent_says_so_until_the_run_exists() {
    let (mut app, _rx) = sending();
    let shown = frame(&app);
    assert!(shown.contains(TEXT), "{shown}");
    assert!(shown.contains("sending"), "{shown}");

    let run = main_run("run-1", "default", TEXT, "running", false, None);
    app.update(AppEvent::RunCreated(Ok(run)));
    let shown = frame(&app);
    assert!(shown.contains(TEXT), "{shown}");
    assert!(!shown.contains("sending"), "{shown}");
}

#[test]
fn a_message_sent_behind_a_running_run_waits_as_queued() {
    let (mut app, rx) = wired(base_app());
    app.set_viewport(110, 36);
    let run = main_run("run-1", "default", "first", "running", false, None);
    app.update(AppEvent::RunCreated(Ok(run)));
    drain(&rx);

    app.dispatch_send(TEXT.to_string());
    assert!(
        drain(&rx).is_empty(),
        "nothing is sent while a run is active"
    );
    assert_eq!(outgoing(&app), vec![(TEXT.to_string(), SendState::Queued)]);
    let shown = frame(&app);
    assert!(shown.contains(TEXT), "{shown}");
    assert!(shown.contains("queued"), "{shown}");
}

#[test]
fn a_queued_message_can_be_taken_back_or_cancelled() {
    let (mut app, rx) = wired(base_app());
    app.set_viewport(110, 36);
    let run = main_run("run-1", "default", "first", "running", false, None);
    app.update(AppEvent::RunCreated(Ok(run)));
    drain(&rx);

    app.dispatch_send(TEXT.to_string());
    focus_last(&mut app);
    press(&mut app, KeyCode::Char('e'));
    assert_eq!(app.composer, TEXT, "e puts it back in the composer");
    assert!(outgoing(&app).is_empty());
    assert_eq!(app.queue, None);
    assert_eq!(app.focus, Focus::Composer);

    app.dispatch_send(TEXT.to_string());
    focus_last(&mut app);
    press(&mut app, KeyCode::Delete);
    assert!(outgoing(&app).is_empty(), "Delete cancels it");
    assert_eq!(app.queue, None);
    assert!(
        !frame(&app).contains("del cancel"),
        "the message is gone from the stream"
    );
}

#[test]
fn a_queued_message_goes_out_when_the_run_ends() {
    let (mut app, rx) = wired(base_app());
    app.set_viewport(110, 36);
    let run = main_run("run-1", "default", "first", "running", false, None);
    app.update(AppEvent::RunCreated(Ok(run)));
    drain(&rx);
    app.dispatch_send(TEXT.to_string());

    let done = main_run("run-1", "default", "first", "completed", true, None);
    app.update(AppEvent::RunCreated(Ok(done)));
    let sent = drain(&rx);
    assert!(
        sent.iter().any(|c| matches!(
            c,
            WorkerCommand::SendPrompt { prompt, .. } if prompt == TEXT
        )),
        "the queued message is sent: {sent:?}"
    );
    assert!(
        outgoing(&app).is_empty(),
        "and is no longer shown as queued"
    );
}

#[test]
fn a_refused_message_stays_visible_with_its_reason_and_is_not_shown_as_sent() {
    let (app, _rx) = failed();
    assert_eq!(
        app.chat_prompt, "",
        "no run exists, so nothing in the transcript is your message"
    );
    let items = outgoing(&app);
    assert_eq!(items.len(), 1, "{items:?}");
    assert_eq!(items[0].0, TEXT);
    assert!(matches!(&items[0].1, SendState::Failed(reason) if reason.contains("not answering")));
    let shown = frame(&app);
    assert!(shown.contains(TEXT), "{shown}");
    assert!(shown.contains("send failed"), "{shown}");
    assert!(shown.contains("not answering"), "{shown}");
    assert!(
        shown.contains("enter retry") && shown.contains("e edit") && shown.contains("del discard"),
        "the keys are on the message: {shown}"
    );
}

#[test]
fn enter_on_a_failed_message_sends_it_again() {
    let (mut app, rx) = failed();
    drain(&rx);
    focus_last(&mut app);
    press(&mut app, KeyCode::Enter);
    let sent = drain(&rx);
    assert!(
        sent.iter().any(|c| matches!(
            c,
            WorkerCommand::SendPrompt { prompt, .. } if prompt == TEXT
        )),
        "{sent:?}"
    );
    assert!(app.sending);
    assert!(outgoing(&app).is_empty(), "it is in flight, not failed");
    assert!(frame(&app).contains("sending"));
}

#[test]
fn e_on_a_failed_message_moves_it_to_the_composer_without_losing_what_is_typed() {
    let (mut app, _rx) = failed();
    focus_last(&mut app);
    press(&mut app, KeyCode::Char('e'));
    assert_eq!(app.composer, TEXT);
    assert!(outgoing(&app).is_empty());

    // With something already typed, e does not overwrite it.
    let (mut app, _rx) = failed();
    app.focus = Focus::Composer;
    type_text(&mut app, "something else");
    focus_last(&mut app);
    press(&mut app, KeyCode::Char('e'));
    assert_eq!(app.composer, "something else");
    assert_eq!(outgoing(&app).len(), 1, "the failed message is still there");
}

#[test]
fn delete_discards_a_failed_message_and_leaves_the_composer_alone() {
    let (mut app, _rx) = failed();
    app.focus = Focus::Composer;
    type_text(&mut app, "next thought");
    focus_last(&mut app);
    press(&mut app, KeyCode::Delete);
    assert!(outgoing(&app).is_empty());
    assert_eq!(app.composer, "next thought");
    assert!(!frame(&app).contains("send failed"));
}

#[test]
fn escape_still_leaves_the_message_and_does_not_discard_it() {
    let (mut app, _rx) = failed();
    focus_last(&mut app);
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.focus, Focus::Composer);
    assert_eq!(outgoing(&app).len(), 1);
}

#[test]
fn escape_from_an_empty_composer_lands_on_the_failed_message() {
    let (mut app, rx) = failed();
    drain(&rx);
    assert_eq!(app.focus, Focus::Composer);
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.focus, Focus::Stream);
    press(&mut app, KeyCode::Enter);
    assert!(
        drain(&rx)
            .iter()
            .any(|c| matches!(c, WorkerCommand::SendPrompt { .. })),
        "Esc, Enter retries"
    );
}

#[test]
fn a_new_message_replaces_a_failed_one() {
    let (mut app, _rx) = failed();
    app.dispatch_send("a different question".to_string());
    assert!(outgoing(&app).is_empty());
    assert_eq!(app.chat_prompt, "a different question");
}

#[test]
fn a_successful_send_after_a_failure_leaves_no_failed_message() {
    let (mut app, _rx) = failed();
    app.dispatch_send(TEXT.to_string());
    let run = main_run("run-2", "default", TEXT, "running", false, None);
    app.update(AppEvent::RunCreated(Ok(run)));
    assert!(outgoing(&app).is_empty());
    assert!(!frame(&app).contains("del discard"));
}

#[test]
fn the_failed_message_does_not_survive_switching_chat() {
    let (mut app, _rx) = failed();
    app.open_new_chat_with("default");
    assert!(outgoing(&app).is_empty());
}

#[test]
fn the_states_read_in_ascii_without_colour() {
    let (mut app, _rx) = failed();
    app.unicode = false;
    let shown = frame(&app);
    let row_with = |needle: &str| {
        shown
            .lines()
            .find(|line| line.contains(needle))
            .unwrap_or_else(|| panic!("no row with {needle:?}:\n{shown}"))
            .to_string()
    };
    let header = row_with("You  send failed");
    assert!(
        header.contains("> You") || header.contains("You  send failed"),
        "{header}"
    );
    let reason = row_with("! channel_unavailable");
    let hint = row_with("enter retry");
    let keys = &hint[hint.find("enter retry").unwrap()..hint.find("del discard").unwrap()];
    assert!(keys.is_ascii(), "{keys:?}");
    assert!(reason.contains("not answering"), "{reason}");
}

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
            WorkerCommand::SendPrompt { prompt, bot_id }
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
