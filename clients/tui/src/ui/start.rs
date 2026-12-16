use crate::app::{App, Focus};
use crate::cell::{CellBuffer, Line, Style, draw_line, line_width, push_span, wrap_spans};
use crate::glyphs::daemon_glyph;
use crate::logo::{
    draw_logo, draw_wordmark_only, logo_height, logo_width, wordmark_height, wordmark_width,
};
use crate::theme::Role;
use crate::ui::components::{
    centered_x, composer_height, draw_action_button, draw_composer, draw_hints, draw_notice,
    fit_line,
};

const HINTS: [(&str, &str); 4] = [
    ("ctrl+k", "commands"),
    ("ctrl+p", "switch chat"),
    ("ctrl+shift+t", "theme"),
    ("ctrl+/", "help"),
];
const HINT_GAP: usize = 2;

struct StartLayout {
    status_max: usize,
    status_lines: Vec<Line>,
    use_wordmark: bool,
    logo_w: usize,
    logo_h: usize,
    show_action: bool,
    notice_h: usize,
    composer_w: usize,
    composer_h: usize,
    top: usize,
    hints_total: usize,
}

pub fn render(buffer: &mut CellBuffer, app: &App, width: usize, height: usize) {
    if width < 20 || height < 8 {
        return;
    }
    let layout = compute_layout(app, width, height);
    let mut y = layout.top;
    draw_logo_at(buffer, app, width, y, &layout);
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
        y += 1;
    }
    y += 1;
    let composer_x = centered_x(width, layout.composer_w);
    let mention_h = crate::ui::mention::mention_height(app);
    if mention_h > 0 && y > mention_h {
        crate::ui::mention::render(
            buffer,
            app,
            composer_x,
            y - mention_h,
            layout.composer_w,
            mention_h,
        );
    }
    draw_composer(buffer, app, composer_x, y, layout.composer_w, app.unicode);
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

fn compute_layout(app: &App, width: usize, height: usize) -> StartLayout {
    let compact = width < 100 || height < 30;
    let status_max =
        width
            .saturating_sub(4)
            .min(if compact { width.saturating_sub(4) } else { 88 });
    let status_lines = build_status_lines(app, status_max, compact);
    let use_wordmark = compact;
    let logo_w = if use_wordmark {
        wordmark_width(app.unicode)
    } else {
        logo_width(app.unicode)
    };
    let logo_h = if use_wordmark {
        wordmark_height(app.unicode)
    } else {
        logo_height(app.unicode)
    };
    let show_action = app
        .status
        .as_ref()
        .is_some_and(|status| status.needs_start())
        || app.daemon_starting;
    let notice_h = usize::from(app.notice.is_some());
    let composer_w = if compact {
        width.saturating_sub(4)
    } else {
        (width * 72 / 100).max(60).min(width.saturating_sub(4))
    };
    let composer_h = composer_height(app, composer_w);
    let hints_total = hints_width(&HINTS, HINT_GAP);
    let mut total = logo_h + 3 + status_lines.len();
    if show_action {
        total += 2;
    }
    if notice_h == 1 {
        total += 2;
    }
    total += 1 + composer_h + 2;
    let top = if total < height {
        (height - total) / 2
    } else {
        0
    };
    StartLayout {
        status_max,
        status_lines,
        use_wordmark,
        logo_w,
        logo_h,
        show_action,
        notice_h,
        composer_w,
        composer_h,
        top,
        hints_total,
    }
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
