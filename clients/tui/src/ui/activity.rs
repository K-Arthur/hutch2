use crate::app::{App, Focus};
use crate::cell::{CellBuffer, Line, Style, draw_line, push_span};
use crate::glyphs::{daemon_glyph, run_glyph};
use crate::theme::Role;
use crate::ui::chrome::{reserve_footer, screen_frame};
use crate::ui::components::{PanelStyle, draw_panel, fit_line};
use crate::ui::text::push_wrapped;
use crate::work::run::short_id;
use crate::work::time::now_secs;

mod lists;

const HINTS: [(&str, &str); 7] = [
    ("j", "move"),
    ("tab", "switch list"),
    ("x", "revoke"),
    ("e", "edit"),
    ("enter", "open run"),
    ("esc", "back"),
    ("ctrl+.", "spend"),
];

pub fn render(buffer: &mut CellBuffer, app: &App, width: usize, height: usize) {
    let frame = screen_frame(buffer, app, width, height);
    if frame.width < 16 || frame.height < 8 {
        return;
    }
    let content_bottom = reserve_footer(buffer, app, &frame, &HINTS, false);
    let inner_x = frame.x + 2;
    let inner_w = frame.width.saturating_sub(4);
    let mut y = frame.y;
    let header_h = draw_header(buffer, app, inner_x, y, inner_w);
    y += header_h + 1;
    let remaining = content_bottom.saturating_sub(y);
    if remaining < 3 || inner_w < 8 {
        return;
    }
    let rules_h = (remaining * 45 / 100)
        .max(4)
        .min(remaining.saturating_sub(3));
    let activity_h = remaining.saturating_sub(rules_h + 1);
    draw_activity(buffer, app, inner_x, y, inner_w, activity_h);
    y += activity_h + 1;
    draw_rules(buffer, app, inner_x, y, inner_w, rules_h);
    let _ = (width, height);
}

fn draw_header(buffer: &mut CellBuffer, app: &App, x: usize, y: usize, width: usize) -> usize {
    let lines = header_lines(app, width);
    let height = lines.len() + 2;
    draw_panel(
        buffer,
        x,
        y,
        width,
        height,
        PanelStyle::new(Role::Panel, Role::Tertiary, app.unicode, false),
    );
    for (index, line) in lines.iter().enumerate() {
        draw_line(buffer, x + 1, y + 1 + index, line, width.saturating_sub(2));
    }
    height
}

fn header_lines(app: &App, width: usize) -> Vec<Line> {
    let now = now_secs();
    let waiting = app
        .work
        .approvals
        .iter()
        .filter(|approval| approval.is_decidable(now))
        .count();
    let run_label = app
        .current_run_id()
        .map(|id| format!("run {}", short_id(&id)))
        .unwrap_or_else(|| "no run".to_string());
    let mut lines = Vec::new();
    let mut title = Line::new();
    push_span(
        &mut title,
        "Activity · Approvals & Rules",
        Style::new().fg(Role::Text).bold(),
    );
    let right = format!(
        "{run_label} · {waiting} waiting · {} standing rules",
        app.work.rules.len()
    );
    push_span(
        &mut title,
        format!("    {right}"),
        Style::new().fg(Role::Secondary),
    );
    lines.push(fit_line(&title, width));
    push_wrapped(
        &mut lines,
        "Every action paired with its policy receipt · pay, sign, delete & new sends always ask",
        Style::new().fg(Role::Secondary),
        width,
    );
    push_wrapped(
        &mut lines,
        &regret_line(app),
        Style::new().fg(Role::Tertiary),
        width,
    );
    if let Some(error) = &app.work.batch_setting_error {
        push_wrapped(
            &mut lines,
            &format!("batching setting unavailable, so batches interrupt: {error}"),
            Style::new().fg(Role::Warning),
            width,
        );
    }
    lines
}

fn regret_line(app: &App) -> String {
    let regret = app.regret();
    if regret.available {
        format!(
            "Regret (30d): {} · {}",
            regret.label,
            regret
                .note
                .as_deref()
                .unwrap_or("approvals later undone, never prompt count")
        )
    } else {
        format!(
            "Regret unavailable: {}",
            regret
                .reason
                .as_deref()
                .unwrap_or("standing-rule store unread")
        )
    }
}

