use crate::app::{App, Screen};
use crate::cell::{CellBuffer, Line, Style, draw_line, line_width, push_span};
use crate::glyphs::{daemon_glyph, run_glyph, run_word};
use crate::model::RunSummary;
use crate::theme::Role;
use crate::ui::components::{draw_notice, fit_line};
use crate::ui::sidebar::render_sidebar;
use crate::ui::text::chips_line;
use crate::work::motion::presence_cycle_char;
use crate::work::private::PRIVATE_FRAME_LABEL;

pub struct Frame {
    pub x: usize,
    pub y: usize,
    pub width: usize,
    pub height: usize,
    pub compact: bool,
}

pub fn screen_frame(buffer: &mut CellBuffer, app: &App, width: usize, height: usize) -> Frame {
    let compact = width < 100 || height < 30;
    render_status(buffer, app, width, compact);
    let sidebar_w = if !compact && app.sidebar_visible {
        30.min(width / 2)
    } else {
        0
    };
    if sidebar_w > 0 {
        render_sidebar(buffer, app, 0, 1, sidebar_w, height.saturating_sub(1));
    }
    Frame {
        x: sidebar_w,
        y: 1,
        width: width.saturating_sub(sidebar_w),
        height: height.saturating_sub(1),
        compact,
    }
}

pub fn reserve_footer(
    buffer: &mut CellBuffer,
    app: &App,
    frame: &Frame,
    hints: &[(&str, &str)],
    warning_last: bool,
) -> usize {
    if frame.height < 2 || frame.width < 8 {
        return frame.y;
    }
    let footer_y = frame.y + frame.height - 1;
    let notice_y = if app.notice.is_some() && frame.height >= 3 {
        Some(footer_y - 1)
    } else {
        None
    };
    if let Some(y) = notice_y {
        draw_notice(buffer, app, frame.x + 2, y, frame.width.saturating_sub(4));
    }
    let mut flags = vec![false; hints.len()];
    if warning_last && let Some(last) = flags.last_mut() {
        *last = true;
    }
    let line = chips_line(frame.width.saturating_sub(4), hints, &flags);
    draw_line(
        buffer,
        frame.x + 2,
        footer_y,
        &fit_line(&line, frame.width.saturating_sub(4)),
        frame.width.saturating_sub(4),
    );
    notice_y.unwrap_or(footer_y)
}

pub fn render_status(buffer: &mut CellBuffer, app: &App, width: usize, compact: bool) {
    let style = Style::new().bg(Role::Panel);
    buffer.fill_rect(0, 0, width, 1, ' ', style);
    if compact {
        render_compact_status(buffer, app, width);
    } else {
        render_full_status(buffer, app, width);
    }
}

fn render_full_status(buffer: &mut CellBuffer, app: &App, width: usize) {
    let left = full_left_line(app);
    let center = full_center_line(app);
    let right = full_right_line(app);
    let right_w = line_width(&right).min(width / 2);
    let right_line = fit_line(&right, right_w);
    let center_w = line_width(&center);
    let left_max = width.saturating_sub(right_w + center_w + 6).max(8);
    let left_line = fit_line(&left, left_max);
    draw_line(buffer, 1, 0, &left_line, left_max);
    let center_x = 1 + left_max + 2;
    if center_x + center_w < width.saturating_sub(right_w + 1) {
        draw_line(buffer, center_x, 0, &fit_line(&center, center_w), center_w);
    }
    let right_x = width.saturating_sub(right_w + 1);
    draw_line(buffer, right_x, 0, &right_line, right_w);
}

