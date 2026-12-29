use crate::app::App;
use crate::cell::{CellBuffer, Line, Style, draw_line, line_width, push_span, wrap_text};
use crate::theme::Role;
use crate::ui::components::{PanelStyle, draw_panel, fit_line};

#[allow(clippy::too_many_arguments)]
pub fn draw_header(
    buffer: &mut CellBuffer,
    app: &App,
    x: usize,
    y: usize,
    width: usize,
    title: &str,
    right: &str,
    subtitle: &str,
) -> usize {
    let usable = width.saturating_sub(2);
    let mut title_line = Line::new();
    push_span(
        &mut title_line,
        title.to_string(),
        Style::new().fg(Role::Text).bold(),
    );
    if !right.trim().is_empty() {
        let used = line_width(&title_line);
        if used + 2 + right.chars().count() <= usable {
            push_span(
                &mut title_line,
                " ".repeat(usable - used - right.chars().count()),
                Style::new(),
            );
            push_span(&mut title_line, right, Style::new().fg(Role::Secondary));
        } else {
            push_span(
                &mut title_line,
                format!("  {right}"),
                Style::new().fg(Role::Secondary),
            );
        }
    }
    let mut lines = vec![fit_line(&title_line, usable)];
    let wrapped = wrap_text(subtitle, usable, Style::new().fg(Role::Secondary));
    lines.extend(wrapped);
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
        draw_line(
            buffer,
            x + 1,
            y + 1 + index,
            &fit_line(line, usable),
            usable,
        );
    }
    height
}

pub fn settings_tabs(
    buffer: &mut CellBuffer,
    _app: &App,
    x: usize,
    y: usize,
    width: usize,
    active: usize,
) -> usize {
    if width < 20 || y >= buffer.height {
        return 0;
    }
    let mut line = Line::new();
    let names = [
        "General",
        "Models",
        "Providers",
        "Themes",
        "Policy",
        "Computer use",
    ];
    for (index, name) in names.iter().enumerate() {
        if index > 0 {
            push_span(&mut line, "  ", Style::new().fg(Role::Secondary));
        }
        let number = index + 1;
        if number == active {
            let style = Style::new().fg(Role::Text).bg(Role::Raised).bold();
            push_span(&mut line, format!("▸{number} {name}"), style);
        } else {
            push_span(
                &mut line,
                format!("{number} {name}"),
                Style::new().fg(Role::Secondary),
            );
        }
    }
    let right = "1-6 · tab next";
    let used = line_width(&line);
    if used + 2 + right.chars().count() <= width {
        push_span(
            &mut line,
            " ".repeat(width - used - right.chars().count()),
            Style::new(),
        );
        push_span(&mut line, right, Style::new().fg(Role::Tertiary));
    }
    draw_line(buffer, x, y, &fit_line(&line, width), width);
    1
}

pub fn keep_visible(start: usize, end: usize, height: usize) -> usize {
    if height == 0 {
        return 0;
    }
    let block_len = end.saturating_sub(start).saturating_add(1);
    if block_len >= height {
        return start;
    }
    let desired = end.saturating_add(1).saturating_sub(height);
    desired.min(start)
}

pub fn mark(selected: bool) -> &'static str {
    if selected { "> " } else { "  " }
}

pub fn row_style(selected: bool, panel: Role) -> Style {
    if selected {
        Style::new().fg(Role::Text).bg(Role::Selection).bold()
    } else {
        Style::new().fg(Role::Secondary).bg(panel)
    }
}

pub fn draw_window(
    buffer: &mut CellBuffer,
    x: usize,
    y: usize,
    width: usize,
    height: usize,
    lines: &[Line],
    start: usize,
) {
    for (offset, line) in lines.iter().skip(start).take(height).enumerate() {
        draw_line(buffer, x, y + offset, &fit_line(line, width), width);
    }
}

pub fn section_header(text: &str, width: usize) -> Line {
    let mut line = Line::new();
    push_span(
        &mut line,
        text.to_string(),
        Style::new().fg(Role::Tertiary).bold(),
    );
    fit_line(&line, width)
}

pub fn plain(text: impl Into<String>, style: Style) -> Line {
    let mut line = Line::new();
    push_span(&mut line, text.into(), style);
    line
}

pub fn wrapped(text: &str, style: Style, width: usize) -> Vec<Line> {
    wrap_text(text, width.max(1), style)
}

pub fn panel_heading(lines: &mut Vec<Line>, text: &str) {
    let mut line = Line::new();
    push_span(
        &mut line,
        text.to_string(),
        Style::new().fg(Role::Tertiary).bg(Role::Panel).bold(),
    );
    lines.push(line);
}

pub fn panel_wrapped(lines: &mut Vec<Line>, text: &str, role: Role, width: usize) {
    for line in wrap_text(text, width.max(1), Style::new().fg(role).bg(Role::Panel)) {
        lines.push(line);
    }
}
