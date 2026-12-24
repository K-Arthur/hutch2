use crate::app::App;
use crate::app::engine::ENGINE_ACTIONS;
use crate::cell::{CellBuffer, Line, Style, draw_line, push_span, wrap_spans, wrap_text};
use crate::theme::Role;
use crate::ui::components::{PanelStyle, centered_x, draw_panel, fit_line};
use crate::ui::text::chips_line;

pub fn render(buffer: &mut CellBuffer, app: &App, width: usize, height: usize, selected: usize) {
    let box_w = width.saturating_sub(4).clamp(40, 92);
    let box_h = height.saturating_sub(2).clamp(10, 32);
    let x = centered_x(width, box_w);
    let y = centered_x(height, box_h);
    draw_panel(
        buffer,
        x,
        y,
        box_w,
        box_h,
        PanelStyle::new(Role::Panel, Role::Focus, app.unicode, true),
    );
    let inner_w = box_w.saturating_sub(4);
    draw_title(buffer, x + 2, y + 1, inner_w);
    let list_end = draw_actions(buffer, app, x + 2, y + 3, inner_w, selected);
    let detail_y = list_end + 1;
    let footer_y = y + box_h - 2;
    if detail_y < footer_y {
        draw_diagnostics(buffer, app, x + 2, detail_y, inner_w, footer_y - detail_y);
    }
    draw_footer(buffer, x + 2, footer_y, inner_w);
}

fn draw_title(buffer: &mut CellBuffer, x: usize, y: usize, width: usize) {
    let mut title = Line::new();
    push_span(
        &mut title,
        "Engine · start, stop, restart and diagnostics",
        Style::new().fg(Role::Text).bold(),
    );
    draw_line(buffer, x, y, &fit_line(&title, width), width);
}

fn draw_actions(
    buffer: &mut CellBuffer,
    app: &App,
    x: usize,
    start_y: usize,
    width: usize,
    selected: usize,
) -> usize {
    let target = selected.min(ENGINE_ACTIONS.len() - 1);
    let mut y = start_y;
    for (index, (name, description)) in ENGINE_ACTIONS.iter().enumerate() {
        if y >= buffer.height {
            break;
        }
        let active = index == target;
        let enabled = app.engine_action_enabled(index);
        let bg = if active { Role::Selection } else { Role::Panel };
        let fg = if enabled { Role::Text } else { Role::Tertiary };
        let mut line = Line::new();
        push_span(
            &mut line,
            if active { "> " } else { "  " }.to_string(),
            Style::new().fg(Role::Primary).bg(bg).bold(),
        );
        push_span(
            &mut line,
            format!("{name:<8}"),
            Style::new().fg(fg).bg(bg).bold(),
        );
        let text = if enabled {
            format!("· {description}")
        } else {
            "· unavailable in the current state".to_string()
        };
        push_span(&mut line, text, Style::new().fg(Role::Secondary).bg(bg));
        buffer.fill_rect(x, y, width, 1, ' ', Style::new().bg(bg));
        draw_line(buffer, x, y, &fit_line(&line, width), width);
        y += 1;
    }
    y
}

fn draw_diagnostics(
    buffer: &mut CellBuffer,
    app: &App,
    x: usize,
    y: usize,
    width: usize,
    height: usize,
) {
    if height < 2 {
        return;
    }
    let mut heading = Line::new();
    push_span(
        &mut heading,
        "DIAGNOSTICS · GET /v1/daemon/status",
        Style::new().fg(Role::Tertiary).bold(),
    );
    draw_line(buffer, x, y, &fit_line(&heading, width), width);
    let lines = diagnostic_lines(app, width);
    for (offset, line) in lines.iter().take(height - 1).enumerate() {
        draw_line(buffer, x, y + 1 + offset, &fit_line(line, width), width);
    }
}

fn draw_footer(buffer: &mut CellBuffer, x: usize, y: usize, width: usize) {
    let hints = [
        ("↑↓", "move"),
        ("enter", "run"),
        ("r", "refresh"),
        ("esc", "close"),
    ];
    let flags = [false; 4];
    let footer = chips_line(width, &hints, &flags);
    draw_line(buffer, x, y, &fit_line(&footer, width), width);
}

fn diagnostic_lines(app: &App, width: usize) -> Vec<Line> {
    let mut lines = Vec::new();
    let Some(status) = &app.status else {
        let text = match &app.channel_error {
            Some(error) => format!("daemon status unavailable: {error}"),
            None => "daemon status has not been read yet".to_string(),
        };
        lines.extend(wrap_text(
            &text,
            width.max(1),
            Style::new().fg(Role::Warning),
        ));
        return lines;
    };
    status_lines(status, width, &mut lines);
    failure_lines(status, width, &mut lines);
    lines
}

fn status_lines(status: &crate::model::DaemonStatus, width: usize, lines: &mut Vec<Line>) {
    let role = if status.is_running() {
        Role::Success
    } else if status.needs_start() || status.is_crashed() {
        Role::Error
    } else {
        Role::Warning
    };
    let heading = field_line(
        "state",
        &format!(
            "{} · {} · intended {}",
            status.state, status.word, status.intended
        ),
        role,
    );
    lines.extend(wrap_spans(&heading, width.max(1)));
    lines.extend(wrap_text(
        &format!("detail: {}", status.detail),
        width.max(1),
        Style::new().fg(Role::Secondary),
    ));
    let pid = status
        .pid
        .map(|pid| pid.to_string())
        .unwrap_or_else(|| "not recorded".to_string());
    let log_path = if status.log_path.trim().is_empty() {
        "not recorded"
    } else {
        status.log_path.trim()
    };
    lines.extend(wrap_text(
        &format!(
            "pid {pid} · restarts {} · log {log_path}",
            status.restart_count
        ),
        width.max(1),
        Style::new().fg(Role::Secondary),
    ));
}

fn failure_lines(status: &crate::model::DaemonStatus, width: usize, lines: &mut Vec<Line>) {
    let Some(failure) = &status.failure else {
        lines.push(field_line("failure", "none recorded", Role::Secondary));
        return;
    };
    lines.extend(wrap_text(
        &format!(
            "failure {} · {} · at {}",
            failure.kind, failure.message, failure.at
        ),
        width.max(1),
        Style::new().fg(Role::Warning),
    ));
    for tail in failure.log_tail.iter().rev().take(5).rev() {
        lines.extend(wrap_text(
            &format!("  {tail}"),
            width.max(1),
            Style::new().fg(Role::Tertiary),
        ));
    }
}

fn field_line(label: &str, value: &str, role: Role) -> Line {
    let mut line = Line::new();
    push_span(
        &mut line,
        format!("{label}: "),
        Style::new().fg(Role::Tertiary).bold(),
    );
    push_span(&mut line, value.to_string(), Style::new().fg(role));
    line
}
