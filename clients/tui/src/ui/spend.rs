use crate::app::App;
use crate::cell::{CellBuffer, Line, Style, draw_line, push_span};
use crate::theme::Role;
use crate::ui::components::{PanelStyle, centered_x, draw_panel, fit_line};
use crate::ui::text::{chips_line, push_chip, push_wrapped};
use crate::work::run::short_id;
use crate::work::spend::{SpendView, format_cap, format_usd};
use crate::work::state::CapsEdit;

pub fn render(
    buffer: &mut CellBuffer,
    app: &App,
    width: usize,
    height: usize,
    scroll: usize,
    form: Option<&CapsEdit>,
) {
    let box_w = width.saturating_sub(4).clamp(20, 84);
    let box_h = height.saturating_sub(4).clamp(8, 28);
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
    let body_h = box_h.saturating_sub(2);
    let lines = match form {
        Some(form) => caps_form_lines(form, inner_w),
        None => spend_lines(app, &app.spend_view(), scroll, inner_w, body_h),
    };
    for (index, line) in lines.iter().take(body_h).enumerate() {
        draw_line(
            buffer,
            x + 2,
            y + 1 + index,
            &fit_line(line, inner_w),
            inner_w,
        );
    }
}

fn spend_lines(
    app: &App,
    view: &SpendView,
    scroll: usize,
    width: usize,
    height: usize,
) -> Vec<Line> {
    let before = spend_before(view, width);
    let after = spend_after(view, width);
    let reserve = before.len() + after.len();
    let rows_h = height.saturating_sub(reserve).max(1);
    let mut run_lines = run_rows(&view.runs, width);
    if !view.private_runs.is_empty() {
        let mut heading = Line::new();
        push_span(
            &mut heading,
            "Private runs · cost only (from budget.tick, no content)".to_string(),
            Style::new().fg(Role::Secondary).bold(),
        );
        run_lines.push(heading);
        run_lines.extend(run_rows(&view.private_runs, width));
    }
    let selected_start = scroll.min(run_lines.len().saturating_sub(rows_h));
    let mut lines = before;
    if run_lines.is_empty() {
        let mut line = Line::new();
        push_span(
            &mut line,
            "No runs recorded.",
            Style::new().fg(Role::Secondary),
        );
        lines.push(line);
    } else {
        for line in run_lines.iter().skip(selected_start).take(rows_h) {
            lines.push(line.clone());
        }
    }
    lines.extend(after);
    let _ = app;
    lines
}

fn spend_before(view: &SpendView, width: usize) -> Vec<Line> {
    let mut before = Vec::new();
    let mut title = Line::new();
    push_span(
        &mut title,
        "Spend · today",
        Style::new().fg(Role::Text).bold(),
    );
    before.push(title);
    let mut today = Line::new();
    push_span(
        &mut today,
        format!(
            "Today: {} · day cap {}",
            view.today.label(),
            format_cap(view.day_cap_usd)
        ),
        Style::new().fg(if view.today.has_unknown() {
            Role::Warning
        } else {
            Role::Success
        }),
    );
    before.push(today);
    if view.missing_today_details > 0 {
        push_wrapped(
            &mut before,
            &format!(
                "{} today run detail(s) could not be read; today is unknown, never $0.00.",
                view.missing_today_details
            ),
            Style::new().fg(Role::Warning),
            width,
        );
    }
    let mut heading = Line::new();
    push_span(
        &mut heading,
        "Per run · from run detail budget.tick records",
        Style::new().fg(Role::Secondary).bold(),
    );
    before.push(heading);
    before
}

fn spend_after(view: &SpendView, width: usize) -> Vec<Line> {
    let mut after = Vec::new();
    let mut unpriced = Line::new();
    push_span(
        &mut unpriced,
        format!("Unpriced runs: {} · shown as unknown", view.unpriced_runs),
        Style::new().fg(if view.unpriced_runs > 0 {
            Role::Warning
        } else {
            Role::Secondary
        }),
    );
    if view.today.missing || view.today.records == 0 {
        push_span(
            &mut unpriced,
            " · today not recorded — not $0.00",
            Style::new().fg(Role::Warning),
        );
    }
    after.push(unpriced);
    caps_lines(&mut after, view, width);
    let mut source = Line::new();
    push_span(
        &mut source,
        "Computed from run detail records + /v1/policy/caps at read time. Unpriced runs are never shown as $0.00.",
        Style::new().fg(Role::Tertiary),
    );
    for line in crate::cell::wrap_spans(&source, width) {
        after.push(line);
    }
    let hints = [("e", "edit caps"), ("j/k", "scroll"), ("esc", "close")];
    after.push(chips_line(width, &hints, &[false; 3]));
    after
}