fn full_left_line(app: &App) -> Line {
    let mut left = Line::new();
    push_span(
        &mut left,
        app.bot_name(),
        Style::new().fg(Role::Text).bg(Role::Panel).bold(),
    );
    if app.screen == Screen::PrivateChat {
        push_span(
            &mut left,
            format!(" \u{00b7} {PRIVATE_FRAME_LABEL}"),
            Style::new().fg(Role::Primary).bg(Role::Panel).bold(),
        );
        push_span(
            &mut left,
            " \u{2502} ",
            Style::new().fg(Role::Tertiary).bg(Role::Panel),
        );
        let (model, provider) = match &app.private.model {
            Some(view) => (view.model.clone(), view.provider_name.clone()),
            None => (app.model_label(), app.provider_label()),
        };
        push_span(
            &mut left,
            format!("{model} \u{00b7} {provider}"),
            Style::new().fg(Role::Secondary).bg(Role::Panel),
        );
        return left;
    }
    push_span(
        &mut left,
        " \u{00b7} main",
        Style::new().fg(Role::Secondary).bg(Role::Panel),
    );
    push_span(
        &mut left,
        " \u{2502} ",
        Style::new().fg(Role::Tertiary).bg(Role::Panel),
    );
    push_span(
        &mut left,
        format!("{} \u{00b7} {}", app.model_label(), app.provider_label()),
        Style::new().fg(Role::Secondary).bg(Role::Panel),
    );
    left
}

fn status_run(app: &App) -> Option<&RunSummary> {
    if app.screen == Screen::PrivateChat {
        app.private.run.as_ref()
    } else {
        app.current_run.as_ref()
    }
}

fn full_center_line(app: &App) -> Line {
    let mut center = Line::new();
    let short = status_run(app).map(|run| short_run_id(&run.id));
    crate::ui::status_line::push_center_status(&mut center, app, short.as_deref());
    center
}

fn full_right_line(app: &App) -> Line {
    let mut right = Line::new();
    push_span(
        &mut right,
        run_cost_label(app),
        Style::new().fg(Role::Secondary).bg(Role::Panel),
    );
    let spend = status_spend_label(app);
    crate::ui::status_line::push_spend_and_posture(&mut right, app, &spend);
    let offline = crate::ui::status_line::daemon_offline(app);
    let daemon_state = app
        .status
        .as_ref()
        .map(|status| status.state.as_str())
        .unwrap_or("unreachable");
    let daemon = if offline {
        if app.unicode { '×' } else { 'x' }
    } else {
        daemon_glyph(daemon_state, app.unicode)
    };
    let daemon_style = if offline {
        Style::new().fg(Role::Error).bg(Role::Panel).bold()
    } else {
        Style::new().fg(Role::Secondary).bg(Role::Panel)
    };
    push_span(&mut right, format!(" daemon {daemon}"), daemon_style);
    right
}

fn render_compact_status(buffer: &mut CellBuffer, app: &App, width: usize) {
    let (state_glyph, state_role, state_word) = status_state(app);
    let mut left = Line::new();
    push_span(
        &mut left,
        app.bot_name(),
        Style::new().fg(Role::Text).bg(Role::Panel).bold(),
    );
    push_span(
        &mut left,
        " \u{00b7} main \u{2502} ",
        Style::new().fg(Role::Secondary).bg(Role::Panel),
    );
    push_span(
        &mut left,
        format!("{state_glyph} {state_word}"),
        Style::new().fg(state_role).bg(Role::Panel).bold(),
    );
    if app.screen == Screen::Chat
        && (app.focus == crate::app::Focus::Stream || app.stream_focus.is_some())
        && app.work.t6.stream_new_below > 0
    {
        push_span(
            &mut left,
            format!(" · {} new", app.work.t6.stream_new_below),
            Style::new().fg(Role::Warning).bg(Role::Panel).bold(),
        );
    }
    let mut right = Line::new();
    push_span(
        &mut right,
        run_cost_label(app),
        Style::new().fg(Role::Secondary).bg(Role::Panel),
    );
    push_span(
        &mut right,
        "  ask  ",
        Style::new().fg(Role::Secondary).bg(Role::Panel),
    );
    push_span(
        &mut right,
        "ctrl+b",
        Style::new().fg(Role::Text).bg(Role::Raised).bold(),
    );
    push_span(
        &mut right,
        " sidebar",
        Style::new().fg(Role::Secondary).bg(Role::Panel),
    );
    let right_w = line_width(&right).min(width / 2);
    let right_line = fit_line(&right, right_w);
    let right_x = width.saturating_sub(right_w + 1);
    let left_max = right_x.saturating_sub(2).max(8);
    draw_line(buffer, 1, 0, &fit_line(&left, left_max), left_max);
    draw_line(buffer, right_x, 0, &right_line, right_w);
}

