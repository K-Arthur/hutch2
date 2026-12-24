use crate::app::{App, Focus, Screen};
use crate::cell::{Line, Style, push_span};
use crate::theme::Role;
use crate::ui::chrome::status_state;

pub fn daemon_offline(app: &App) -> bool {
    !app.channel_connected
        || app
            .status
            .as_ref()
            .is_some_and(|status| status.needs_start())
}

pub fn daily_cap_reached(app: &App) -> bool {
    let Some(spend) = &app.spend else {
        return false;
    };
    let Some(today) = spend.today_usd else {
        return false;
    };
    let Some(cap) = app
        .caps
        .as_ref()
        .filter(|caps| caps.available)
        .and_then(|caps| caps.caps.per_day_usd)
    else {
        return false;
    };
    cap > 0.0 && today >= cap
}

pub fn push_center_status(center: &mut Line, app: &App, run_id: Option<&str>) {
    if daemon_offline(app) {
        let glyph = if app.unicode { "×" } else { "x" };
        push_span(
            center,
            format!("{glyph} daemon offline · paused"),
            Style::new().fg(Role::Error).bg(Role::Panel).bold(),
        );
        return;
    }
    let pending_qs = app.pending_questions();
    if let Some(first_q) = pending_qs.first() {
        push_span(
            center,
            format!("? {} question · {} waiting", pending_qs.len(), first_q.bot),
            Style::new().fg(Role::Warning).bg(Role::Panel).bold(),
        );
        return;
    }
    let (state_glyph, state_role, state_word) = status_state(app);
    push_span(
        center,
        format!("{state_glyph} {state_word}"),
        Style::new().fg(state_role).bg(Role::Panel).bold(),
    );
    if let Some(id) = run_id {
        push_span(
            center,
            format!(" \u{00b7} run {id}"),
            Style::new().fg(Role::Secondary).bg(Role::Panel),
        );
    }
    push_persistent_status(center, app);
    if app.screen == Screen::Chat
        && (app.focus == Focus::Stream || app.stream_focus.is_some())
        && app.work.t6.stream_new_below > 0
    {
        let arrow = if app.unicode { "↓" } else { "v" };
        push_span(
            center,
            format!(
                " \u{00b7} {arrow} {} new below",
                app.work.t6.stream_new_below
            ),
            Style::new().fg(Role::Warning).bg(Role::Panel).bold(),
        );
    }
}

fn push_persistent_status(center: &mut Line, app: &App) {
    if app
        .current_run
        .as_ref()
        .is_none_or(|run| run.execution_mode != "persistent")
    {
        return;
    }
    let steps = app
        .records
        .iter()
        .filter(|record| {
            record.get("type").and_then(serde_json::Value::as_str) == Some("persistent.step")
        })
        .count();
    let last_check = app.records.iter().rev().find_map(|record| {
        let kind = record.get("type").and_then(serde_json::Value::as_str);
        if kind != Some("verification.check") {
            return None;
        }
        record
            .get("payload")
            .and_then(|payload| payload.get("passed"))
            .and_then(serde_json::Value::as_bool)
    });
    let verification = match last_check {
        Some(true) => "verified",
        Some(false) => "verification failed",
        None => "verifying",
    };
    push_span(
        center,
        format!(" \u{00b7} persistent step {steps} · {verification} · esc stop"),
        Style::new().fg(Role::Primary).bg(Role::Panel).bold(),
    );
}

pub fn push_spend_and_posture(right: &mut Line, app: &App, spend_label: &str) {
    let cap_hit = daily_cap_reached(app);
    if cap_hit {
        push_span(
            right,
            format!(" {spend_label} CAP"),
            Style::new().fg(Role::Warning).bg(Role::Panel).bold(),
        );
    } else {
        push_span(
            right,
            format!(" {spend_label}"),
            Style::new().fg(Role::Secondary).bg(Role::Panel),
        );
    }
    push_span(
        right,
        " posture: ask",
        Style::new().fg(Role::Secondary).bg(Role::Panel),
    );
}
