use crate::app::App;
use crate::cell::{CellBuffer, Line, Style, draw_line, line_width, push_span};
use crate::keys::{KeySection, sections_for};
use crate::theme::Role;
use crate::ui::components::{PanelStyle, centered_x, draw_panel, fit_line};

pub fn render(buffer: &mut CellBuffer, app: &App, width: usize, height: usize) {
    let box_w = width.saturating_sub(4).clamp(30, 84);
    let sections = sections_for(app.screen, app.focus, app.current_chat_handoff().is_some());
    let lines = flatten_sections(&sections, box_w.saturating_sub(4));
    let box_h = (lines.len() + 2).min(height.saturating_sub(2)).max(4);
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
    let inner_h = box_h.saturating_sub(2);
    let max_start = lines.len().saturating_sub(inner_h);
    let start = app.work.help_scroll.min(max_start);
    for (offset, line) in lines.iter().skip(start).take(inner_h).enumerate() {
        draw_line(
            buffer,
            x + 2,
            y + 1 + offset,
            &fit_line(line, inner_w),
            inner_w,
        );
    }
}

fn flatten_sections(sections: &[KeySection], width: usize) -> Vec<Line> {
    let mut lines = Vec::new();
    let key_width = width.clamp(16, 26);
    for (index, section) in sections.iter().enumerate() {
        let mut heading = Line::new();
        push_span(
            &mut heading,
            section.title.to_string(),
            Style::new().fg(Role::Text).bold(),
        );
        lines.push(fit_line(&heading, width));
        for entry in section.entries {
            lines.push(entry_line(entry.key, entry.action, key_width, width));
        }
        if index + 1 < sections.len() {
            lines.push(Line::new());
        }
    }
    lines
}

fn entry_line(key: &str, action: &str, key_width: usize, width: usize) -> Line {
    let mut line = Line::new();
    push_span(&mut line, key.to_string(), Style::new().fg(Role::Secondary));
    let used = line_width(&line);
    let padding = key_width.saturating_sub(used).max(1);
    push_span(
        &mut line,
        " ".repeat(padding),
        Style::new().fg(Role::Secondary),
    );
    push_span(
        &mut line,
        action.to_string(),
        Style::new().fg(Role::Secondary),
    );
    fit_line(&line, width)
}
