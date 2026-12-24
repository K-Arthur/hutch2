//! Helpers shared by the send-state tests (t9_send_states.rs and t9_send_queue.rs).
use super::t3::{drain, wired};
use super::*;
use hutch_tui::app::{App, Focus};
use hutch_tui::events::{AppEvent, WorkerCommand};
use hutch_tui::model::Problem;
use hutch_tui::transcript::{ItemKind, SendState};
use hutch_tui::ui;

pub const TEXT: &str = "Archive last year's invoices";

pub fn frame(app: &App) -> String {
    ui::render(app, 110, 36).lines().join("\n")
}

pub fn refused() -> Problem {
    Problem::new(503, "channel_unavailable", "the channel is not answering")
}

/// A wired app that has sent `TEXT` and is waiting for the channel to answer.
pub fn sending() -> (App, std::sync::mpsc::Receiver<WorkerCommand>) {
    let (mut app, rx) = wired(base_app());
    app.set_viewport(110, 36);
    app.dispatch_send(TEXT.to_string());
    (app, rx)
}

/// The same, after the channel refused it.
pub fn failed() -> (App, std::sync::mpsc::Receiver<WorkerCommand>) {
    let (mut app, rx) = sending();
    app.update(AppEvent::RunCreated(Err(refused())));
    (app, rx)
}

pub fn outgoing(app: &App) -> Vec<(String, SendState)> {
    app.timeline()
        .iter()
        .filter_map(|item| match &item.kind {
            ItemKind::Outgoing(out) => Some((out.text.clone(), out.state.clone())),
            _ => None,
        })
        .collect()
}

pub fn focus_last(app: &mut App) {
    app.focus = Focus::Stream;
    app.stream_focus = None;
}

/// A wired app on the main chat with one finished run in it, so the chat can be
/// reopened, and a second message queued behind a first that the channel refused.
pub fn refused_with_one_queued() -> (App, std::sync::mpsc::Receiver<WorkerCommand>) {
    let (mut app, rx) = sending();
    app.dispatch_send("second thought".to_string());
    drain(&rx);
    app.update(AppEvent::RunCreated(Err(refused())));
    (app, rx)
}

pub fn failed_item_index(app: &App) -> usize {
    app.timeline()
        .iter()
        .position(|item| matches!(&item.kind, ItemKind::Outgoing(o) if matches!(o.state, SendState::Failed(_))))
        .expect("a refused message")
}

pub fn focus_item(app: &mut App, index: usize) {
    app.focus = Focus::Stream;
    app.stream_focus = Some(index);
}
