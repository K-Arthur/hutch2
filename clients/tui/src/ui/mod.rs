pub mod chat;
pub mod components;
pub mod first_run;
pub mod sidebar;
pub mod start;
pub mod transcript;

use crate::app::{App, Overlay, Screen};
use crate::cell::{CellBuffer, Line, Style, draw_line, line_width, push_span};
use crate::theme::Role;
use crate::ui::components::{PanelStyle, centered_x, draw_panel, fit_line};

pub fn render(app: &App, width: usize, height: usize) -> CellBuffer {
    let mut buffer = CellBuffer::new(width, height, Style::new());
    buffer.clear(Style::new().bg(Role::Ground));
    if width < 80 || height < 24 {
        draw_minimum_notice(&mut buffer, width, height);
        return buffer;
    }
    match app.screen {
        Screen::Start => start::render(&mut buffer, app, width, height),
        Screen::FirstRun => first_run::render(&mut buffer, app, width, height),
        Screen::Chat => chat::render(&mut buffer, app, width, height),
    }
    render_overlay(&mut buffer, app, width, height);
    buffer
}

fn draw_minimum_notice(buffer: &mut CellBuffer, width: usize, height: usize) {
    let mut line = Line::new();
    push_span(
        &mut line,
        format!("Hutch needs at least 80 by 24 cells (now {width} by {height})"),
        Style::new().fg(Role::Text),
    );
    let fitted = fit_line(&line, width.saturating_sub(2).max(1));
    let line_w = line_width(&fitted);
    draw_line(
        buffer,
        centered_x(width, line_w),
        height / 2,
        &fitted,
        line_w,
    );
}

fn render_overlay(buffer: &mut CellBuffer, app: &App, width: usize, height: usize) {
    match &app.overlay {
        Overlay::None => {}
        Overlay::Help => render_help(buffer, app, width, height),
        Overlay::Palette { filter, selected } => {
            render_palette(buffer, app, width, height, filter, *selected)
        }
        Overlay::Switcher { selected } => render_switcher(buffer, app, width, height, *selected),
    }
}

fn render_help(buffer: &mut CellBuffer, app: &App, width: usize, height: usize) {
    let entries: [(&str, &str); 17] = [
        ("ctrl+k", "open the command palette"),
        ("ctrl+p", "switch chat or bot"),
        ("ctrl+b", "toggle the sidebar"),
        ("ctrl+shift+t", "cycle theme"),
        ("ctrl+/", "toggle this help"),
        (
            "ctrl+c",
            "stop the run; second press with nothing running offers quit",
        ),
        ("esc", "back out one level; stop a running run"),
        ("enter", "send the composer message"),
        ("shift+enter", "start a new composer line"),
        ("ctrl+e", "expand the composer"),
        ("j / k", "move between blocks"),
        ("g / shift+g", "jump to newest / oldest block"),
        ("x", "collapse or expand the focused block"),
        ("s", "stop the focused run"),
        ("page up / page down", "page by blocks"),
        ("q", "quit from the palette or help overlay"),
        (
            "up / down",
            "recall earlier messages when the composer is empty",
        ),
    ];
    let box_w = width.saturating_sub(4).min(78);
    let visible = entries.len().min(height.saturating_sub(4));
    let box_h = visible + 2;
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
    for (index, (key, label)) in entries.iter().take(visible).enumerate() {
        draw_hint_line(
            buffer,
            app,
            x + 2,
            y + 1 + index,
            box_w.saturating_sub(4),
            key,
            label,
        );
    }
}

fn draw_hint_line(
    buffer: &mut CellBuffer,
    app: &App,
    x: usize,
    y: usize,
    width: usize,
    key: &str,
    label: &str,
) {
    let mut line = Line::new();
    push_span(
        &mut line,
        key,
        Style::new().fg(Role::Text).bg(Role::Raised).bold(),
    );
    push_span(&mut line, " ", Style::new().fg(Role::Secondary));
    push_span(&mut line, label, Style::new().fg(Role::Secondary));
    draw_line(buffer, x, y, &fit_line(&line, width), width);
    let _ = app;
}

fn render_palette(
    buffer: &mut CellBuffer,
    app: &App,
    width: usize,
    height: usize,
    filter: &str,
    selected: usize,
) {
    let entries = app.palette_entries(filter);
    let box_w = width.saturating_sub(4).min(56);
    let box_h = (entries.len() + 3).min(height.saturating_sub(2)).max(4);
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
    draw_palette_filter(buffer, x + 2, y + 1, box_w.saturating_sub(4), filter);
    let visible = box_h.saturating_sub(3);
    let start = selected.saturating_sub(visible.saturating_sub(1));
    for (offset, (label, _)) in entries.iter().skip(start).take(visible).enumerate() {
        let index = start + offset;
        let style = if index == selected {
            Style::new().fg(Role::Text).bg(Role::Selection).bold()
        } else {
            Style::new().fg(Role::Secondary).bg(Role::Panel)
        };
        let mut line = Line::new();
        push_span(&mut line, label.clone(), style);
        draw_line(
            buffer,
            x + 2,
            y + 2 + offset,
            &fit_line(&line, box_w.saturating_sub(4)),
            box_w.saturating_sub(4),
        );
    }
    if entries.is_empty() {
        let mut line = Line::new();
        push_span(&mut line, "no matches", Style::new().fg(Role::Secondary));
        draw_line(
            buffer,
            x + 2,
            y + 2,
            &fit_line(&line, box_w.saturating_sub(4)),
            box_w.saturating_sub(4),
        );
    }
}

fn draw_palette_filter(buffer: &mut CellBuffer, x: usize, y: usize, width: usize, filter: &str) {
    let mut filter_line = Line::new();
    push_span(
        &mut filter_line,
        "> ",
        Style::new().fg(Role::Primary).bold(),
    );
    push_span(
        &mut filter_line,
        if filter.is_empty() {
            "type to filter\u{2026}"
        } else {
            filter
        },
        Style::new().fg(Role::Secondary),
    );
    draw_line(buffer, x, y, &fit_line(&filter_line, width), width);
}

fn render_switcher(
    buffer: &mut CellBuffer,
    app: &App,
    width: usize,
    height: usize,
    selected: usize,
) {
    let entries = app.switcher_entries();
    let box_w = width.saturating_sub(4).min(52);
    let box_h = (entries.len() + 2).min(height.saturating_sub(2)).max(3);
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
    for (index, entry) in entries.iter().enumerate().take(box_h.saturating_sub(2)) {
        let style = if index == selected {
            Style::new().fg(Role::Text).bg(Role::Selection).bold()
        } else {
            Style::new().fg(Role::Secondary).bg(Role::Panel)
        };
        let mut line = Line::new();
        push_span(&mut line, entry.clone(), style);
        draw_line(
            buffer,
            x + 2,
            y + 1 + index,
            &fit_line(&line, box_w.saturating_sub(4)),
            box_w.saturating_sub(4),
        );
    }
}
