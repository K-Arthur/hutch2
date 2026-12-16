use crate::app::{App, SwitcherEntry};
use crate::cell::{CellBuffer, Line, Style, draw_line, push_span};
use crate::glyphs::{daemon_glyph, run_glyph};
use crate::theme::Role;
use crate::ui::components::{PanelStyle, centered_x, draw_panel, fit_line};
use crate::ui::text::chips_line;
use crate::work::chats::{Chat, PRIVATE_LABEL};

enum Row {
    Heading(String),
    Entry(usize),
}

pub fn render(
    buffer: &mut CellBuffer,
    app: &App,
    width: usize,
    height: usize,
    filter: &str,
    selected: usize,
) {
    let entries = app.switcher_entries(filter);
    let rows = build_rows(&entries);
    let box_w = width.saturating_sub(4).clamp(30, 62);
    let box_h = (rows.len() + 4).min(height.saturating_sub(2)).max(5);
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
    let inner_w = box_w.saturating_sub(4);
    draw_filter(buffer, app, x + 2, y + 1, inner_w, filter);
    let content_h = box_h.saturating_sub(4);
    let selected_row = selected_row(&rows, selected);
    let start = selected_row
        .map(|row| (row + 1).saturating_sub(content_h))
        .unwrap_or(0)
        .min(rows.len().saturating_sub(1));
    if rows.is_empty() {
        draw_empty(buffer, x + 2, y + 2, inner_w);
    } else {
        draw_rows(
            buffer,
            app,
            &entries,
            &rows,
            x + 2,
            y + 2,
            inner_w,
            content_h,
            start,
            selected,
        );
    }
    let hints = [("j/k", "move"), ("enter", "open"), ("esc", "close")];
    let line = chips_line(inner_w, &hints, &[false; 3]);
    draw_line(
        buffer,
        x + 2,
        y + box_h - 2,
        &fit_line(&line, inner_w),
        inner_w,
    );
}

fn build_rows(entries: &[SwitcherEntry]) -> Vec<Row> {
    let mut rows = Vec::new();
    let mut last_group = String::new();
    for (index, entry) in entries.iter().enumerate() {
        if entry.group != last_group {
            rows.push(Row::Heading(entry.group.clone()));
            last_group = entry.group.clone();
        }
        rows.push(Row::Entry(index));
    }
    rows
}

fn selected_row(rows: &[Row], selected: usize) -> Option<usize> {
    rows.iter()
        .position(|row| matches!(row, Row::Entry(index) if *index == selected))
}

fn draw_filter(buffer: &mut CellBuffer, app: &App, x: usize, y: usize, width: usize, filter: &str) {
    let mut line = Line::new();
    push_span(&mut line, "> ", Style::new().fg(Role::Primary).bold());
    push_span(&mut line, filter.to_string(), Style::new().fg(Role::Text));
    let cursor = if app.unicode { "▌" } else { "|" };
    push_span(&mut line, cursor, Style::new().fg(Role::Focus).bold());
    draw_line(buffer, x, y, &fit_line(&line, width), width);
}

fn draw_empty(buffer: &mut CellBuffer, x: usize, y: usize, width: usize) {
    let mut line = Line::new();
    push_span(
        &mut line,
        "no chats or bots match",
        Style::new().fg(Role::Secondary),
    );
    draw_line(buffer, x, y, &fit_line(&line, width), width);
}

#[allow(clippy::too_many_arguments)]
fn draw_rows(
    buffer: &mut CellBuffer,
    app: &App,
    entries: &[SwitcherEntry],
    rows: &[Row],
    x: usize,
    y: usize,
    width: usize,
    height: usize,
    start: usize,
    selected: usize,
) {
    for (offset, row) in rows.iter().skip(start).take(height).enumerate() {
        let line = match row {
            Row::Heading(group) => heading_line(group, width),
            Row::Entry(index) => {
                if let Some(entry) = entries.get(*index) {
                    entry_line(app, entry, *index == selected, width)
                } else {
                    Line::new()
                }
            }
        };
        draw_line(buffer, x, y + offset, &fit_line(&line, width), width);
    }
}

fn heading_line(group: &str, width: usize) -> Line {
    let mut line = Line::new();
    push_span(
        &mut line,
        group.to_string(),
        Style::new().fg(Role::Tertiary).bold(),
    );
    fit_line(&line, width)
}

fn entry_line(app: &App, entry: &SwitcherEntry, selected: bool, width: usize) -> Line {
    let chat = &entry.chat;
    let (glyph, role, text) = if chat.is_private() {
        (
            '!',
            Role::Warning,
            format!("{PRIVATE_LABEL} · open · no preview, ever"),
        )
    } else {
        let (glyph, role) = chat_glyph(app, chat);
        (glyph, role, chat_text(app, chat))
    };
    let base = if selected {
        Style::new().fg(Role::Text).bg(Role::Selection).bold()
    } else {
        Style::new().fg(Role::Secondary).bg(Role::Panel)
    };
    let mut line = Line::new();
    push_span(
        &mut line,
        format!("{glyph} "),
        style_with_role(base, role, selected),
    );
    push_span(&mut line, text, base);
    fit_line(&line, width)
}

fn style_with_role(base: Style, role: Role, selected: bool) -> Style {
    if selected { base } else { base.fg(role).bold() }
}

fn chat_text(app: &App, chat: &Chat) -> String {
    let prefix = match chat.kind {
        crate::work::chats::ChatKind::Main => "Main chat".to_string(),
        crate::work::chats::ChatKind::Job => format!("Job · {}", chat.title),
        crate::work::chats::ChatKind::Private => PRIVATE_LABEL.to_string(),
    };
    format!("{} · {}", prefix, app.chat_state_text(chat))
}

fn chat_glyph(app: &App, chat: &Chat) -> (char, Role) {
    let latest = chat
        .run_ids
        .first()
        .and_then(|run_id| app.runs.iter().find(|run| &run.id == run_id));
    let Some(run) = latest else {
        return (daemon_glyph("stopped", app.unicode), Role::Secondary);
    };
    if app
        .work
        .approvals
        .iter()
        .any(|approval| approval.state == "pending" && approval.run_id == run.id)
    {
        return (daemon_glyph("waiting_approval", app.unicode), Role::Warning);
    }
    let role = match run.state.as_str() {
        "completed" => Role::Success,
        "failed" | "interrupted" => Role::Error,
        "waiting_approval" => Role::Warning,
        "running" | "starting" => Role::Primary,
        _ => Role::Secondary,
    };
    (run_glyph(&run.state, app.unicode), role)
}
