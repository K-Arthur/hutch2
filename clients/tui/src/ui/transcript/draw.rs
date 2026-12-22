use crate::app::App;
use crate::cell::{CellBuffer, Line, Style, draw_line, push_span};
use crate::theme::Role;
use crate::ui::components::{PanelStyle, draw_panel, fit_line};

use super::parts::PanelBlock;
use super::render::BuiltBlock;

pub(super) type HeaderLine = Line;

pub(super) fn render_empty(buffer: &mut CellBuffer, app: &App, x: usize, y: usize, width: usize) {
    let mut line = Line::new();
    push_span(
        &mut line,
        "No runs yet in the main chat. Type a message below and send it.",
        Style::new().fg(Role::Secondary),
    );
    let lines = crate::cell::wrap_spans(&line, width);
    for (index, line) in lines.iter().take(2).enumerate() {
        draw_line(buffer, x, y + index, line, width);
    }
    let _ = app;
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_block(
    buffer: &mut CellBuffer,
    app: &App,
    block: &BuiltBlock,
    focused: bool,
    inner_scroll: usize,
    x: usize,
    y: usize,
    width: usize,
    max_height: usize,
) {
    if max_height == 0 {
        return;
    }
    if let Some(panel) = &block.panel {
        draw_panel_block(
            buffer,
            app,
            panel,
            focused,
            inner_scroll,
            x,
            y,
            width,
            max_height,
        );
    } else if let Some(header) = &block.header {
        draw_group_block(
            buffer,
            app,
            header,
            &block.cards,
            focused,
            x,
            y,
            width,
            max_height,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_panel_block(
    buffer: &mut CellBuffer,
    app: &App,
    panel: &PanelBlock,
    focused: bool,
    inner_scroll: usize,
    x: usize,
    y: usize,
    width: usize,
    max_height: usize,
) {
    if panel.height == 1 {
        let bg = if focused {
            Role::Selection
        } else {
            Role::Panel
        };
        buffer.fill_rect(x, y, width, 1, ' ', Style::new().bg(bg));
        if let Some(line) = panel.content.first() {
            let styled = restyle_header(line, bg, focused);
            draw_line(
                buffer,
                x + 1,
                y,
                &fit_line(&styled, width.saturating_sub(2)),
                width.saturating_sub(2),
            );
        }
        return;
    }
    draw_panel(
        buffer,
        x,
        y,
        width,
        max_height,
        PanelStyle::new(
            panel.bg,
            if focused { Role::Focus } else { panel.border },
            app.unicode,
            focused || panel.pulse,
        ),
    );
    let limit = max_height.saturating_sub(2);
    let scroll = inner_scroll.min(panel.content.len().saturating_sub(limit));
    draw_panel_content(
        buffer,
        x + 2,
        y + 1,
        width.saturating_sub(4),
        &panel.content[scroll..],
        limit,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_group_block(
    buffer: &mut CellBuffer,
    app: &App,
    header: &Line,
    cards: &[PanelBlock],
    focused: bool,
    x: usize,
    y: usize,
    width: usize,
    max_height: usize,
) {
    let bg = if focused {
        Role::Selection
    } else {
        Role::Panel
    };
    buffer.fill_rect(x, y, width, 1, ' ', Style::new().bg(bg));
    let styled = restyle_header(header, bg, focused);
    draw_line(
        buffer,
        x + 1,
        y,
        &fit_line(&styled, width.saturating_sub(2)),
        width.saturating_sub(2),
    );
    if max_height <= 1 {
        return;
    }
    let mut cursor = y + 1;
    let bottom = y + max_height;
    for card in cards {
        if cursor >= bottom {
            break;
        }
        let height = card.height.min(bottom - cursor);
        draw_panel(
            buffer,
            x,
            cursor,
            width,
            height,
            PanelStyle::new(card.bg, card.border, app.unicode, card.pulse),
        );
        draw_panel_content(
            buffer,
            x + 2,
            cursor + 1,
            width.saturating_sub(4),
            &card.content,
            height.saturating_sub(2),
        );
        cursor += height;
    }
}

fn draw_panel_content(
    buffer: &mut CellBuffer,
    x: usize,
    y: usize,
    width: usize,
    lines: &[Line],
    limit: usize,
) {
    for (index, line) in lines.iter().take(limit).enumerate() {
        draw_line(buffer, x, y + index, &fit_line(line, width), width);
    }
}

fn restyle_header(line: &Line, bg: Role, focused: bool) -> Line {
    let mut out = Line::new();
    for span in line {
        let mut style = Style::new().fg(span.style.fg).bg(bg);
        if span.style.bold || focused {
            style = style.bold();
        }
        push_span(&mut out, span.text.clone(), style);
    }
    out
}