fn draw_activity(
    buffer: &mut CellBuffer,
    app: &App,
    x: usize,
    y: usize,
    width: usize,
    height: usize,
) {
    let entries = app.activity();
    let focused = app.focus == Focus::ActivityStream;
    let selected = app
        .work
        .activity_selected
        .min(entries.len().saturating_sub(1));
    let lines = lists::activity_lines(app, &entries, selected, focused, width);
    let title = format!("Activity · {} records from the channel", entries.len());
    let subtitle = "activity stream from fetched run detail records and snapshots";
    draw_panel(
        buffer,
        x,
        y,
        width,
        height,
        PanelStyle::new(Role::Panel, Role::Tertiary, app.unicode, false),
    );
    draw_title_line(buffer, app, x, y, width, &title, subtitle);
    let inner_h = height.saturating_sub(3);
    let visible = window_lines(&lines, selected_two_line_index(selected), inner_h, 2);
    draw_lines(
        buffer,
        x + 1,
        y + 2,
        width.saturating_sub(2),
        inner_h,
        &visible,
    );
    if entries.is_empty() {
        let mut note = Line::new();
        push_span(
            &mut note,
            "No activity records from the channel yet.",
            Style::new().fg(Role::Secondary),
        );
        draw_line(buffer, x + 2, y + 2, &note, width.saturating_sub(4));
    }
}

fn selected_two_line_index(selected: usize) -> usize {
    selected * 2
}

fn draw_rules(buffer: &mut CellBuffer, app: &App, x: usize, y: usize, width: usize, height: usize) {
    draw_panel(
        buffer,
        x,
        y,
        width,
        height,
        PanelStyle::new(Role::Panel, Role::Tertiary, app.unicode, false),
    );
    draw_title_line(
        buffer,
        app,
        x,
        y,
        width,
        "Standing rules",
        "read from /v1/standing-rules, rule for rule",
    );
    let selected = app
        .work
        .rule_selected
        .min(app.work.rules.len().saturating_sub(1));
    let focused = app.focus == Focus::RulesList;
    let confirm = app.work.rule_confirm.as_deref();
    let lines = lists::rule_lines(app, selected, focused, width, confirm);
    let inner_h = height.saturating_sub(4);
    let visible = window_lines(&lines, selected * 3, inner_h, 3);
    draw_lines(
        buffer,
        x + 1,
        y + 2,
        width.saturating_sub(2),
        inner_h,
        &visible,
    );
    draw_rules_blocker(buffer, x, y, width, height);
    if app.work.rules.is_empty() {
        draw_rules_empty(buffer, app, x, y, width);
    }
}

fn draw_rules_blocker(buffer: &mut CellBuffer, x: usize, y: usize, width: usize, height: usize) {
    let mut line = Line::new();
    push_span(
        &mut line,
        "Pay, sign, delete and new sends can never become standing rules.",
        Style::new().fg(Role::Warning),
    );
    draw_line(
        buffer,
        x + 2,
        y + height.saturating_sub(2),
        &fit_line(&line, width.saturating_sub(4)),
        width.saturating_sub(4),
    );
}

fn draw_rules_empty(buffer: &mut CellBuffer, app: &App, x: usize, y: usize, width: usize) {
    let mut note = Line::new();
    push_span(
        &mut note,
        app.work
            .rules_error
            .as_deref()
            .map(|error| format!("rules unavailable: {error}"))
            .unwrap_or_else(|| "No standing rules in the store.".to_string()),
        Style::new().fg(if app.work.rules_error.is_some() {
            Role::Warning
        } else {
            Role::Secondary
        }),
    );
    draw_line(buffer, x + 2, y + 2, &note, width.saturating_sub(4));
}

fn draw_title_line(
    buffer: &mut CellBuffer,
    app: &App,
    x: usize,
    y: usize,
    width: usize,
    title: &str,
    subtitle: &str,
) {
    let mut line = Line::new();
    push_span(&mut line, title, Style::new().fg(Role::Text).bold());
    push_span(
        &mut line,
        format!("  {subtitle}"),
        Style::new().fg(Role::Tertiary),
    );
    draw_line(
        buffer,
        x + 2,
        y + 1,
        &fit_line(&line, width.saturating_sub(4)),
        width.saturating_sub(4),
    );
    let _ = app;
}

fn window_lines(lines: &[Line], anchor: usize, height: usize, _step: usize) -> Vec<Line> {
    if height == 0 {
        return Vec::new();
    }
    if lines.len() <= height {
        return lines.to_vec();
    }
    let max_start = lines.len().saturating_sub(height);
    let start = anchor.min(max_start);
    lines[start..start + height.min(lines.len() - start)].to_vec()
}

fn draw_lines(
    buffer: &mut CellBuffer,
    x: usize,
    y: usize,
    width: usize,
    height: usize,
    lines: &[Line],
) {
    for (index, line) in lines.iter().take(height).enumerate() {
        draw_line(buffer, x, y + index, &fit_line(line, width), width);
    }
}
