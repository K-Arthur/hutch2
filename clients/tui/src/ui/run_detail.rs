use crate::app::{App, Focus};
use crate::cell::{CellBuffer, Line, Style, draw_line, push_span};
use crate::glyphs::run_glyph;
use crate::theme::Role;
use crate::ui::chrome::{reserve_footer, screen_frame};
use crate::ui::components::{PanelStyle, draw_panel, fit_line};
use crate::ui::text::push_wrapped;
use crate::work::run::{RunDetailView, short_id};

mod records;
mod rows;

pub(crate) use records::{receipt_record_lines, run_record_lines};

const HINTS: [(&str, &str); 7] = [
    ("j/k", "move"),
    ("enter", "open record"),
    ("r", "receipts"),
    ("tab", "switch list"),
    ("v", "full record"),
    ("esc", "back"),
    ("ctrl+.", "spend"),
];

pub fn render(buffer: &mut CellBuffer, app: &App, width: usize, height: usize) {
    let frame = screen_frame(buffer, app, width, height);
    if frame.width < 16 || frame.height < 8 {
        return;
    }
    let content_bottom = reserve_footer(buffer, app, &frame, &HINTS, false);
    let inner_x = frame.x + 2;
    let inner_w = frame.width.saturating_sub(4);
    let Some(run_id) = app
        .work
        .run_detail_run
        .clone()
        .or_else(|| app.current_run_id())
    else {
        draw_placeholder(buffer, inner_x, frame.y + 1, inner_w, "No run selected.");
        return;
    };
    let Some(view) = app.run_detail_view(&run_id) else {
        let message = app
            .work
            .detail_errors
            .get(&run_id)
            .map(|error| format!("Run detail unavailable: {error}"))
            .unwrap_or_else(|| format!("Loading run {} from the store…", short_id(&run_id)));
        draw_placeholder(buffer, inner_x, frame.y + 1, inner_w, &message);
        return;
    };
    let mut y = frame.y;
    y += draw_header(buffer, app, &view, inner_x, y, inner_w);
    let state_lines = rows::state_lines(app, &view, inner_w);
    for line in &state_lines {
        if y >= content_bottom {
            break;
        }
        draw_line(buffer, inner_x, y, &fit_line(line, inner_w), inner_w);
        y += 1;
    }
    if y < content_bottom {
        y += 1;
    }
    let remaining = content_bottom.saturating_sub(y);
    if remaining < 4 {
        return;
    }
    let receipts_h = (remaining * 42 / 100)
        .max(4)
        .min(remaining.saturating_sub(4));
    let steps_h = remaining.saturating_sub(receipts_h + 1);
    draw_steps_panel(buffer, app, &view, inner_x, y, inner_w, steps_h);
    draw_receipts_panel(
        buffer,
        app,
        &view,
        inner_x,
        y + steps_h + 1,
        inner_w,
        receipts_h,
    );
}

fn draw_placeholder(buffer: &mut CellBuffer, x: usize, y: usize, width: usize, text: &str) {
    let mut line = Line::new();
    push_span(&mut line, text, Style::new().fg(Role::Secondary));
    draw_line(buffer, x, y, &fit_line(&line, width), width);
}

fn draw_header(
    buffer: &mut CellBuffer,
    app: &App,
    view: &RunDetailView,
    x: usize,
    y: usize,
    width: usize,
) -> usize {
    let mut lines = vec![header_first(app, view, width)];
    lines.extend(header_secondary(app, view, width));
    let height = lines.len() + 2;
    draw_panel(
        buffer,
        x,
        y,
        width,
        height,
        PanelStyle::new(Role::Panel, Role::Tertiary, app.unicode, false),
    );
    for (index, line) in lines.iter().enumerate() {
        draw_line(
            buffer,
            x + 1,
            y + 1 + index,
            &fit_line(line, width - 2),
            width - 2,
        );
    }
    height
}

fn header_first(app: &App, view: &RunDetailView, width: usize) -> Line {
    let glyph = state_glyph(app, &view.state);
    let mut first = Line::new();
    push_span(
        &mut first,
        format!("Run {}", short_id(&view.run_id)),
        Style::new().fg(Role::Text).bold(),
    );
    let right = format!(
        "{} · {} · {glyph} {} · {} · {} steps",
        view.bot_id,
        truncate(&view.prompt, 32),
        view.state,
        view.spend.label(),
        view.steps.len()
    );
    let used = crate::cell::line_width(&first);
    if used + 2 + right.chars().count() <= width {
        let spaces = width - used - right.chars().count();
        push_span(&mut first, " ".repeat(spaces), Style::default());
        push_span(&mut first, right, Style::new().fg(Role::Secondary));
    } else {
        push_span(
            &mut first,
            format!("  {right}"),
            Style::new().fg(Role::Secondary),
        );
    }
    fit_line(&first, width)
}

fn header_secondary(app: &App, view: &RunDetailView, width: usize) -> Vec<Line> {
    let mut lines = Vec::new();
    let glyph = state_glyph(app, &view.state);
    let state_role = if view.state == "completed" {
        Role::Success
    } else if matches!(view.state.as_str(), "failed" | "interrupted" | "cancelled") {
        Role::Error
    } else {
        Role::Primary
    };
    let state_tone = if matches!(view.state.as_str(), "interrupted" | "cancelled") {
        Role::Error
    } else {
        Role::Secondary
    };
    push_wrapped(
        &mut lines,
        &format!(
            "read from the store, not from memory · {}",
            view.state_summary()
        ),
        Style::new().fg(state_tone),
        width,
    );
    let mut details = vec![format!(
        "TOTAL {} · model {} · provider {} · started {}",
        view.spend.label(),
        view.model.as_deref().unwrap_or("not recorded"),
        view.provider.as_deref().unwrap_or("not recorded"),
        view.created_at
    )];
    if let Some(ended) = &view.ended_at {
        details.push(format!("ended {ended}"));
    }
    push_wrapped(
        &mut lines,
        &details.join(" · "),
        Style::new().fg(Role::Secondary),
        width,
    );
    if let Some(line) = view.persistent_line() {
        push_wrapped(&mut lines, &line, Style::new().fg(Role::Primary), width);
    }
    lines.push(state_line(view, glyph, state_role));
    lines
}

