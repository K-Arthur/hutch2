use crate::app::App;
use crate::cell::{CellBuffer, Line, Span, Style, draw_line, push_span};
use crate::glyphs::{bot_rail, user_rail};
use crate::theme::Role;
use crate::ui::components::{PanelStyle, draw_panel, fit_line};

use super::parts::{Look, PanelBlock};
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
    match panel.look {
        Look::Boxed => draw_boxed(
            buffer,
            app,
            panel,
            focused,
            inner_scroll,
            (x, y, width),
            max_height,
        ),
        Look::BotCard => {
            let rows = max_height.min(panel.height);
            let fg = if focused { Role::Focus } else { Role::Tertiary };
            buffer.fill_rect(x, y, 2, rows, ' ', Style::new().bg(Role::Panel));
            draw_rail(buffer, app, panel.look, (x, y), rows, fg, Role::Panel);
            draw_boxed(
                buffer,
                app,
                panel,
                focused,
                inner_scroll,
                (x + 2, y, width.saturating_sub(2)),
                max_height,
            );
        }
        Look::YourMessage | Look::BotWork => {
            draw_railed(
                buffer,
                app,
                panel,
                focused,
                inner_scroll,
                (x, y, width),
                max_height,
            );
        }
    }
}

fn draw_boxed(
    buffer: &mut CellBuffer,
    app: &App,
    panel: &PanelBlock,
    focused: bool,
    inner_scroll: usize,
    (x, y, width): (usize, usize, usize),
    max_height: usize,
) {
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

/// Your message and the bot's reply: a rail in the left column, the text two
/// cells in, no outline.
fn draw_railed(
    buffer: &mut CellBuffer,
    app: &App,
    panel: &PanelBlock,
    focused: bool,
    inner_scroll: usize,
    (x, y, width): (usize, usize, usize),
    max_height: usize,
) {
    let rows = max_height.min(panel.height);
    if rows == 0 {
        return;
    }
    let fill = if focused { Role::Selection } else { panel.bg };
    // A focused rail is the Focus colour on a Panel cell, not on the Selection
    // fill: Focus on Panel is on the contrast bar for every theme, while Focus
    // on Selection is 2.74 : 1 in Nord.
    let (rail, rail_bg) = match (focused, panel.look) {
        (true, _) => (Role::Focus, Role::Panel),
        (false, Look::YourMessage) => (Role::Primary, fill),
        (false, _) => (Role::Tertiary, fill),
    };
    buffer.fill_rect(x, y, width, rows, ' ', Style::new().bg(fill));
    draw_rail(buffer, app, panel.look, (x, y), rows, rail, rail_bg);
    let scroll = inner_scroll.min(panel.content.len().saturating_sub(rows));
    let text_width = width.saturating_sub(3);
    // A focused one-line message has no outline to show it, so its text goes
    // bold, as it did before the rails.
    let bold = focused && panel.height == 1;
    for (offset, line) in panel.content[scroll..].iter().take(rows).enumerate() {
        let on_fill = on_fill(line, fill, bold);
        draw_line(
            buffer,
            x + 2,
            y + offset,
            &fit_line(&on_fill, text_width),
            text_width,
        );
    }
}

/// One rail glyph per row. Your rail is heavy and bold so it reads without
/// colour; the bot's is thin.
fn draw_rail(
    buffer: &mut CellBuffer,
    app: &App,
    look: Look,
    (x, y): (usize, usize),
    rows: usize,
    fg: Role,
    bg: Role,
) {
    let (glyph, bold) = match look {
        Look::YourMessage => (user_rail(app.unicode), true),
        _ => (bot_rail(app.unicode), false),
    };
    let style = Style::new().fg(fg).bg(bg).bold_if(bold);
    for row in 0..rows {
        buffer.set(x, y + row, glyph, style);
    }
}

/// Give spans that kept the default background the block's fill, so text sits
/// on Raised or Panel and not on the page. Spans with their own background
/// (the bot badge) keep it. `bold` makes every span bold.
fn on_fill(line: &Line, fill: Role, bold: bool) -> Line {
    line.iter()
        .map(|span| {
            let mut style = span.style;
            if style.bg == Role::Ground && style.bg_rgb.is_none() {
                style.bg = fill;
            }
            style.bold |= bold;
            Span::new(span.text.clone(), style)
        })
        .collect()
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
    let (rail, rail_bg) = if focused {
        (Role::Focus, Role::Panel)
    } else {
        (Role::Tertiary, bg)
    };
    buffer.fill_rect(x, y, width, 1, ' ', Style::new().bg(bg));
    draw_rail(buffer, app, Look::BotCard, (x, y), 1, rail, rail_bg);
    let styled = restyle_header(header, bg, focused);
    // Same width the line was built for, so it keeps its words; the rail and
    // its space take the place of the old one-cell margin on each side.
    let text_width = width.saturating_sub(2);
    draw_line(buffer, x + 2, y, &fit_line(&styled, text_width), text_width);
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
        draw_panel_block(buffer, app, card, false, 0, x, cursor, width, height);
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
