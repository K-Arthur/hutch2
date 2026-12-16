use crate::app::App;
use crate::cell::{CellBuffer, Line, Style, draw_line, push_span};
use crate::input::{PaletteAction, palette_kind};
use crate::theme::Role;
use crate::ui::components::{PanelStyle, centered_x, draw_panel, fit_line};
use crate::ui::text::chips_line;

pub fn render(
    buffer: &mut CellBuffer,
    app: &App,
    width: usize,
    height: usize,
    filter: &str,
    selected: usize,
) {
    let entries = app.palette_entries(filter);
    let box_w = width.saturating_sub(4).clamp(30, 62);
    let box_h = (entries.len() + 4).min(height.saturating_sub(2)).max(5);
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
    draw_filter(buffer, app, x + 2, y + 1, inner_w, filter);
    let content_h = box_h.saturating_sub(4);
    let max_index = entries.len().saturating_sub(1);
    let target = selected.min(max_index);
    let start = (target + 1).saturating_sub(content_h);
    if entries.is_empty() {
        draw_empty(buffer, x + 2, y + 2, inner_w);
    } else {
        draw_entries(
            buffer,
            x + 2,
            y + 2,
            inner_w,
            content_h,
            &entries,
            start,
            target,
        );
    }
    let hints = [("j/k", "move"), ("enter", "choose"), ("esc", "close")];
    let line = chips_line(inner_w, &hints, &[false; 3]);
    draw_line(
        buffer,
        x + 2,
        y + box_h - 2,
        &fit_line(&line, inner_w),
        inner_w,
    );
}

fn draw_filter(buffer: &mut CellBuffer, app: &App, x: usize, y: usize, width: usize, filter: &str) {
    let mut line = Line::new();
    push_span(&mut line, "> ", Style::new().fg(Role::Primary).bold());
    push_span(&mut line, filter.to_string(), Style::new().fg(Role::Text));
    let cursor = if app.unicode { "▌" } else { "|" };
    push_span(&mut line, cursor, Style::new().fg(Role::Focus).bold());
    draw_line(buffer, x, y, &fit_line(&line, width), width);
}

fn draw_empty(buffer: &mut CellBuffer, x: usize, y: usize, width: usize) {
    let mut line = Line::new();
    push_span(&mut line, "no matches", Style::new().fg(Role::Secondary));
    draw_line(buffer, x, y, &fit_line(&line, width), width);
}

#[allow(clippy::too_many_arguments)]
fn draw_entries(
    buffer: &mut CellBuffer,
    x: usize,
    y: usize,
    width: usize,
    height: usize,
    entries: &[(String, PaletteAction)],
    start: usize,
    selected: usize,
) {
    for (offset, (label, action)) in entries.iter().skip(start).take(height).enumerate() {
        let index = start + offset;
        let selected_row = index == selected;
        let base = if selected_row {
            Style::new().fg(Role::Text).bg(Role::Selection).bold()
        } else {
            Style::new().fg(Role::Secondary).bg(Role::Panel)
        };
        let kind = palette_kind(action);
        let kind_fg = match (selected_row, kind) {
            (true, _) => Role::Primary,
            (false, "command") => Role::Focus,
            (false, "bot") => Role::Primary,
            (false, "chat") => Role::Secondary,
            _ => Role::Tertiary,
        };
        let kind_style = if selected_row {
            Style::new().fg(kind_fg).bg(Role::Selection).bold()
        } else {
            Style::new().fg(kind_fg).bg(Role::Panel)
        };
        let mut line = Line::new();
        let kind_pad = format!("{kind:<8}");
        push_span(&mut line, kind_pad, kind_style);
        push_span(&mut line, label.clone(), base);
        draw_line(buffer, x, y + offset, &fit_line(&line, width), width);
    }
}
