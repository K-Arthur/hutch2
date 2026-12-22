use serde_json::Value;

use crate::app::App;
use crate::cell::CellBuffer;
use crate::model::RunSummary;
use crate::transcript::{Item, ItemKind, ToolState, is_terminal_state};

use super::draw::{draw_block, render_empty};
use super::folding::group_line;
use super::parts::{PanelBlock, build_panel_bounded};

pub struct TranscriptView<'a> {
    pub items: &'a [Item],
    pub collapsed: &'a std::collections::HashSet<usize>,
    pub expanded: &'a std::collections::HashSet<usize>,
    pub stream_focus: Option<usize>,
    pub focused: bool,
    pub inner_scroll: usize,
    pub run_state: &'a str,
    pub run: Option<&'a RunSummary>,
    pub records: &'a [Value],
    pub compact: bool,
    pub last_tool: Option<usize>,
    pub transcribed_cost: Option<f64>,
}

pub(super) struct BuiltBlock {
    pub panel: Option<PanelBlock>,
    pub header: Option<super::draw::HeaderLine>,
    pub cards: Vec<PanelBlock>,
    pub focus_indices: Vec<usize>,
    pub height: usize,
}

impl BuiltBlock {
    pub(super) fn contains_focus(&self, focus: Option<usize>) -> bool {
        focus.is_some_and(|index| self.focus_indices.contains(&index))
    }
}

enum Span {
    Single(usize),
    Group { key: usize, members: Vec<usize> },
}

#[allow(clippy::too_many_arguments)]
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
    let terminal = is_terminal_state(view.run_state);
    let budget = height.saturating_add(view.inner_scroll).saturating_add(4);
    let blocks = select_blocks(app, view, width, height, terminal, budget);
    draw_chosen(buffer, app, view, &blocks, x, y, width, height);
}

fn select_blocks(
    app: &App,
    view: &TranscriptView<'_>,
    width: usize,
    height: usize,
    terminal: bool,
    budget: usize,
) -> Vec<BuiltBlock> {
    let focus = view.stream_focus.filter(|index| *index < view.items.len());
    let (mut chosen, overflow_focus) =
        tail_blocks(app, view, width, height, terminal, focus, budget);
    if overflow_focus {
        return chosen;
    }
    if let Some(index) = focus
        && !chosen.iter().any(|block| block.contains_focus(Some(index)))
    {
        return focus_blocks(app, view, index, width, height, terminal, budget);
    }
    chosen.reverse();
    chosen
}

fn tail_blocks(
    app: &App,
    view: &TranscriptView<'_>,
    width: usize,
    height: usize,
    terminal: bool,
    focus: Option<usize>,
    budget: usize,
) -> (Vec<BuiltBlock>, bool) {
    let mut cursor = view.items.len();
    let mut blocks_rev: Vec<BuiltBlock> = Vec::new();
    let mut used = 0usize;
    while cursor > 0 {
        let Some((start, span)) = span_backward(view, cursor, terminal) else {
            break;
        };
        cursor = start;
        let block = build_span(app, view, span, width, budget);
        let is_focus = block.contains_focus(focus);
        if used + block.height > height {
            if is_focus {
                return (vec![block], true);
            }
            break;
        }
        used += block.height;
        blocks_rev.push(block);
    }
    (blocks_rev, false)
}

fn focus_blocks(
    app: &App,
    view: &TranscriptView<'_>,
    index: usize,
    width: usize,
    height: usize,
    terminal: bool,
    budget: usize,
) -> Vec<BuiltBlock> {
    let (start, span) = span_containing(view, index, terminal);
    let block = build_span(app, view, span, width, budget);
    if block.height > height {
        return vec![block];
    }
    let mut top = height - block.height;
    let mut blocks = vec![block];
    let mut next = span_end_after(view, start, index, terminal);
    while next < view.items.len() {
        let Some((_start, span)) = span_forward(view, next, terminal) else {
            break;
        };
        let block = build_span(app, view, span, width, budget);
        if block.height > top {
            break;
        }
        top = top.saturating_sub(block.height);
        blocks.push(block);
        next = span_end_after_span(view, next, terminal);
    }
    blocks
}

fn span_forward(view: &TranscriptView<'_>, cursor: usize, terminal: bool) -> Option<(usize, Span)> {
    if cursor >= view.items.len() {
        return None;
    }
    if !view.compact || !foldable(view, cursor, terminal) {
        return Some((cursor, Span::Single(cursor)));
    }
    let mut end = cursor + 1;
    while end < view.items.len() && foldable(view, end, terminal) {
        end += 1;
    }
    let members: Vec<usize> = (cursor..end).collect();
    Some((
        cursor,
        Span::Group {
            key: cursor,
            members,
        },
    ))
}

