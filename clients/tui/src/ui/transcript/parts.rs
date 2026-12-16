use crate::app::App;
use crate::cell::{Line, Style, line_width, push_span, wrap_text};
use crate::glyphs::{action_for, run_glyph, tool_glyph, tool_word};
use crate::theme::Role;
use crate::transcript::{Item, ItemKind, ToolState, ToolView};
use crate::ui::approval::{approval_lines, batch_lines};
use crate::ui::components::fit_line;

use super::TranscriptView;

pub(super) struct PanelBlock {
    pub content: Vec<Line>,
    pub height: usize,
    pub bg: Role,
    pub border: Role,
    pub pulse: bool,
}

pub(super) fn build_panel(
    app: &App,
    view: &TranscriptView<'_>,
    item: &Item,
    index: usize,
    width: usize,
) -> PanelBlock {
    let inner_width = width.saturating_sub(4).max(2);
    let compact_expanded = view.compact && view.expanded.contains(&index);
    let collapsed = !view.compact && view.collapsed.contains(&index);
    let (mut content, bg, border, pulse) =
        item_panel(app, view, item, inner_width, compact_expanded);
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
) -> (Vec<Line>, Role, Role, bool) {
    match &item.kind {
        ItemKind::User(text) => (
            user_lines(
                app,
                text,
                item.time.as_deref(),
                inner_width,
                view.compact && !compact_expanded,
            ),
            Role::Raised,
            Role::Tertiary,
            false,
        ),
        ItemKind::Assistant(text) => {
            let (lines, bg, border) = assistant_block(
                app,
                view,
                text,
                item.time.as_deref(),
                inner_width,
                view.compact && !compact_expanded,
            );
            (lines, bg, border, false)
        }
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
) -> Vec<Line> {
    if compact {
        return vec![compact_message_line(
            app,
            "You",
            None,
            time,
            text,
            Role::Text,
        )];
    }
    let mut lines = header_line(app, "You", None, time, Role::Text);
    lines.extend(wrap_text(text, inner_width, Style::new().fg(Role::Text)));
    lines
}

fn assistant_block(
    app: &App,
    view: &TranscriptView<'_>,
    text: &str,
    time: Option<&str>,
    inner_width: usize,
    compact: bool,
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
        );
        if !terminal && crate::work::motion::cursor_visible(app.motion_active(), app.motion_time_ms)
        {
            push_span(&mut line, "\u{258c}", Style::new().fg(Role::Primary).bold());
        }
        return (vec![line], Role::Panel, Role::Tertiary);
    }
    let mut lines = header_line(app, &app.bot_name(), Some((&glyph, role)), time, Role::Text);
    let mut body = wrap_text(text, inner_width, Style::new().fg(Role::Text));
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

fn compact_message_line(
    app: &App,
    name: &str,
    glyph: Option<(&str, Role)>,
    time: Option<&str>,
    text: &str,
    _name_color: Role,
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
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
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

pub(super) fn tool_lines(app: &App, tool: &ToolView, inner_width: usize) -> Vec<Line> {
    let state_key = tool.status.key();
    let state_role = match tool.status {
        ToolState::Parked => Role::Warning,
        ToolState::Done => Role::Success,
        ToolState::Failed | ToolState::Denied => Role::Error,
        ToolState::Running | ToolState::Proposed => Role::Primary,
    };
    let state_glyph = tool_glyph(state_key, app.unicode);
    let action = action_for(&tool.name);
    let action_text = if app.unicode {
        action.unicode.to_string()
    } else {
        action.ascii.to_string()
    };
    let mut header = Line::new();
    push_span(
        &mut header,
        format!("{state_glyph} "),
        Style::new().fg(state_role).bold(),
    );
    push_span(
        &mut header,
        format!("{action_text} "),
        Style::new().fg(Role::Secondary),
    );
    push_span(
        &mut header,
        tool.name.clone(),
        Style::new().fg(Role::Text).bold(),
    );
    let state_text = tool_word(state_key);
    let right_width = state_text.chars().count();
    let left_width = line_width(&header);
    if left_width + 2 + right_width <= inner_width {
        let spaces = inner_width - left_width - right_width;
        push_span(&mut header, " ".repeat(spaces), Style::new());
        push_span(
            &mut header,
            state_text.to_string(),
            Style::new().fg(state_role),
        );
    } else {
        header = fit_line(&header, inner_width);
    }
    let mut lines = vec![header];
    let summary = tool_summary(tool);
    if !summary.is_empty() {
        let wrapped = wrap_text(&summary, inner_width, Style::new().fg(Role::Secondary));
        lines.extend(wrapped.into_iter().take(4));
    }
    lines
}

fn tool_summary(tool: &ToolView) -> String {
    if !tool.output.trim().is_empty() {
        tool.output.trim().to_string()
    } else if let Some(approval) = &tool.approval {
        approval.clone()
    } else if !tool.command.trim().is_empty() {
        tool.command.trim().to_string()
    } else {
        String::new()
    }
}
