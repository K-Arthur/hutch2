use super::tool_lines::tool_lines;
use crate::app::App;
use crate::cell::{Line, Style, push_span};
use crate::theme::Role;
use crate::transcript::{Item, ItemKind};
use crate::ui::approval::{approval_lines, batch_lines};

use super::TranscriptView;
use super::messages::{assistant_block, outgoing_lines, user_lines};

/// How a block is drawn. Your message and the bot's work are told apart by
/// shape (heavy rail against thin rail), label and position, not by the fill
/// alone, which is only 1.05 to 1.40 : 1 between the two across the themes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Look {
    /// An outlined card: approvals, questions, system notes.
    Boxed,
    /// Your message: heavy Primary rail, a prompt, Raised fill, no outline.
    YourMessage,
    /// The bot's reply: indented behind a thin Tertiary rail, no outline.
    BotWork,
    /// A tool call: keeps its card, indented behind the same thin rail.
    BotCard,
}

impl Look {
    fn of(kind: &ItemKind) -> Self {
        match kind {
            ItemKind::User(_) | ItemKind::Outgoing(_) => Look::YourMessage,
            ItemKind::Assistant(_) => Look::BotWork,
            ItemKind::Tool(_) => Look::BotCard,
            _ => Look::Boxed,
        }
    }

    /// Columns the block takes beside its text: border and padding, or rail
    /// and padding.
    fn inner_trim(self) -> usize {
        match self {
            Look::Boxed => 4,
            Look::YourMessage | Look::BotWork => 3,
            Look::BotCard => 6,
        }
    }

    /// Drawn without an outline, so it is as tall as its text.
    pub(super) fn is_railed(self) -> bool {
        matches!(self, Look::YourMessage | Look::BotWork)
    }
}

pub(super) struct PanelBlock {
    pub content: Vec<Line>,
    pub height: usize,
    pub bg: Role,
    pub border: Role,
    pub pulse: bool,
    pub look: Look,
}

/// How many lines of a block's text cannot be seen in a viewport `viewport_h`
/// rows tall, so how far Up and Down can scroll it. A boxed block loses two
/// rows to its border; a railed one has none, so it scrolls two lines less.
pub(super) fn block_scroll_range(
    app: &App,
    items: &[Item],
    index: usize,
    width: usize,
    viewport_h: usize,
) -> usize {
    let Some(item) = items.get(index) else {
        return 0;
    };
    let view = TranscriptView {
        items,
        collapsed: &app.collapsed,
        expanded: &app.compact_expanded,
        stream_focus: Some(index),
        focused: true,
        inner_scroll: 0,
        run_state: app
            .current_run
            .as_ref()
            .map(|r| r.state.as_str())
            .unwrap_or("completed"),
        run: app.current_run.as_ref(),
        records: &app.records,
        compact: app.compact_density(),
        last_tool: None,
        transcribed_cost: None,
    };
    let panel = build_panel(app, &view, item, index, width);
    let border = if panel.look.is_railed() { 0 } else { 2 };
    let rows = viewport_h.saturating_sub(border);
    if rows == 0 {
        return 0;
    }
    panel.content.len().saturating_sub(rows)
}

pub(super) fn build_panel(
    app: &App,
    view: &TranscriptView<'_>,
    item: &Item,
    index: usize,
    width: usize,
) -> PanelBlock {
    build_panel_inner(app, view, item, index, width, None)
}

pub(super) fn build_panel_bounded(
    app: &App,
    view: &TranscriptView<'_>,
    item: &Item,
    index: usize,
    width: usize,
    max_lines: usize,
) -> PanelBlock {
    build_panel_inner(app, view, item, index, width, Some(max_lines))
}

