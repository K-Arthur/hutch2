use super::bounded::{flatten_preview, wrap_text_bounded};
use super::tool_lines::tool_lines;
use crate::app::App;
use crate::cell::{Line, Style, push_span, wrap_text};
use crate::glyphs::run_glyph;
use crate::theme::Role;
use crate::transcript::{Item, ItemKind};
use crate::ui::approval::{approval_lines, batch_lines};

use super::TranscriptView;

pub(super) struct PanelBlock {
    pub content: Vec<Line>,
    pub height: usize,
    pub bg: Role,
    pub border: Role,
    pub pulse: bool,
}

pub(super) fn block_line_count(app: &App, items: &[Item], index: usize, width: usize) -> usize {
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
    build_panel(app, &view, item, index, width).content.len()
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
    let inner_width = width.saturating_sub(4).max(2);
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
        && matches!(item.kind, ItemKind::User(_) | ItemKind::Assistant(_));
    let height = if compact_message {
        content.truncate(1);
        usize::from(!content.is_empty())
    } else {
        content.len() + 2
    };
    PanelBlock {
        content,
        height,
        bg,
        border,
        pulse,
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
            let lines = user_lines(
                app,
                text,
                item.time.as_deref(),
                inner_width,
                compact,
                max_body_lines,
            );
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
        ItemKind::User(_) | ItemKind::Assistant(_) => {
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

fn user_lines(
    app: &App,
    text: &str,
    time: Option<&str>,
    inner_width: usize,
    compact: bool,
    max_body_lines: Option<usize>,
) -> Vec<Line> {
    if compact {
        return vec![compact_message_line(
            app,
            "You",
            None,
            time,
            text,
            Role::Text,
            0,
        )];
    }
    let mut lines = header_line(app, "You", None, time, Role::Text);
    lines.extend(wrap_body(
        text,
        inner_width,
        Style::new().fg(Role::Text),
        max_body_lines,
    ));
    lines
}

fn wrap_body(text: &str, width: usize, style: Style, max_lines: Option<usize>) -> Vec<Line> {
    match max_lines {
        Some(limit) => wrap_text_bounded(text, width, style, limit).0,
        None => wrap_text(text, width, style),
    }
}

fn assistant_block(
    app: &App,
    view: &TranscriptView<'_>,
    text: &str,
    time: Option<&str>,
    inner_width: usize,
    compact: bool,
    max_body_lines: Option<usize>,
) -> (Vec<Line>, Role, Role) {
    let terminal = crate::transcript::is_terminal_state(view.run_state);
    let glyph = if terminal {
        run_glyph(view.run_state, app.unicode).to_string()
    } else {
        run_glyph("running", app.unicode).to_string()
    };
    let role = if terminal {
        Role::Secondary
    } else {
        Role::Primary
    };
    if compact {
        let mut line = compact_message_line(
            app,
            &app.bot_name(),
            Some((&glyph, role)),
            time,
            text,
            Role::Text,
            inner_width,
        );
        if !terminal && crate::work::motion::cursor_visible(app.motion_active(), app.motion_time_ms)
        {
            push_span(&mut line, "\u{258c}", Style::new().fg(Role::Primary).bold());
        }
        return (vec![line], Role::Panel, Role::Tertiary);
    }
    let mut lines = vec![assistant_header(app, view, time, terminal)];
    let mut body = wrap_body(
        text,
        inner_width,
        Style::new().fg(Role::Text),
        max_body_lines,
    );
    if !terminal
        && crate::work::motion::cursor_visible(app.motion_active(), app.motion_time_ms)
        && let Some(last) = body.last_mut()
    {
        push_span(last, "\u{258c}", Style::new().fg(Role::Primary).bold());
    }
    if body.is_empty() {
        body.push(Line::new());
    }
    lines.extend(body);
    (lines, Role::Panel, Role::Tertiary)
}

fn assistant_header(
    app: &App,
    view: &TranscriptView<'_>,
    time: Option<&str>,
    terminal: bool,
) -> Line {
    let bot_id = view
        .run
        .map(|run| run.bot_id.as_str())
        .unwrap_or(&app.active_bot_id);
    let bot = app.bot_by_id(bot_id);
    let face = bot.map(|b| b.face.as_str()).unwrap_or("hutch");
    let name = bot.map(|b| b.name.as_str()).unwrap_or("Hutch");
    let presence = if !terminal {
        crate::work::presence::Presence::Working
    } else {
        app.presence_for_bot(bot_id)
    };
    let stilled = app.reduced_motion || app.performance_mode;
    let mut header =
        crate::ui::botface::inline_badge_with_motion(face, presence, name, app.unicode, stilled);
    push_span(&mut header, "  bot", Style::new().fg(Role::Tertiary));
    if let Some(time) = time {
        push_span(
            &mut header,
            format!(" · {time}"),
            Style::new().fg(Role::Tertiary),
        );
    }
    header
}

fn compact_message_line(
    app: &App,
    name: &str,
    glyph: Option<(&str, Role)>,
    time: Option<&str>,
    text: &str,
    _name_color: Role,
    inner_width: usize,
) -> Line {
    let mut line = Line::new();
    if let Some((glyph, role)) = glyph {
        push_span(&mut line, format!("{glyph} "), Style::new().fg(role).bold());
    }
    push_span(&mut line, name, Style::new().fg(Role::Text).bold());
    if let Some(time) = time {
        push_span(
            &mut line,
            format!("  {time}"),
            Style::new().fg(Role::Tertiary),
        );
    }
    let flat = flatten_preview(text, inner_width.saturating_add(32));
    if !flat.is_empty() {
        push_span(&mut line, "  ", Style::new());
        push_span(&mut line, flat, Style::new().fg(Role::Text));
    }
    let _ = app;
    line
}

pub(super) fn header_line(
    app: &App,
    name: &str,
    glyph: Option<(&str, Role)>,
    time: Option<&str>,
    _name_color: Role,
) -> Vec<Line> {
    let mut line = Line::new();
    if let Some((glyph, role)) = glyph {
        push_span(&mut line, format!("{glyph} "), Style::new().fg(role).bold());
    }
    push_span(&mut line, name, Style::new().fg(Role::Text).bold());
    if let Some(time) = time {
        push_span(
            &mut line,
            format!("  {time}"),
            Style::new().fg(Role::Tertiary),
        );
    }
    let _ = app;
    vec![line]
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
