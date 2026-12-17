use crate::app::{App, Focus};
use crate::cell::{CellBuffer, Line, Style, draw_line, line_width, push_span, wrap_spans};
use crate::glyphs::daemon_glyph;
use crate::logo::{draw_logo, draw_wordmark_only};
use crate::theme::Role;
use crate::ui::components::{centered_x, draw_action_button, draw_hints, draw_notice, fit_line};
use crate::ui::composer::draw_composer;

const HINTS: [(&str, &str); 4] = [
    ("ctrl+k", "commands"),
    ("ctrl+p", "switch chat"),
    ("ctrl+shift+t", "theme"),
    ("ctrl+/", "help"),
];
const HINT_GAP: usize = 2;

mod layout;
pub(crate) use layout::composer_bounds;
use layout::{StartLayout, compute_layout};

pub fn render(buffer: &mut CellBuffer, app: &App, width: usize, height: usize) {
    if width < 20 || height < 8 {
        return;
    }
    let layout = compute_layout(app, width, height);
    draw_intro(buffer, app, width, &layout);
    draw_composer_block(buffer, app, width, &layout);
}

fn draw_intro(buffer: &mut CellBuffer, app: &App, width: usize, layout: &StartLayout) {
    let mut y = layout.top;
    draw_logo_at(buffer, app, width, y, layout);
    y += layout.logo_h + 1;
    let mut tagline = Line::new();
    push_span(
        &mut tagline,
        "your assistant, on your machine",
        Style::new().fg(Role::Secondary),
    );
    draw_centered(buffer, width, y, &tagline, layout.status_max);
    y += 2;
    for line in &layout.status_lines {
        draw_centered(buffer, width, y, line, layout.status_max);
        y += 1;
    }
    if layout.show_action {
        y += 1;
        draw_action_row(buffer, app, width, y);
        y += 1;
    }
    if layout.notice_h == 1 {
        y += 1;
        let notice_x = (width.saturating_sub(layout.status_max)) / 2;
        draw_notice(buffer, app, notice_x, y, layout.status_max);
    }
}

fn draw_composer_block(buffer: &mut CellBuffer, app: &App, width: usize, layout: &StartLayout) {
    let mut y = layout.composer_y;
    let composer_x = centered_x(width, layout.composer_w);
    let mention_h = crate::ui::mention::mention_height(app);
    if mention_h > 0 && y > 0 {
        crate::ui::mention::render(
            buffer,
            app,
            composer_x,
            y.saturating_sub(mention_h),
            layout.composer_w,
            mention_h.min(y),
        );
    }
    draw_composer(
        buffer,
        app,
        composer_x,
        y,
        layout.composer_w,
        app.unicode,
        layout.composer_max_lines,
    );
    y += layout.composer_h + 1;
    let hint_w = layout.hints_total.min(width.saturating_sub(2));
    draw_hints(
        buffer,
        centered_x(width, hint_w),
        y,
        hint_w,
        &HINTS,
        HINT_GAP,
        false,
    );
}

fn hints_width(hints: &[(&str, &str)], gap: usize) -> usize {
    let items: usize = hints
        .iter()
        .map(|(key, label)| key.chars().count() + 1 + label.chars().count())
        .sum();
    items + gap * hints.len().saturating_sub(1)
}

fn draw_logo_at(buffer: &mut CellBuffer, app: &App, width: usize, y: usize, layout: &StartLayout) {
    let logo_x = centered_x(width, layout.logo_w);
    if layout.use_wordmark {
        draw_wordmark_only(
            buffer,
            logo_x,
            y,
            app.unicode,
            Style::new().fg(Role::Text),
            Style::new().fg(Role::Primary),
        );
    } else {
        draw_logo(
            buffer,
            logo_x,
            y,
            app.unicode,
            Style::new().fg(Role::Primary),
            Style::new().fg(Role::Text),
        );
    }
}

fn draw_action_row(buffer: &mut CellBuffer, app: &App, width: usize, y: usize) {
    let action_w = 22;
    let action_x = centered_x(width, action_w);
    draw_action_button(
        buffer,
        action_x,
        y,
        "start engine",
        app.focus == Focus::StartAction && !app.daemon_starting,
    );
}

