use crate::app::App;
use crate::cell::{CellBuffer, Line, Style, draw_line, push_span};
use crate::glyphs::run_word;
use crate::model::RunSummary;
use crate::theme::Role;
use crate::ui::chrome::{reserve_footer, screen_frame};
use crate::ui::components::{PanelStyle, draw_panel, fit_line};
use crate::ui::conversation;
use crate::ui::status::run_state_display;
use crate::ui::text::push_wrapped;
use crate::work::chats::runs_in_chat;
use crate::work::run::short_id;

const HINTS: [(&str, &str); 4] = [
    ("j/k", "move"),
    ("enter", "open run"),
    ("r", "receipts"),
    ("esc", "back"),
];

pub fn render(buffer: &mut CellBuffer, app: &App, width: usize, height: usize) {
    let frame = screen_frame(buffer, app, width, height);
    if frame.width < 16 || frame.height < 8 {
        return;
    }
    let content_bottom = reserve_footer(buffer, app, &frame, &HINTS, false);
    let inner_x = frame.x + 2;
    let inner_w = frame.width.saturating_sub(4);
    let header_h = conversation::render(buffer, app, inner_x, frame.y, inner_w);
    let mut y = frame.y + header_h;
    if header_h > 0 {
        y += 1;
    }
    if y >= content_bottom || inner_w < 20 {
        return;
    }
    let runs = current_chat_runs(app);
    let selected = app.work.runs_selected.min(runs.len().saturating_sub(1));
    let remaining = content_bottom.saturating_sub(y);
    let detail_h = if runs.is_empty() || remaining < 10 {
        0
    } else {
        (remaining / 3).clamp(4, 9)
    };
    let list_h = remaining.saturating_sub(detail_h + usize::from(detail_h > 0));
    draw_run_list(buffer, app, &runs, selected, inner_x, y, inner_w, list_h);
    if detail_h > 0 {
        draw_selected_detail(
            buffer,
            app,
            &runs[selected],
            inner_x,
            y + list_h + 1,
            inner_w,
            detail_h,
        );
    }
}

fn current_chat_runs(app: &App) -> Vec<RunSummary> {
    if let Some(chat) = app.current_chat() {
        return runs_in_chat(&chat, &app.runs)
            .into_iter()
            .cloned()
            .collect();
    }
    app.current_run.clone().into_iter().collect()
}

#[allow(clippy::too_many_arguments)]
fn draw_run_list(
    buffer: &mut CellBuffer,
    app: &App,
    runs: &[RunSummary],
    selected: usize,
    x: usize,
    y: usize,
    width: usize,
    height: usize,
) {
    if height < 3 {
        return;
    }
    draw_panel(
        buffer,
        x,
        y,
        width,
        height,
        PanelStyle::new(Role::Panel, Role::Tertiary, app.unicode, false),
    );
    let inner_x = x + 1;
    let inner_w = width.saturating_sub(2);
    let title = list_title(runs.len(), inner_w);
    draw_line(buffer, inner_x, y + 1, &title, inner_w);
    let list_y = y + 2;
    let list_h = height.saturating_sub(3);
    if runs.is_empty() {
        let mut line = Line::new();
        push_span(
            &mut line,
            "No runs recorded for this chat yet.",
            Style::new().fg(Role::Secondary),
        );
        draw_line(buffer, inner_x, list_y, &fit_line(&line, inner_w), inner_w);
        return;
    }
    let start = (selected + 1).saturating_sub(list_h);
    for (offset, run) in runs.iter().skip(start).take(list_h).enumerate() {
        let index = start + offset;
        draw_run_row(
            buffer,
            app,
            run,
            index == selected,
            inner_x,
            list_y + offset,
            inner_w,
        );
    }
}

fn list_title(count: usize, width: usize) -> Line {
    let mut title = Line::new();
    push_span(
        &mut title,
        format!("Runs in this chat · {count}"),
        Style::new().fg(Role::Text).bold(),
    );
    push_span(
        &mut title,
        "  state and cost read from the channel's run records",
        Style::new().fg(Role::Tertiary),
    );
    fit_line(&title, width)
}

fn draw_run_row(
    buffer: &mut CellBuffer,
    app: &App,
    run: &RunSummary,
    selected: bool,
    x: usize,
    y: usize,
    width: usize,
) {
    let (glyph, word, role) = run_state_display(app, run);
    let base = if selected {
        Style::new().fg(Role::Text).bg(Role::Selection).bold()
    } else {
        Style::new().fg(Role::Secondary).bg(Role::Panel)
    };
    let mut line = Line::new();
    push_span(
        &mut line,
        if selected { "> " } else { "  " },
        Style::new().fg(Role::Primary).bold(),
    );
    push_span(
        &mut line,
        format!("{glyph} "),
        if selected {
            base
        } else {
            Style::new().fg(role).bold()
        },
    );
    push_span(
        &mut line,
        format!(
            "run {} · {} · {word} · {}",
            short_id(&run.id),
            crate::work::chats::truncate(&run.prompt, 30),
            cost_label(run)
        ),
        base,
    );
    draw_line(buffer, x, y, &fit_line(&line, width), width);
}

fn draw_selected_detail(
    buffer: &mut CellBuffer,
    app: &App,
    run: &RunSummary,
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
    let inner_x = x + 1;
    let inner_w = width.saturating_sub(2);
    let lines = selected_detail_lines(app, run, inner_w);
    for (index, line) in lines.iter().take(height.saturating_sub(2)).enumerate() {
        draw_line(
            buffer,
            inner_x,
            y + 1 + index,
            &fit_line(line, inner_w),
            inner_w,
        );
    }
}

fn selected_detail_lines(app: &App, run: &RunSummary, width: usize) -> Vec<Line> {
    let mut lines = Vec::new();
    push_wrapped(
        &mut lines,
        &format!("Run {} · {}", short_id(&run.id), run.prompt),
        Style::new().fg(Role::Text).bold(),
        width,
    );
    push_wrapped(
        &mut lines,
        &format!(
            "state {} · cost {} · bot {} · model {} · provider {}",
            run_word(&run.state),
            cost_label(run),
            app.bot_label(&run.bot_id),
            run.model.clone().unwrap_or_else(|| "unknown".into()),
            run.provider.clone().unwrap_or_else(|| "unknown".into())
        ),
        Style::new().fg(Role::Secondary),
        width,
    );
    let pending = app
        .work
        .approvals
        .iter()
        .find(|approval| approval.state == "pending" && approval.run_id == run.id);
    if let Some(approval) = pending {
        push_wrapped(
            &mut lines,
            &format!("waiting on you · approval {}", approval.id),
            Style::new().fg(Role::Warning),
            width,
        );
    } else if matches!(run.state.as_str(), "interrupted" | "cancelled") {
        push_wrapped(
            &mut lines,
            &format!(
                "this run ended {}; it is never shown as done",
                run_word(&run.state)
            ),
            Style::new().fg(Role::Warning),
            width,
        );
    }
    let mut hint_line = Line::new();
    push_span(
        &mut hint_line,
        "enter".to_string(),
        Style::new().fg(Role::Text).bg(Role::Raised).bold(),
    );
    push_span(
        &mut hint_line,
        " run detail and receipts".to_string(),
        Style::new().fg(Role::Secondary),
    );
    lines.push(hint_line);
    lines
}

fn cost_label(run: &RunSummary) -> String {
    if run.cost.known
        && let Some(amount) = run.cost.amount_usd
    {
        return format!("${amount:.4}");
    }
    "cost unknown".to_string()
}
