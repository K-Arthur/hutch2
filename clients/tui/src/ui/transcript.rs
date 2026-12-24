use crate::app::{App, Focus};
use crate::cell::CellBuffer;
use crate::transcript::Item;

mod bounded;
mod draw;
mod folding;
mod messages;
mod parts;
mod render;
mod tool_lines;

pub use folding::{group_for_index, navigation_starts};
pub use render::{TranscriptView, render_view};

/// Lines of a block's text that do not fit in a viewport `viewport_h` rows
/// tall: how far Up and Down may scroll inside it.
pub fn block_scroll_range(
    app: &App,
    items: &[Item],
    index: usize,
    width: usize,
    viewport_h: usize,
) -> usize {
    parts::block_scroll_range(app, items, index, width, viewport_h)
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
    let last_tool = items
        .iter()
        .rposition(|item| matches!(item.kind, crate::transcript::ItemKind::Tool(_)));
    let transcribed_cost = app.transcribed_run_cost(false);
    render_transcript_with_meta(
        buffer,
        app,
        items,
        compact,
        x,
        y,
        width,
        height,
        last_tool,
        transcribed_cost,
    );
}

#[allow(clippy::too_many_arguments)]
pub fn render_transcript_with_meta(
    buffer: &mut CellBuffer,
    app: &App,
    items: &[Item],
    compact: bool,
    x: usize,
    y: usize,
    width: usize,
    height: usize,
    last_tool: Option<usize>,
    transcribed_cost: Option<f64>,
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
        last_tool,
        transcribed_cost,
    };
    render_view(buffer, app, &view, x, y, width, height);
}
