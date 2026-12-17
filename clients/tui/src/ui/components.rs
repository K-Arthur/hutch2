use crate::app::App;
use crate::cell::{CellBuffer, Line, Style, draw_line, line_width, push_span};
use crate::theme::Role;

pub fn key_chip(buffer: &mut CellBuffer, x: usize, y: usize, key: &str, warning: bool) -> usize {
    let style = if warning {
        Style::new().fg(Role::Warning).bg(Role::Raised).bold()
    } else {
        Style::new().fg(Role::Text).bg(Role::Raised).bold()
    };
    buffer.put_text(x, y, key, style, usize::MAX)
}

pub fn draw_hints(
    buffer: &mut CellBuffer,
    x: usize,
    y: usize,
    max_width: usize,
    hints: &[(&str, &str)],
    gap: usize,
    warning_last: bool,
) -> usize {
    let mut used = 0usize;
    for (index, (key, label)) in hints.iter().enumerate() {
        let width = key.chars().count() + 1 + label.chars().count();
        let extra = if index == 0 { 0 } else { gap };
        if used + extra + width > max_width {
            break;
        }
        let cursor = x + used + extra;
        let warning = warning_last && index + 1 == hints.len();
        let after = key_chip(buffer, cursor, y, key, warning);
        let label_style = if warning {
            Style::new().fg(Role::Warning)
        } else {
            Style::new().fg(Role::Secondary)
        };
        buffer.put_text(
            after + 1,
            y,
            label,
            label_style,
            max_width.saturating_sub(used + extra),
        );
        used += extra + width;
    }
    used
}

#[derive(Clone, Copy, Debug)]
pub struct PanelStyle {
    pub bg: Role,
    pub border: Role,
    pub unicode: bool,
    pub bold: bool,
}

impl PanelStyle {
    pub const fn new(bg: Role, border: Role, unicode: bool, bold: bool) -> Self {
        Self {
            bg,
            border,
            unicode,
            bold,
        }
    }
}

pub fn draw_panel(
    buffer: &mut CellBuffer,
    x: usize,
    y: usize,
    width: usize,
    height: usize,
    panel: PanelStyle,
) {
    if width < 2 || height < 2 || x >= buffer.width || y >= buffer.height {
        return;
    }
    let width = width.min(buffer.width - x);
    let height = height.min(buffer.height - y);
    buffer.fill_rect(x, y, width, height, ' ', Style::new().bg(panel.bg));
    let mut style = Style::new().fg(panel.border).bg(panel.bg);
    if panel.bold {
        style = style.bold();
    }
    buffer.draw_box(x, y, width, height, style, panel.unicode);
}

pub fn fit_line(line: &Line, width: usize) -> Line {
    if width == 0 {
        return Vec::new();
    }
    if line_width(line) <= width {
        return line.clone();
    }
    let mut out = Line::new();
    let mut used = 0usize;
    let limit = width.saturating_sub(1);
    for span in line {
        let mut text = String::new();
        for ch in span.text.chars() {
            if used >= limit {
                break;
            }
            text.push(ch);
            used += 1;
        }
        push_span(&mut out, text, span.style);
        if used >= limit {
            break;
        }
    }
    let style = line.last().map(|span| span.style).unwrap_or_default();
    push_span(&mut out, "\u{2026}", style);
    out
}

pub fn draw_notice(buffer: &mut CellBuffer, app: &App, x: usize, y: usize, width: usize) -> bool {
    let Some(notice) = &app.notice else {
        return false;
    };
    let mut line = Line::new();
    push_span(&mut line, "! ", Style::new().fg(Role::Warning).bold());
    push_span(&mut line, notice.clone(), Style::new().fg(Role::Secondary));
    draw_line(buffer, x, y, &fit_line(&line, width), width);
    true
}

pub fn draw_action_button(
    buffer: &mut CellBuffer,
    x: usize,
    y: usize,
    label: &str,
    focused: bool,
) -> usize {
    let bg = if focused {
        Role::Selection
    } else {
        Role::Panel
    };
    let fg = if focused {
        Role::Focus
    } else {
        Role::Secondary
    };
    let mut line = Line::new();
    push_span(
        &mut line,
        "enter ",
        Style::new().fg(Role::Text).bg(Role::Raised).bold(),
    );
    push_span(&mut line, label, Style::new().fg(fg).bg(bg).bold());
    let width = line_width(&line) + 4;
    draw_panel(buffer, x, y, width, 1, PanelStyle::new(bg, bg, true, false));
    draw_line(buffer, x + 2, y, &line, width.saturating_sub(4));
    width
}

pub fn centered_x(container_width: usize, content_width: usize) -> usize {
    container_width.saturating_sub(content_width) / 2
}
