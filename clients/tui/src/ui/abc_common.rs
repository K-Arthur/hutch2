//! Drawing helpers shared by the agents, conversations and bot-package
//! screens: the header panel, boxed rows, dialogs and state glyphs. State is
//! always a glyph and a word, never colour alone.
use crate::abc::model::Conversation;
use crate::app::App;
use crate::cell::{CellBuffer, Line, Style, draw_line, line_width, push_span};
use crate::theme::Role;
use crate::ui::components::{PanelStyle, centered_x, draw_panel, fit_line};
use crate::ui::text::push_wrapped;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Running,
    Waiting,
    Idle,
    Stopped,
    Refused,
    Handed,
}

pub fn glyph(app: &App, mark: Mark) -> (&'static str, Role) {
    let unicode = app.unicode;
    match mark {
        Mark::Running => (if unicode { "●" } else { "*" }, Role::Success),
        Mark::Waiting => (if unicode { "◐" } else { "!" }, Role::Warning),
        Mark::Idle => (if unicode { "○" } else { "o" }, Role::Tertiary),
        Mark::Stopped => (if unicode { "■" } else { "#" }, Role::Secondary),
        Mark::Refused => (if unicode { "✕" } else { "x" }, Role::Error),
        Mark::Handed => (if unicode { "⇢" } else { ">" }, Role::Focus),
    }
}

pub fn span(line: &mut Line, text: impl Into<String>, role: Role) {
    push_span(line, text, Style::new().fg(role));
}

pub fn bold(line: &mut Line, text: impl Into<String>, role: Role) {
    push_span(line, text, Style::new().fg(role).bold());
}

/// Puts `right` at the far end of `line` when it fits.
pub fn push_right(line: &mut Line, right: &Line, width: usize) {
    let used = line_width(line);
    let right_w = line_width(right);
    if used + 2 + right_w <= width {
        push_span(line, " ".repeat(width - used - right_w), Style::new());
        line.extend(right.iter().cloned());
    }
}

pub fn draw_lines(buffer: &mut CellBuffer, x: usize, y: usize, width: usize, lines: &[Line]) {
    for (index, line) in lines.iter().enumerate() {
        draw_line(buffer, x, y + index, &fit_line(line, width), width);
    }
}

/// A bordered panel holding `lines`; returns the rows it took.
pub fn boxed(
    buffer: &mut CellBuffer,
    app: &App,
    rect: (usize, usize, usize),
    lines: &[Line],
    border: Role,
) -> usize {
    let (x, y, width) = rect;
    let height = lines.len() + 2;
    let selected = border == Role::Focus;
    draw_panel(
        buffer,
        x,
        y,
        width,
        height,
        PanelStyle::new(Role::Panel, border, app.unicode, selected),
    );
    draw_lines(buffer, x + 2, y + 1, width.saturating_sub(4), lines);
    height
}

/// The screen header: title and a right-hand summary, then one line below.
pub fn header(
    buffer: &mut CellBuffer,
    app: &App,
    rect: (usize, usize, usize),
    title: &str,
    right: &str,
    sub: &str,
) -> usize {
    let inner = rect.2.saturating_sub(4);
    let mut top = Line::new();
    bold(&mut top, title, Role::Text);
    let mut summary = Line::new();
    span(&mut summary, right, Role::Secondary);
    push_right(&mut top, &summary, inner);
    let mut lines = vec![top];
    push_wrapped(&mut lines, sub, Style::new().fg(Role::Tertiary), inner);
    lines.truncate(3);
    boxed(buffer, app, rect, &lines, Role::Tertiary)
}

/// A centred dialog of `lines`, `width` wide.
pub fn dialog(
    buffer: &mut CellBuffer,
    app: &App,
    size: (usize, usize),
    width: usize,
    lines: &[Line],
    border: Role,
) {
    let (screen_w, screen_h) = size;
    let width = width.min(screen_w.saturating_sub(4));
    let lines = &lines[..lines.len().min(screen_h.saturating_sub(4))];
    let height = lines.len() + 2;
    let x = centered_x(screen_w, width);
    let y = centered_x(screen_h, height).max(2);
    draw_panel(
        buffer,
        x,
        y,
        width,
        height,
        PanelStyle::new(Role::Raised, border, app.unicode, true),
    );
    draw_lines(buffer, x + 2, y + 1, width.saturating_sub(4), lines);
}

pub fn wrapped(text: &str, role: Role, width: usize) -> Vec<Line> {
    let mut lines = Vec::new();
    push_wrapped(&mut lines, text, Style::new().fg(role), width);
    lines
}

/// Running, waiting on you (a pending approval in one of its turns) or idle.
pub fn conversation_mark(app: &App, conversation: &Conversation) -> Mark {
    let waiting = conversation.open_turns.iter().any(|turn| {
        turn.run_id.as_ref().is_some_and(|run| {
            app.work
                .approvals
                .iter()
                .any(|approval| &approval.run_id == run && approval.state == "pending")
        })
    });
    if waiting {
        Mark::Waiting
    } else if conversation
        .open_turns
        .iter()
        .any(|turn| turn.state == "running")
    {
        Mark::Running
    } else if conversation.kind == "job" && !conversation.open_turns.is_empty() {
        Mark::Handed
    } else {
        Mark::Idle
    }
}

/// Who is in it, as the list and header show it.
pub fn members_line(app: &App, conversation: &Conversation) -> String {
    let abc = &app.work.abc;
    let names: Vec<String> = conversation
        .agent_ids()
        .iter()
        .map(|id| abc.agent_label(id))
        .collect();
    let lead = conversation
        .lead_agent_id
        .as_deref()
        .map(|id| abc.agent_label(id));
    match (conversation.kind.as_str(), lead) {
        ("group", Some(lead)) => {
            let others: Vec<&String> = names.iter().filter(|name| **name != lead).collect();
            let rule = if conversation.mention_rule == "mentions_only" {
                " · mentions only"
            } else {
                ""
            };
            let others = others
                .iter()
                .map(|name| name.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            format!("{lead} leads · {others}{rule}")
        }
        _ => names.join(", "),
    }
}

/// When it last changed: the clock for today, else the date.
pub fn when(stamp: &str) -> String {
    let today = crate::api::today_utc();
    match stamp.split_once('T') {
        Some((date, time)) if date == today => time.chars().take(5).collect(),
        Some((date, _)) => date.to_string(),
        None => stamp.to_string(),
    }
}

/// Where an agent came from, for the roster card.
pub fn origin_label(app: &App, id: &str) -> Option<String> {
    let agent = app.work.abc.agent(id)?;
    let origin = &agent.origin;
    let source = origin.source.clone().unwrap_or_default();
    let version = origin
        .version
        .clone()
        .map(|v| format!(" {v}"))
        .unwrap_or_default();
    Some(match origin.kind.as_str() {
        "template" => format!("template {source}{version}"),
        "clone" => format!("copy of {}", app.work.abc.agent_label(&source)),
        "package" => format!("package {source}{version}"),
        _ => "made by you".to_string(),
    })
}