pub(super) fn status_state(app: &App) -> (char, Role, &'static str) {
    let cancelling = if app.screen == Screen::PrivateChat {
        app.private.cancel_requested
    } else {
        app.cancel_requested
    };
    if cancelling {
        return (
            run_glyph("cancelling", app.unicode),
            Role::Warning,
            "cancelling",
        );
    }
    match status_run(app) {
        Some(run) => {
            let word = run_word(&run.state);
            let role = match run.state.as_str() {
                "completed" => Role::Success,
                "failed" | "interrupted" => Role::Error,
                "waiting_approval" => Role::Warning,
                "cancelled" | "cancelling" => Role::Secondary,
                _ => Role::Primary,
            };
            let glyph = if word == "working" {
                presence_cycle_char(app.unicode, app.motion_active(), app.motion_time_ms)
                    .unwrap_or_else(|| run_glyph(&run.state, app.unicode))
            } else {
                run_glyph(&run.state, app.unicode)
            };
            (glyph, role, word)
        }
        None if app.screen == Screen::PrivateChat && app.private.sending => (
            run_glyph("starting", app.unicode),
            Role::Primary,
            "starting",
        ),
        None if app.screen != Screen::PrivateChat && app.sending => (
            run_glyph("starting", app.unicode),
            Role::Primary,
            "starting",
        ),
        None => (
            daemon_glyph("stopped", app.unicode),
            Role::Secondary,
            "idle",
        ),
    }
}

fn run_cost_label(app: &App) -> String {
    if let Some(run) = status_run(app) {
        if run.cost.known
            && let Some(amount) = run.cost.amount_usd
        {
            return format!("run ${amount:.4}");
        }
        let records = if app.screen == Screen::PrivateChat {
            &app.private.records
        } else {
            &app.records
        };
        if let Some(amount) = transcribed_run_cost(records) {
            return format!("run ${amount:.4}");
        }
        return "run cost unknown".to_string();
    }
    "run -".to_string()
}

fn transcribed_run_cost(records: &[serde_json::Value]) -> Option<f64> {
    let mut total = 0.0;
    let mut saw = false;
    for record in records {
        if record.get("type").and_then(|value| value.as_str()) != Some("budget.tick") {
            continue;
        }
        let Some(cost) = record.pointer("/payload/cost") else {
            continue;
        };
        saw = true;
        let priced = cost
            .get("pricing_available")
            .and_then(|value| value.as_bool())
            .unwrap_or(false);
        let unpriced = cost
            .get("unpriced_tokens")
            .and_then(|value| value.as_u64())
            .unwrap_or(0);
        if !priced || unpriced > 0 {
            return None;
        }
        let amount = cost.get("computed_usd").and_then(|value| value.as_f64())?;
        total += amount;
    }
    if saw { Some(total) } else { None }
}

fn status_spend_label(app: &App) -> String {
    let text = match &app.spend {
        Some(spend) => match spend.today_usd {
            Some(value) if spend.today_unknown => format!("today ${value:.2} + unpriced"),
            Some(value) => format!("today ${value:.2}"),
            None => "today unknown".to_string(),
        },
        None => "today unknown".to_string(),
    };
    match app
        .caps
        .as_ref()
        .filter(|caps| caps.available)
        .and_then(|caps| caps.caps.per_day_usd)
    {
        Some(cap) => format!("{text} / ${cap:.2}"),
        None => text,
    }
}

fn short_run_id(id: &str) -> String {
    id.rsplit_once('-')
        .map(|(_, tail)| tail.to_string())
        .filter(|tail| !tail.is_empty())
        .unwrap_or_else(|| id.chars().take(12).collect())
}
