use crate::app::App;
use crate::cell::{CellBuffer, Line, Style, draw_line, line_width, push_span};
use crate::keys::{GLOBAL_TITLE, KeySection, sections_for};
use crate::keys_extra::{HELP_LEFT_GRID, HELP_RIGHT_GRID};
use crate::theme::Role;
use crate::ui::components::{PanelStyle, centered_x, draw_panel, fit_line};

pub fn render(buffer: &mut CellBuffer, app: &App, width: usize, height: usize) {
    let box_w = width.saturating_sub(4).clamp(30, 86);
    let inner_w = box_w.saturating_sub(4);
    let mut sections = sections_for(app.screen, app.focus, app.current_chat_handoff().is_some());
    let show_grid = inner_w >= 64 && height >= 36;
    if !show_grid {
        // The compact page is already titled "Keyboard"; its section of keys
        // that work on every screen must not repeat that as a heading.
        if let Some(global) = sections
            .iter_mut()
            .find(|section| section.title == GLOBAL_TITLE)
        {
            global.title = "Anywhere";
        }
    }
    let mut lines = if show_grid {
        top_grid_lines(inner_w)
    } else {
        top_compact_lines(inner_w)
    };
    if inner_w >= 64 && sections.len() > 1 {
        lines.extend(flatten_sections(&sections[1..], inner_w));
        lines.push(Line::new());
        lines.extend(flatten_sections(&sections[..1], inner_w));
    } else {
        lines.extend(flatten_sections(&sections, inner_w));
    }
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

fn top_compact_lines(width: usize) -> Vec<Line> {
    let mut title = Line::new();
    push_span(&mut title, "Keyboard", Style::new().fg(Role::Text).bold());
    push_span(
        &mut title,
        "  current screen and global keys",
        Style::new().fg(Role::Tertiary),
    );
    vec![fit_line(&title, width), Line::new()]
}

fn top_grid_lines(width: usize) -> Vec<Line> {
    let mut lines = Vec::new();
    let mut title = Line::new();
    push_span(&mut title, "Keyboard", Style::new().fg(Role::Text).bold());
    lines.push(title);
    lines.push(Line::new());
    let col_w = width / 2;
    for (left, right) in HELP_LEFT_GRID.iter().zip(HELP_RIGHT_GRID.iter()) {
        let mut line = Line::new();
        push_grid_cell(&mut line, left.0, left.1, col_w);
        push_grid_cell(&mut line, right.0, right.1, width.saturating_sub(col_w));
        lines.push(fit_line(&line, width));
    }
    lines.push(Line::new());
    let mut approval = Line::new();
    push_span(
        &mut approval,
        "Approvals:  a approve once · c approve class (when offered) · d deny · v full record",
        Style::new().fg(Role::Warning),
    );
    lines.push(fit_line(&approval, width));
    let mut map = Line::new();
    push_span(
        &mut map,
        "Full map: TUI-KEYBOARD-AND-INTERACTION.md",
        Style::new().fg(Role::Tertiary),
    );
    lines.push(fit_line(&map, width));
    lines.push(Line::new());
    lines
}

fn push_grid_cell(line: &mut Line, key: &str, action: &str, col_w: usize) {
    let key_col = 14usize;
    push_span(
        line,
        key,
        Style::new().fg(Role::Text).bg(Role::Raised).bold(),
    );
    let pad = key_col.saturating_sub(key.chars().count()).max(1);
    push_span(line, " ".repeat(pad), Style::new().bg(Role::Panel));
    push_span(
        line,
        action,
        Style::new().fg(Role::Secondary).bg(Role::Panel),
    );
    let used = key.chars().count() + pad + action.chars().count();
    if used < col_w {
        push_span(line, " ".repeat(col_w - used), Style::new().bg(Role::Panel));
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
    push_span(
        &mut line,
        key.to_string(),
        Style::new().fg(Role::Text).bg(Role::Raised).bold(),
    );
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
