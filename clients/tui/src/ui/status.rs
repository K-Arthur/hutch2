use crate::app::App;
use crate::glyphs::{daemon_glyph, run_glyph, run_word};
use crate::model::RunSummary;
use crate::theme::Role;
use crate::work::chats::Chat;
use crate::work::motion::presence_cycle_char;
use crate::work::presence::{Presence, presence_from_state};

pub fn presence_glyph(unicode: bool, presence: Presence) -> char {
    match presence {
        Presence::Idle => daemon_glyph("stopped", unicode),
        Presence::Working => run_glyph("running", unicode),
        Presence::Waiting => daemon_glyph("waiting_approval", unicode),
        Presence::Done => run_glyph("completed", unicode),
        Presence::Failed => run_glyph("failed", unicode),
    }
}

pub fn presence_glyph_for(app: &App, presence: Presence) -> char {
    if presence == Presence::Working
        && let Some(ch) = presence_cycle_char(app.unicode, app.motion_active(), app.motion_time_ms)
    {
        return ch;
    }
    presence_glyph(app.unicode, presence)
}

pub fn presence_label_for(app: &App, presence: Presence) -> String {
    format!("{} {}", presence_glyph_for(app, presence), presence.word())
}

pub fn presence_role(presence: Presence) -> Role {
    match presence {
        Presence::Idle => Role::Secondary,
        Presence::Working => Role::Primary,
        Presence::Waiting => Role::Warning,
        Presence::Done => Role::Success,
        Presence::Failed => Role::Error,
    }
}

pub fn presence_label(unicode: bool, presence: Presence) -> String {
    format!("{} {}", presence_glyph(unicode, presence), presence.word())
}

pub fn chat_presence(app: &App, chat: &Chat) -> Presence {
    let Some(run_id) = chat.run_ids.first() else {
        return Presence::Idle;
    };
    if app
        .work
        .approvals
        .iter()
        .any(|approval| approval.state == "pending" && &approval.run_id == run_id)
    {
        return Presence::Waiting;
    }
    let Some(run) = app.runs.iter().find(|run| &run.id == run_id) else {
        return Presence::Idle;
    };
    presence_from_state(&run.state)
}

pub fn run_state_display(app: &App, run: &RunSummary) -> (char, String, Role) {
    let pending = app
        .work
        .approvals
        .iter()
        .any(|approval| approval.state == "pending" && approval.run_id == run.id);
    if pending || run.state == "waiting_approval" {
        return (
            presence_glyph(app.unicode, Presence::Waiting),
            "waiting on you".to_string(),
            Role::Warning,
        );
    }
    let role = match run.state.as_str() {
        "completed" => Role::Success,
        "failed" | "interrupted" => Role::Error,
        "cancelled" => Role::Secondary,
        _ => Role::Primary,
    };
    (
        run_glyph(&run.state, app.unicode),
        run_word(&run.state).to_string(),
        role,
    )
}