fn draw_centered(buffer: &mut CellBuffer, width: usize, y: usize, line: &Line, max_width: usize) {
    let fitted = fit_line(line, max_width);
    let line_w = line_width(&fitted).min(max_width);
    let x = centered_x(width, line_w);
    draw_line(buffer, x, y, &fitted, line_w);
}

fn build_status_lines(app: &App, max_width: usize, compact: bool) -> Vec<Line> {
    let mut lines = daemon_lines(app, max_width);
    lines.extend(daemon_detail_lines(app, max_width, compact));
    lines.extend(provider_lines(app, max_width));
    lines.extend(spend_lines(app, max_width));
    lines.extend(channel_error_lines(app, max_width, compact));
    if compact && lines.len() > 5 {
        lines.truncate(5);
    }
    lines
}

fn daemon_lines(app: &App, max_width: usize) -> Vec<Line> {
    let mut line = Line::new();
    if let Some(status) = &app.status {
        let state = status.state.as_str();
        let glyph = daemon_glyph(state, app.unicode);
        let role = daemon_role(state);
        push_span(&mut line, format!("{glyph} "), Style::new().fg(role).bold());
        let text = if status.is_running() {
            format!(
                "daemon connected \u{00b7} hutch {}",
                env!("CARGO_PKG_VERSION")
            )
        } else {
            format!(
                "{} \u{00b7} hutch {}",
                status.word,
                env!("CARGO_PKG_VERSION")
            )
        };
        push_span(&mut line, text, Style::new().fg(Role::Text));
    } else {
        let glyph = daemon_glyph("unreachable", app.unicode);
        push_span(
            &mut line,
            format!("{glyph} "),
            Style::new().fg(Role::Error).bold(),
        );
        push_span(
            &mut line,
            "daemon unavailable",
            Style::new().fg(Role::Secondary),
        );
    }
    wrap_spans(&line, max_width)
}

fn daemon_detail_lines(app: &App, max_width: usize, compact: bool) -> Vec<Line> {
    if compact {
        return Vec::new();
    }
    let Some(status) = &app.status else {
        return Vec::new();
    };
    if status.is_running() || status.detail.trim().is_empty() {
        return Vec::new();
    }
    let mut detail = Line::new();
    push_span(
        &mut detail,
        status.detail.trim(),
        Style::new().fg(Role::Secondary),
    );
    wrap_spans(&detail, max_width).into_iter().take(2).collect()
}

fn provider_lines(app: &App, max_width: usize) -> Vec<Line> {
    let mut line = Line::new();
    push_span(
        &mut line,
        format!(
            "workspace {} \u{00b7} model {} \u{00b7} provider {}",
            app.workspace_label(),
            app.model_label(),
            app.provider_label()
        ),
        Style::new().fg(Role::Secondary),
    );
    wrap_spans(&line, max_width)
}

fn spend_lines(app: &App, max_width: usize) -> Vec<Line> {
    let mut line = Line::new();
    push_span(
        &mut line,
        format!("posture ask \u{00b7} {}", app.spend_label()),
        Style::new().fg(Role::Secondary),
    );
    wrap_spans(&line, max_width)
}

fn channel_error_lines(app: &App, max_width: usize, compact: bool) -> Vec<Line> {
    if app.channel_connected {
        return Vec::new();
    }
    let Some(error) = &app.channel_error else {
        return Vec::new();
    };
    let mut line = Line::new();
    push_span(
        &mut line,
        format!("channel: {error}"),
        Style::new().fg(Role::Secondary),
    );
    wrap_spans(&line, max_width)
        .into_iter()
        .take(if compact { 1 } else { 2 })
        .collect()
}

fn daemon_role(state: &str) -> Role {
    match state {
        "running" => Role::Success,
        "starting" | "stopping" | "cancelling" => Role::Primary,
        "stopped" => Role::Secondary,
        "crashed" | "unreachable" => Role::Error,
        _ => Role::Secondary,
    }
}
