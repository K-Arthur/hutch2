use std::collections::HashSet;

use serde_json::Value;

use crate::app::{App, Focus};
use crate::cell::{CellBuffer, Line, Style, draw_line, push_span};
use crate::model::RunSummary;
use crate::theme::Role;
use crate::transcript::Item;
use crate::ui::components::{PanelStyle, draw_panel, fit_line};

mod folding;
mod parts;

pub use folding::{group_for_index, navigation_starts};

pub fn block_content_len(app: &App, items: &[Item], index: usize, width: usize) -> usize {
    parts::block_line_count(app, items, index, width)
}

use folding::{DisplayItem, display_items};
use parts::{PanelBlock, build_panel};
pub struct TranscriptView<'a> {
    pub items: &'a [Item],
    pub collapsed: &'a HashSet<usize>,
    pub expanded: &'a HashSet<usize>,
    pub stream_focus: Option<usize>,
    pub focused: bool,
    pub inner_scroll: usize,
    pub run_state: &'a str,
    pub run: Option<&'a RunSummary>,
    pub records: &'a [Value],
    pub compact: bool,
}
struct BuiltBlock {
    panel: Option<PanelBlock>,
    header: Option<Line>,
    cards: Vec<PanelBlock>,
    focus_indices: Vec<usize>,
    height: usize,
}

#[allow(clippy::too_many_arguments)]
pub fn render_transcript(
    buffer: &mut CellBuffer,
    app: &App,
    items: &[Item],
    compact: bool,
    x: usize,
    y: usize,
    width: usize,
    height: usize,
) {
    let state = app
        .current_run
        .as_ref()
        .map(|run| run.state.as_str())
        .unwrap_or(if app.sending { "starting" } else { "completed" });
    let view = TranscriptView {
        items,
        collapsed: &app.collapsed,
        expanded: &app.compact_expanded,
        stream_focus: app.stream_focus,
        focused: app.focus == Focus::Stream,
        inner_scroll: app.work.t6.stream_inner_scroll,
        run_state: state,
        run: app.current_run.as_ref(),
        records: &app.records,
        compact,
    };
    render_view(buffer, app, &view, x, y, width, height);
}

pub fn render_view(
    buffer: &mut CellBuffer,
    app: &App,
    view: &TranscriptView<'_>,
    x: usize,
    y: usize,
    width: usize,
    height: usize,
) {
    if width < 4 || height == 0 {
        return;
    }
    if view.items.is_empty() {
        render_empty(buffer, app, x, y, width);
        return;
    }
    let terminal = crate::transcript::is_terminal_state(view.run_state);
    let built = build_blocks(app, view, width, terminal);
    let focus_block = view.stream_focus.and_then(|index| {
        built
            .iter()
            .position(|block| block.focus_indices.contains(&index))
    });
    let chosen = visible_indices(&built, height, focus_block);
    let bottom = y + height;
    let mut cursor = y;
    for index in chosen {
        if cursor >= bottom {
            break;
        }
        let block = &built[index];
        let remaining = bottom - cursor;
        if block.height > remaining && focus_block != Some(index) {
            break;
        }
        let height = block.height.min(remaining);
        draw_block(
            buffer,
            app,
            block,
            focus_block == Some(index) && view.focused,
            view.inner_scroll,
            x,
            cursor,
            width,
            height,
        );
        cursor += height;
    }
}

fn build_blocks(
    app: &App,
    view: &TranscriptView<'_>,
    width: usize,
    terminal: bool,
) -> Vec<BuiltBlock> {
    let mut blocks = Vec::new();
    for display in display_items(view.items, view.compact, terminal) {
        match display {
            DisplayItem::Single(index) => {
                if let Some(item) = view.items.get(index) {
                    let panel = build_panel(app, view, item, index, width);
                    let height = panel.height;
                    blocks.push(BuiltBlock {
                        panel: Some(panel),
                        header: None,
                        cards: Vec::new(),
                        focus_indices: vec![index],
                        height,
                    });
                }
            }
            DisplayItem::Group { key, members } => {
                let expanded = view.compact && view.expanded.contains(&key);
                let header =
                    folding::group_line(app, view, &members, expanded, width.saturating_sub(2));
                let mut cards = Vec::new();
                let mut height = 1;
                if expanded {
                    for &index in &members {
                        if let Some(item) = view.items.get(index) {
                            let card = build_panel(app, view, item, index, width);
                            height += card.height;
                            cards.push(card);
                        }
                    }
                }
                blocks.push(BuiltBlock {
                    panel: None,
                    header: Some(header),
                    cards,
                    focus_indices: members,
                    height,
                });
            }
        }
    }
    blocks
}

fn visible_indices(blocks: &[BuiltBlock], height: usize, focus: Option<usize>) -> Vec<usize> {
    let mut chosen = Vec::new();
    let mut used = 0usize;
    for (index, block) in blocks.iter().enumerate().rev() {
        if used + block.height > height {
            if focus == Some(index) {
                chosen.clear();
                chosen.push(index);
            }
            break;
        }
        used += block.height;
        chosen.push(index);
    }
    if let Some(selected) = focus
        && !chosen.contains(&selected)
    {
        chosen.clear();
        let mut top = height;
        for (index, block) in blocks.iter().enumerate().skip(selected) {
            if block.height > top {
                if chosen.is_empty() {
                    chosen.push(index);
                }
                break;
            }
            top = top.saturating_sub(block.height);
            chosen.push(index);
        }
    }
    chosen.sort_unstable();
    chosen
}

fn render_empty(buffer: &mut CellBuffer, app: &App, x: usize, y: usize, width: usize) {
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
fn draw_block(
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
