use crate::app::App;
use crate::cell::{CellBuffer, Line, Style, draw_line, line_width, push_span};
use crate::theme::Role;
use crate::ui::chrome::{reserve_footer, screen_frame};
use crate::ui::components::{PanelStyle, draw_panel, fit_line};
use crate::ui::text::push_wrapped;
use crate::work::models::{ModelChoice, ModelsView, RouterRule};

const HINTS: [(&str, &str); 6] = [
    ("j/k", "move"),
    ("enter/p", "pin for bot"),
    ("s", "next run"),
    ("1-5", "tabs"),
    ("r", "refresh"),
    ("esc", "back"),
];

enum Row {
    Heading(String),
    SubHeading(String),
    Rule(RouterRule),
    Note(String),
    Model { index: usize, choice: ModelChoice },
}

pub fn render(buffer: &mut CellBuffer, app: &App, width: usize, height: usize) {
    let frame = screen_frame(buffer, app, width, height);
    if frame.width < 16 || frame.height < 8 {
        return;
    }
    let content_bottom = reserve_footer(buffer, app, &frame, &HINTS, false);
    let inner_x = frame.x + 2;
    let inner_w = frame.width.saturating_sub(4);
    let header_h = draw_header(buffer, app, inner_x, frame.y, inner_w);
    let mut y = frame.y + header_h + 1;
    if y >= content_bottom || inner_w < 20 {
        return;
    }
    crate::ui::t5_common::settings_tabs(buffer, app, inner_x, y, inner_w, 2);
    y += 2;
    if y >= content_bottom {
        return;
    }
    let view = app.work.models.clone().unwrap_or_default();
    let info_h = draw_info(buffer, app, &view, inner_x, y, inner_w);
    y += info_h + 1;
    if y >= content_bottom {
        return;
    }
    let list_h = content_bottom.saturating_sub(y);
    draw_list(buffer, app, &view, inner_x, y, inner_w, list_h);
}

fn draw_header(buffer: &mut CellBuffer, app: &App, x: usize, y: usize, width: usize) -> usize {
    let bot_name = app
        .model_bot()
        .map(|bot| bot.name)
        .unwrap_or_else(|| "no bot selected".to_string());
    let usable = width.saturating_sub(2);
    let mut title = Line::new();
    push_span(
        &mut title,
        "Settings · Models & Router",
        Style::new().fg(Role::Text).bold(),
    );
    let right = format!("for {bot_name} · applies from next run");
    let used = line_width(&title);
    if used + 2 + right.chars().count() <= usable {
        push_span(
            &mut title,
            " ".repeat(usable - used - right.chars().count()),
            Style::new(),
        );
        push_span(&mut title, right, Style::new().fg(Role::Secondary));
    } else {
        push_span(
            &mut title,
            format!("  {right}"),
            Style::new().fg(Role::Secondary),
        );
    }
    let mut subtitle = Line::new();
    push_span(
        &mut subtitle,
        "Per-request routing picks difficulty models; prices come from provider metadata; unknown stays unknown.",
        Style::new().fg(Role::Secondary),
    );
    let lines = [fit_line(&title, usable), fit_line(&subtitle, usable)];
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
            &fit_line(line, width.saturating_sub(2)),
            width.saturating_sub(2),
        );
    }
    height
}

fn draw_info(
    buffer: &mut CellBuffer,
    app: &App,
    view: &ModelsView,
    x: usize,
    y: usize,
    width: usize,
) -> usize {
    let inner_w = width.saturating_sub(2);
    let lines = info_lines(app, view, inner_w);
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
            &fit_line(line, inner_w),
            inner_w,
        );
    }
    height
}

fn info_lines(app: &App, view: &ModelsView, width: usize) -> Vec<Line> {
    let provider = view
        .current_provider
        .clone()
        .unwrap_or_else(|| "provider unknown".to_string());
    let mut serving = Line::new();
    push_span(
        &mut serving,
        format!("NOW SERVING · {}", view.current_label()),
        Style::new().fg(Role::Text).bold(),
    );
    push_span(
        &mut serving,
        format!(" · {provider}"),
        Style::new().fg(Role::Secondary),
    );
    let mut lines = vec![fit_line(&serving, width)];
    match view.choices.iter().find(|choice| choice.current) {
        Some(choice) => {
            let mut stats = Line::new();
            let persistent = match (choice.persistent, view.current_persistent) {
                (true, true) => " · Persistent on",
                (true, false) => " · Persistent available",
                _ => "",
            };
            push_span(
                &mut stats,
                format!(
                    "{} · tier {} · {}{persistent}",
                    context_label(choice.context_length),
                    choice.tier,
                    choice.price_label()
                ),
                Style::new().fg(Role::Secondary),
            );
            lines.push(fit_line(&stats, width));
        }
        None => push_wrapped(
            &mut lines,
            "no live metadata entry for the current model",
            Style::new().fg(Role::Secondary),
            width,
        ),
    }
    if let Some(error) = &view.error {
        push_wrapped(
            &mut lines,
            &format!("metadata error: {error}"),
            Style::new().fg(Role::Warning),
            width,
        );
    }
    if let Some(blocked) = app.model_write_block() {
        push_wrapped(&mut lines, &blocked, Style::new().fg(Role::Warning), width);
    }
    lines
}