fn build_panel_inner(
    app: &App,
    view: &TranscriptView<'_>,
    item: &Item,
    index: usize,
    width: usize,
    max_body_lines: Option<usize>,
) -> PanelBlock {
    let look = Look::of(&item.kind);
    let inner_width = width.saturating_sub(look.inner_trim()).max(2);
    let compact_expanded = view.compact && view.expanded.contains(&index);
    let collapsed = !view.compact && view.collapsed.contains(&index);
    let (mut content, bg, border, pulse) = item_panel(
        app,
        view,
        item,
        inner_width,
        compact_expanded,
        max_body_lines,
    );
    let preserve = matches!(item.kind, ItemKind::Approval(_) | ItemKind::Batch(_));
    if !preserve && collapsed {
        trim_block(&mut content);
    }
    let compact_message = view.compact
        && !compact_expanded
        && matches!(
            item.kind,
            ItemKind::User(_) | ItemKind::Outgoing(_) | ItemKind::Assistant(_)
        );
    let height = if compact_message {
        content.truncate(1);
        usize::from(!content.is_empty())
    } else if look.is_railed() {
        content.len().max(1)
    } else {
        content.len() + 2
    };
    PanelBlock {
        content,
        height,
        bg,
        border,
        pulse,
        look,
    }
}

fn item_panel(
    app: &App,
    view: &TranscriptView<'_>,
    item: &Item,
    inner_width: usize,
    compact_expanded: bool,
    max_body_lines: Option<usize>,
) -> (Vec<Line>, Role, Role, bool) {
    let compact = view.compact && !compact_expanded;
    match &item.kind {
        ItemKind::User(text) => {
            // No run yet, and one is being asked for: the message is on its way.
            let label = (view.run.is_none() && view.run_state == "starting")
                .then_some(("sending", Role::Secondary));
            let time = item.time.as_deref();
            let lines = user_lines(app, text, time, label, inner_width, compact, max_body_lines);
            (lines, Role::Raised, Role::Tertiary, false)
        }
        ItemKind::Outgoing(out) => {
            let lines = outgoing_lines(app, out, inner_width, compact, max_body_lines);
            (lines, Role::Raised, Role::Tertiary, false)
        }
        ItemKind::Assistant(text) => {
            let (lines, bg, border) = assistant_block(
                app,
                view,
                text,
                item.time.as_deref(),
                inner_width,
                compact,
                max_body_lines,
            );
            (lines, bg, border, false)
        }
        _ => other_panel(app, item, inner_width),
    }
}

fn other_panel(app: &App, item: &Item, inner_width: usize) -> (Vec<Line>, Role, Role, bool) {
    match &item.kind {
        ItemKind::Tool(tool) => (
            tool_lines(app, tool, inner_width),
            Role::Panel,
            Role::Tertiary,
            false,
        ),
        ItemKind::System(kind) => (
            system_lines(kind, inner_width),
            Role::Panel,
            Role::Warning,
            false,
        ),
        ItemKind::Approval(id) => approval_panel(app, id, inner_width),
        ItemKind::Batch(ids) => (
            batch_lines(app, ids, inner_width),
            Role::Panel,
            Role::Warning,
            false,
        ),
        ItemKind::Question(q) => (
            crate::ui::question::question_lines(app, q, inner_width),
            Role::Panel,
            Role::Focus,
            false,
        ),
        ItemKind::QuestionAnswered(ans) => (
            crate::ui::question::answered_lines(ans, inner_width, app.unicode),
            Role::Panel,
            Role::Tertiary,
            false,
        ),
        ItemKind::User(_) | ItemKind::Outgoing(_) | ItemKind::Assistant(_) => {
            (Vec::new(), Role::Panel, Role::Tertiary, false)
        }
    }
}

fn system_lines(kind: &crate::transcript::SystemKind, inner_width: usize) -> Vec<Line> {
    let mut line = Line::new();
    push_span(
        &mut line,
        format!("! {}: ", kind.key()),
        Style::new().fg(Role::Warning).bold(),
    );
    push_span(
        &mut line,
        kind.text().to_string(),
        Style::new().fg(Role::Secondary),
    );
    crate::cell::wrap_spans(&line, inner_width)
}

fn approval_panel(app: &App, id: &str, inner_width: usize) -> (Vec<Line>, Role, Role, bool) {
    let (lines, border) = approval_lines(app, id, inner_width);
    let pulse = app
        .work
        .approvals
        .iter()
        .find(|approval| approval.id == id)
        .is_some_and(|approval| approval.state == "pending")
        && app.approval_pulse(id);
    (lines, Role::Panel, border, pulse)
}

pub(super) fn trim_block(content: &mut Vec<Line>) {
    if content.len() > 1 {
        content.truncate(1);
        if let Some(line) = content.last_mut() {
            push_span(
                line,
                " \u{2026} collapsed",
                Style::new().fg(Role::Secondary),
            );
        }
    }
}
