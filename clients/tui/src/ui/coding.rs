use crate::app::App;
use crate::cell::{CellBuffer, Line, Style, draw_line, push_span};
use crate::glyphs::{action_for, run_glyph};
use crate::theme::Role;
use crate::ui::chrome::{reserve_footer, screen_frame};
use crate::ui::components::{PanelStyle, draw_panel, fit_line};
use crate::ui::text::push_wrapped;
use crate::work::diff::DiffView;
use crate::work::run::{RunDetailView, RunStep, short_id};

mod diff_panel;

pub(crate) use diff_panel::diff_lines;
use diff_panel::draw_diff_panel;

const HINTS: [(&str, &str); 4] = [
    ("j/k", "scroll diff"),
    ("enter", "full diff"),
    ("esc", "back to chat"),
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
    let run_id = app.work.diff_run.clone().or_else(|| app.current_run_id());
    let Some(run_id) = run_id else {
        draw_note(
            buffer,
            inner_x,
            frame.y + 1,
            inner_w,
            "No run selected for the coding view.",
        );
        return;
    };
    let Some(view) = app.run_detail_view(&run_id) else {
        let message = app
            .work
            .detail_errors
            .get(&run_id)
            .map(|error| format!("Run detail unavailable: {error}"))
            .unwrap_or_else(|| format!("Loading run {} from the store…", short_id(&run_id)));
        draw_note(buffer, inner_x, frame.y + 1, inner_w, &message);
        return;
    };
    let diff = diff_for(app, &run_id);
    let mut y = frame.y;
    let prompt_h = draw_prompt(buffer, app, &view, inner_x, y, inner_w);
    y += prompt_h;
    if y < content_bottom {
        y += 1;
    }
    let remaining = content_bottom.saturating_sub(y);
    if remaining < 4 {
        return;
    }
    let diff_lines = diff_lines(app, &diff, inner_w);
    let steps_h = diff_layout(diff_lines.len(), remaining);
    if steps_h >= 3 {
        draw_steps(buffer, app, &view, inner_x, y, inner_w, steps_h);
        y += steps_h + 1;
    }
    draw_diff_panel(
        buffer,
        app,
        &diff_lines,
        app.work.diff_scroll,
        inner_x,
        y,
        inner_w,
        content_bottom.saturating_sub(y),
    );
}

fn diff_layout(line_count: usize, remaining: usize) -> usize {
    let diff_h = (line_count + 3)
        .clamp(5, 18)
        .min(remaining.saturating_sub(4))
        .max(3);
    remaining.saturating_sub(diff_h + 1)
}

fn diff_for(app: &App, run_id: &str) -> DiffView {
    app.diff_view(run_id).unwrap_or_else(|| DiffView {
        run_id: run_id.to_string(),
        entries: Vec::new(),
        artifact_available: false,
        artifact_id: None,
        artifact_state: None,
        note: crate::work::diff::DIFF_GAP_NOTE.to_string(),
    })
}

fn draw_note(buffer: &mut CellBuffer, x: usize, y: usize, width: usize, text: &str) {
    let mut line = Line::new();
    push_span(&mut line, text, Style::new().fg(Role::Secondary));
    draw_line(buffer, x, y, &fit_line(&line, width), width);
}

fn draw_prompt(
    buffer: &mut CellBuffer,
    app: &App,
    view: &RunDetailView,
    x: usize,
    y: usize,
    width: usize,
) -> usize {
    let mut lines = Vec::new();
    let mut header = Line::new();
    push_span(&mut header, "You", Style::new().fg(Role::Text).bold());
    push_span(
        &mut header,
        format!(
            "  {} · coding run {} · {}",
            short_id(&view.run_id),
            short_id(&view.run_id),
            view.state
        ),
        Style::new().fg(Role::Tertiary),
    );
    lines.push(fit_line(&header, width));
    let prompt = if view.prompt.trim().is_empty() {
        "No prompt recorded."
    } else {
        view.prompt.trim()
    };
    push_wrapped(&mut lines, prompt, Style::new().fg(Role::Text), width);
    let height = lines.len().min(5) + 2;
    draw_panel(
        buffer,
        x,
        y,
        width,
        height,
        PanelStyle::new(Role::Panel, Role::Tertiary, app.unicode, false),
    );
    for (index, line) in lines.iter().take(height - 2).enumerate() {
        draw_line(
            buffer,
            x + 2,
            y + 1 + index,
            &fit_line(line, width - 4),
            width - 4,
        );
    }
    height
}

fn draw_steps(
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
    let mut title = Line::new();
    push_span(
        &mut title,
        format!("Tool cards · state order · {} step(s)", view.steps.len()),
        Style::new().fg(Role::Text).bold(),
    );
    push_span(
        &mut title,
        format!("  run {}", short_id(&view.run_id)),
        Style::new().fg(Role::Tertiary),
    );
    draw_line(
        buffer,
        x + 2,
        y + 1,
        &fit_line(&title, width.saturating_sub(4)),
        width.saturating_sub(4),
    );
    if view.steps.is_empty() {
        draw_note(
            buffer,
            x + 2,
            y + 2,
            width.saturating_sub(4),
            "No tool steps recorded in this run.",
        );
        return;
    }
    let lines = step_card_lines(app, &view.steps, width.saturating_sub(4));
    let inner_h = height.saturating_sub(3);
    let start = lines.len().saturating_sub(inner_h);
    for (index, line) in lines.iter().skip(start).take(inner_h).enumerate() {
        draw_line(
            buffer,
            x + 2,
            y + 2 + index,
            &fit_line(line, width.saturating_sub(4)),
            width.saturating_sub(4),
        );
    }
}

fn step_card_lines(app: &App, steps: &[RunStep], width: usize) -> Vec<Line> {
    let mut lines = Vec::new();
    for step in steps {
        let glyph = match step.state.as_str() {
            "done" => run_glyph("completed", app.unicode),
            "failed" | "denied" => run_glyph("failed", app.unicode),
            "parked" => run_glyph("waiting_approval", app.unicode),
            "approved" => run_glyph("completed", app.unicode),
            "proposed" => run_glyph("cancelled", app.unicode),
            _ => run_glyph("running", app.unicode),
        };
        let role = match step.state.as_str() {
            "done" => Role::Success,
            "failed" | "denied" => Role::Error,
            "parked" | "approved" => Role::Warning,
            _ => Role::Primary,
        };
        let action = action_for(&step.tool_name);
        let icon = if app.unicode {
            action.unicode.to_string()
        } else {
            action.ascii.to_string()
        };
        let mut first = Line::new();
        push_span(
            &mut first,
            format!("{glyph} "),
            Style::new().fg(role).bold(),
        );
        push_span(
            &mut first,
            format!("{icon} "),
            Style::new().fg(Role::Secondary),
        );
        push_span(
            &mut first,
            step.tool_name.clone(),
            Style::new().fg(Role::Text).bold(),
        );
        let state_word = step.state_word();
        push_span(&mut first, format!("  {state_word}"), Style::new().fg(role));
        lines.push(fit_line(&first, width));
        let mut second = Line::new();
        push_span(
            &mut second,
            format!(
                "  {} · {}",
                if step.summary.trim().is_empty() {
                    "no summary recorded".to_string()
                } else {
                    step.summary.clone()
                },
                step.trace_label
            ),
            Style::new().fg(Role::Secondary),
        );
        lines.extend(crate::cell::wrap_spans(&second, width).into_iter().take(2));
    }
    lines
}