fn span_backward(
    view: &TranscriptView<'_>,
    cursor: usize,
    terminal: bool,
) -> Option<(usize, Span)> {
    if cursor == 0 || cursor > view.items.len() {
        return None;
    }
    let index = cursor - 1;
    if !view.compact || !foldable(view, index, terminal) {
        return Some((index, Span::Single(index)));
    }
    let mut start = index;
    while start > 0 && foldable(view, start - 1, terminal) {
        start -= 1;
    }
    let members: Vec<usize> = (start..=index).collect();
    Some((
        start,
        Span::Group {
            key: start,
            members,
        },
    ))
}

fn span_containing(view: &TranscriptView<'_>, index: usize, terminal: bool) -> (usize, Span) {
    if !view.compact || !foldable(view, index, terminal) {
        return (index, Span::Single(index));
    }
    let mut start = index;
    while start > 0 && foldable(view, start - 1, terminal) {
        start -= 1;
    }
    let mut end = index + 1;
    while end < view.items.len() && foldable(view, end, terminal) {
        end += 1;
    }
    let members: Vec<usize> = (start..end).collect();
    (
        start,
        Span::Group {
            key: start,
            members,
        },
    )
}

fn span_end_after(view: &TranscriptView<'_>, start: usize, index: usize, terminal: bool) -> usize {
    if !view.compact || !foldable(view, index, terminal) {
        return start + 1;
    }
    let mut end = index + 1;
    while end < view.items.len() && foldable(view, end, terminal) {
        end += 1;
    }
    end
}

fn span_end_after_span(view: &TranscriptView<'_>, start: usize, terminal: bool) -> usize {
    match span_forward(view, start, terminal) {
        Some((_, Span::Single(_))) => start + 1,
        Some((_, Span::Group { members, .. })) => members
            .last()
            .copied()
            .map(|last| last + 1)
            .unwrap_or(start + 1),
        None => view.items.len(),
    }
}

fn foldable(view: &TranscriptView<'_>, index: usize, terminal: bool) -> bool {
    let Some(item) = view.items.get(index) else {
        return false;
    };
    matches!(&item.kind, ItemKind::Tool(tool) if tool.status == ToolState::Done)
        && (terminal || view.last_tool.is_some_and(|last| index < last))
}

fn build_span(
    app: &App,
    view: &TranscriptView<'_>,
    span: Span,
    width: usize,
    budget: usize,
) -> BuiltBlock {
    match span {
        Span::Single(index) => {
            let Some(item) = view.items.get(index) else {
                return BuiltBlock {
                    panel: None,
                    header: None,
                    cards: Vec::new(),
                    focus_indices: Vec::new(),
                    height: 0,
                };
            };
            let panel = build_panel_bounded(app, view, item, index, width, budget);
            let height = panel.height;
            BuiltBlock {
                panel: Some(panel),
                header: None,
                cards: Vec::new(),
                focus_indices: vec![index],
                height,
            }
        }
        Span::Group { key, members } => {
            let expanded = view.compact && view.expanded.contains(&key);
            let header = group_line(app, view, &members, expanded, width.saturating_sub(2));
            let mut cards = Vec::new();
            let mut height = 1;
            if expanded {
                for &index in &members {
                    if let Some(item) = view.items.get(index) {
                        let card = build_panel_bounded(app, view, item, index, width, budget);
                        height += card.height;
                        cards.push(card);
                    }
                }
            }
            BuiltBlock {
                panel: None,
                header: Some(header),
                cards,
                focus_indices: members,
                height,
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_chosen(
    buffer: &mut CellBuffer,
    app: &App,
    view: &TranscriptView<'_>,
    blocks: &[BuiltBlock],
    x: usize,
    y: usize,
    width: usize,
    height: usize,
) {
    let bottom = y + height;
    let mut cursor = y;
    for block in blocks {
        if cursor >= bottom {
            break;
        }
        let remaining = bottom - cursor;
        let is_focus = block.contains_focus(view.stream_focus);
        if block.height > remaining && !is_focus {
            break;
        }
        let block_height = block.height.min(remaining);
        draw_block(
            buffer,
            app,
            block,
            is_focus && view.focused,
            view.inner_scroll,
            x,
            cursor,
            width,
            block_height,
        );
        cursor += block_height;
    }
}