fn run_rows(runs: &[crate::work::spend::RunSpend], width: usize) -> Vec<Line> {
    runs.iter()
        .map(|run| {
            let mut line = Line::new();
            push_span(
                &mut line,
                format!("{} ", short_id(&run.run_id)),
                Style::new().fg(Role::Text).bold(),
            );
            let spend_style = if run.spend.has_unknown() {
                Style::new().fg(Role::Warning)
            } else {
                Style::new().fg(Role::Success)
            };
            let label = if run.loaded {
                run.spend.label()
            } else {
                "unknown (detail not read)".to_string()
            };
            let left = format!(
                "{} · {} · {} · {}",
                run.bot_id,
                run.state,
                truncate(&run.prompt, 24),
                label
            );
            push_span(&mut line, left, spend_style);
            let right = format_usd_or_blank(run);
            if !right.is_empty() {
                let used = crate::cell::line_width(&line);
                let right_w = right.chars().count();
                if used + 1 + right_w <= width {
                    push_span(
                        &mut line,
                        " ".repeat(width - used - right_w),
                        Style::default(),
                    );
                    push_span(&mut line, right, spend_style);
                }
            }
            fit_line(&line, width)
        })
        .collect()
}

fn format_usd_or_blank(run: &crate::work::spend::RunSpend) -> String {
    if run.spend.known {
        run.spend.amount_usd.map(format_usd).unwrap_or_default()
    } else {
        String::new()
    }
}

fn caps_lines(lines: &mut Vec<Line>, view: &SpendView, width: usize) {
    if !view.caps_available {
        push_wrapped(
            lines,
            &format!(
                "Caps unavailable: {}",
                view.caps_reason.as_deref().unwrap_or("unknown reason")
            ),
            Style::new().fg(Role::Warning),
            width,
        );
        return;
    }
    let mut per_run = Line::new();
    push_span(
        &mut per_run,
        format!("Per-run cap: {}", format_cap(view.per_run_cap_usd)),
        Style::new().fg(Role::Secondary),
    );
    push_span(&mut per_run, "   ", Style::default());
    push_chip(&mut per_run, "e", "edit");
    lines.push(per_run);
    let mut per_day = Line::new();
    push_span(
        &mut per_day,
        format!(
            "Per-day cap: {} · {} used",
            format_cap(view.day_cap_usd),
            view.today.label()
        ),
        Style::new().fg(Role::Secondary),
    );
    push_span(&mut per_day, "   ", Style::default());
    push_chip(&mut per_day, "e", "edit");
    lines.push(per_day);
    for (class, amount) in &view.class_caps {
        let mut line = Line::new();
        push_span(
            &mut line,
            format!("Class cap {class}: {}", format_usd(*amount)),
            Style::new().fg(Role::Secondary),
        );
        lines.push(line);
    }
}

fn caps_form_lines(form: &CapsEdit, width: usize) -> Vec<Line> {
    let mut lines = Vec::new();
    let mut title = Line::new();
    push_span(
        &mut title,
        "Spend · edit policy caps",
        Style::new().fg(Role::Text).bold(),
    );
    lines.push(title);
    push_wrapped(
        &mut lines,
        "Empty field removes that cap (null). Values are USD. per_action_class_usd is preserved.",
        Style::new().fg(Role::Secondary),
        width,
    );
    lines.push(field_line("Per-run cap", &form.per_run, form.field == 0));
    lines.push(field_line("Per-day cap", &form.per_day, form.field == 1));
    if let Some(error) = &form.error {
        push_wrapped(
            &mut lines,
            &format!("error: {error}"),
            Style::new().fg(Role::Error),
            width,
        );
    }
    let hints = [("tab", "next field"), ("enter", "save"), ("esc", "cancel")];
    lines.push(chips_line(width, &hints, &[false; 3]));
    lines
}

fn field_line(label: &str, value: &str, focused: bool) -> Line {
    let mut line = Line::new();
    push_span(
        &mut line,
        format!("{label}: "),
        Style::new()
            .fg(if focused {
                Role::Focus
            } else {
                Role::Secondary
            })
            .bold(),
    );
    let text = if value.is_empty() { "not set" } else { value };
    push_span(
        &mut line,
        format!("[ {text} ]"),
        Style::new().fg(if focused { Role::Text } else { Role::Secondary }),
    );
    if focused {
        push_span(&mut line, "\u{258c}", Style::new().fg(Role::Focus).bold());
    }
    line
}

fn truncate(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_string();
    }
    let mut out: String = text.chars().take(limit.saturating_sub(1)).collect();
    out.push('…');
    out
}