fn build_rows(view: &ModelsView) -> Vec<Row> {
    let mut rows = vec![Row::Heading("DIFFICULTY ROUTER".to_string())];
    if view.rules.is_empty() {
        rows.push(Row::Note(
            "no difficulty rules recorded in router.json".to_string(),
        ));
    } else {
        for rule in &view.rules {
            rows.push(Row::Rule(rule.clone()));
        }
    }
    rows.push(Row::Heading(
        "AVAILABLE MODELS · connected providers".to_string(),
    ));
    if view.choices.is_empty() {
        rows.push(Row::Note(
            "no models from live provider metadata; the client keeps no hand-set list".to_string(),
        ));
        return rows;
    }
    for (label, group) in view.groups() {
        rows.push(Row::SubHeading(label));
        for choice in group {
            let index = view
                .choices
                .iter()
                .position(|item| std::ptr::eq(item, choice))
                .unwrap_or(0);
            rows.push(Row::Model {
                index,
                choice: choice.clone(),
            });
        }
    }
    rows
}

fn draw_list(
    buffer: &mut CellBuffer,
    app: &App,
    view: &ModelsView,
    x: usize,
    y: usize,
    width: usize,
    height: usize,
) {
    if height < 3 {
        return;
    }
    let rows = build_rows(view);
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
    let inner_h = height.saturating_sub(2);
    let selected = app.work.models_selected;
    let selected_row = rows
        .iter()
        .position(|row| matches!(row, Row::Model { index, .. } if *index == selected))
        .unwrap_or(0);
    let start = if selected_row >= inner_h {
        selected_row + 1 - inner_h
    } else {
        0
    };
    let start = start.min(rows.len().saturating_sub(inner_h));
    for (offset, row) in rows.iter().skip(start).take(inner_h).enumerate() {
        let line = row_line(row, selected, inner_w);
        draw_line(
            buffer,
            inner_x,
            y + 1 + offset,
            &fit_line(&line, inner_w),
            inner_w,
        );
    }
}

fn row_line(row: &Row, selected: usize, width: usize) -> Line {
    match row {
        Row::Heading(text) => {
            let mut line = Line::new();
            push_span(
                &mut line,
                text.clone(),
                Style::new().fg(Role::Tertiary).bold(),
            );
            fit_line(&line, width)
        }
        Row::SubHeading(text) => {
            let mut line = Line::new();
            push_span(
                &mut line,
                text.clone(),
                Style::new().fg(Role::Primary).bold(),
            );
            fit_line(&line, width)
        }
        Row::Note(text) => {
            let mut line = Line::new();
            push_span(&mut line, text.clone(), Style::new().fg(Role::Secondary));
            fit_line(&line, width)
        }
        Row::Rule(rule) => {
            let target = match (&rule.provider, &rule.model) {
                (Some(provider), Some(model)) => format!("{provider}/{model}"),
                (Some(provider), None) => provider.clone(),
                (None, Some(model)) => model.clone(),
                (None, None) => "router".to_string(),
            };
            let mut line = Line::new();
            push_span(
                &mut line,
                format!("{} · {} → {target}", rule.difficulty, rule.tier),
                Style::new().fg(Role::Secondary),
            );
            if !rule.reason.trim().is_empty() {
                push_span(
                    &mut line,
                    format!("  {}", rule.reason),
                    Style::new().fg(Role::Tertiary),
                );
            }
            fit_line(&line, width)
        }
        Row::Model { index, choice } => model_line(choice, *index == selected, width),
    }
}

fn model_line(choice: &ModelChoice, selected: bool, width: usize) -> Line {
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
        if choice.current { "✓ " } else { "  " },
        if selected {
            base
        } else {
            Style::new().fg(Role::Success).bold()
        },
    );
    push_span(&mut line, choice.label(), base);
    let persistent = if choice.persistent {
        " · Persistent"
    } else {
        ""
    };
    push_span(
        &mut line,
        format!(
            " · {} · {} · {} · {}{persistent}",
            choice.provider_label,
            context_label(choice.context_length),
            choice.tier,
            choice.price_label()
        ),
        base,
    );
    fit_line(&line, width)
}

fn context_label(context: Option<u64>) -> String {
    let Some(tokens) = context else {
        return "ctx unknown".to_string();
    };
    if tokens >= 1_000_000 {
        format!("ctx {:.1}M", tokens as f64 / 1_000_000.0)
    } else if tokens >= 1_000 {
        format!("ctx {}k", tokens / 1_000)
    } else {
        format!("ctx {tokens}")
    }
}