fn state_line(view: &RunDetailView, glyph: char, role: Role) -> Line {
    let mut line = Line::new();
    push_span(&mut line, format!("{glyph} "), Style::new().fg(role).bold());
    push_span(
        &mut line,
        format!("{} · terminal {}", view.state, view.terminal),
        Style::new().fg(role).bold(),
    );
    line
}

fn state_glyph(app: &App, state: &str) -> char {
    match state {
        "completed" => run_glyph("completed", app.unicode),
        "failed" | "interrupted" => run_glyph("failed", app.unicode),
        "cancelled" => run_glyph("cancelled", app.unicode),
        "waiting_approval" => run_glyph("waiting_approval", app.unicode),
        _ => run_glyph("running", app.unicode),
    }
}

fn truncate(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_string();
    }
    let mut out: String = text.chars().take(limit.saturating_sub(1)).collect();
    out.push('…');
    out
}

fn draw_steps_panel(
    buffer: &mut CellBuffer,
    app: &App,
    view: &RunDetailView,
    x: usize,
    y: usize,
    width: usize,
    height: usize,
) {
    draw_panel(
        buffer,
        x,
        y,
        width,
        height,
        PanelStyle::new(Role::Panel, Role::Tertiary, app.unicode, false),
    );
    let focused = app.focus == Focus::RunSteps;
    let selected = app.work.step_selected;
    let rows = rows::step_rows(app, view, width.saturating_sub(4), selected, focused);
    let title = format!(
        "Run steps & approvals · {} tools · {} approvals",
        view.steps.len(),
        view.approvals.len()
    );
    draw_panel_title(
        buffer,
        x,
        y,
        width,
        &title,
        "state order · joined to approvals and receipts by sequence",
    );
    if rows.lines.is_empty() {
        draw_panel_note(
            buffer,
            x + 2,
            y + 2,
            width.saturating_sub(4),
            "No tool steps or approvals recorded for this run.",
        );
        return;
    }
    let inner_h = height.saturating_sub(3);
    let anchor = rows.starts.get(selected).copied().unwrap_or(0);
    let visible = window(&rows.lines, anchor, inner_h);
    for (index, line) in visible.iter().enumerate() {
        draw_line(
            buffer,
            x + 2,
            y + 2 + index,
            &fit_line(line, width.saturating_sub(4)),
            width.saturating_sub(4),
        );
    }
}

fn draw_receipts_panel(
    buffer: &mut CellBuffer,
    app: &App,
    view: &RunDetailView,
    x: usize,
    y: usize,
    width: usize,
    height: usize,
) {
    draw_panel(
        buffer,
        x,
        y,
        width,
        height,
        PanelStyle::new(Role::Panel, Role::Tertiary, app.unicode, false),
    );
    let focused = app.focus == Focus::Receipts;
    let selected = app.work.receipt_selected;
    let rows = rows::receipt_rows(app, view, width.saturating_sub(4), selected, focused);
    let title = format!("Receipts · run {}", short_id(&view.run_id));
    draw_panel_title(
        buffer,
        x,
        y,
        width,
        &title,
        "every action, joined to its decision · every line traced to a store record",
    );
    if rows.lines.is_empty() {
        draw_panel_note(
            buffer,
            x + 2,
            y + 2,
            width.saturating_sub(4),
            "No receipts recorded for this run (nothing executed or denied).",
        );
        return;
    }
    let inner_h = height.saturating_sub(3);
    let anchor = rows.starts.get(selected).copied().unwrap_or(0);
    let visible = window(&rows.lines, anchor, inner_h);
    for (index, line) in visible.iter().enumerate() {
        draw_line(
            buffer,
            x + 2,
            y + 2 + index,
            &fit_line(line, width.saturating_sub(4)),
            width.saturating_sub(4),
        );
    }
}

fn draw_panel_title(
    buffer: &mut CellBuffer,
    x: usize,
    y: usize,
    width: usize,
    title: &str,
    subtitle: &str,
) {
    let mut line = Line::new();
    push_span(&mut line, title, Style::new().fg(Role::Text).bold());
    push_span(
        &mut line,
        format!("  {subtitle}"),
        Style::new().fg(Role::Tertiary),
    );
    draw_line(
        buffer,
        x + 2,
        y + 1,
        &fit_line(&line, width.saturating_sub(4)),
        width.saturating_sub(4),
    );
}

fn draw_panel_note(buffer: &mut CellBuffer, x: usize, y: usize, width: usize, text: &str) {
    let mut line = Line::new();
    push_span(&mut line, text, Style::new().fg(Role::Secondary));
    draw_line(buffer, x, y, &fit_line(&line, width), width);
}

fn window(lines: &[Line], anchor: usize, height: usize) -> Vec<Line> {
    if height == 0 {
        return Vec::new();
    }
    if lines.len() <= height {
        return lines.to_vec();
    }
    let max_start = lines.len().saturating_sub(height);
    let start = anchor.min(max_start);
    lines[start..start + height.min(lines.len() - start)].to_vec()
}
