use crate::app::App;
use crate::cell::{CellBuffer, Line, Style, draw_line, line_width, push_span};
use crate::theme::Role;
use crate::ui::chrome::{reserve_footer, screen_frame};
use crate::ui::components::{PanelStyle, draw_panel, fit_line};
use crate::ui::overlays::draw_scroll_panel;
use crate::ui::text::push_wrapped;

const HINTS: [(&str, &str); 3] = [("j/k", "move"), ("enter", "open"), ("esc", "back")];

enum Row {
    Heading(String),
    Hit(usize),
    Note(String),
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
    draw_input(buffer, app, inner_x, y, inner_w);
    y += 4;
    if y >= content_bottom {
        return;
    }
    draw_results(buffer, app, inner_x, y, inner_w, content_bottom - y);
}

fn draw_header(buffer: &mut CellBuffer, app: &App, x: usize, y: usize, width: usize) -> usize {
    let usable = width.saturating_sub(2);
    let mut title = Line::new();
    push_span(&mut title, "Search", Style::new().fg(Role::Text).bold());
    let right = "chats · bots · runs · files · memory · private never appears";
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
        "Results open at the match.",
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

fn draw_input(buffer: &mut CellBuffer, app: &App, x: usize, y: usize, width: usize) {
    draw_panel(
        buffer,
        x,
        y,
        width,
        3,
        PanelStyle::new(Role::Panel, Role::Focus, app.unicode, true),
    );
    let inner_w = width.saturating_sub(2);
    let mut line = Line::new();
    push_span(&mut line, "> ", Style::new().fg(Role::Primary).bold());
    let empty = app.work.search_query.is_empty();
    push_span(
        &mut line,
        if empty {
            "Search everything".to_string()
        } else {
            app.work.search_query.clone()
        },
        Style::new().fg(if empty { Role::Secondary } else { Role::Text }),
    );
    let cursor = if app.unicode { "▌" } else { "|" };
    push_span(&mut line, cursor, Style::new().fg(Role::Focus).bold());
    draw_line(buffer, x + 1, y + 1, &fit_line(&line, inner_w), inner_w);
}

fn draw_results(
    buffer: &mut CellBuffer,
    app: &App,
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
    let inner_h = height.saturating_sub(2);
    if draw_query_placeholder(buffer, app, inner_x, y + 1, inner_w, inner_h) {
        return;
    }
    let rows = build_rows(app);
    draw_result_rows(
        buffer,
        app,
        &rows,
        inner_x,
        y + 1,
        inner_w,
        inner_h,
        app.work.search_selected,
    );
}

fn draw_query_placeholder(
    buffer: &mut CellBuffer,
    app: &App,
    x: usize,
    y: usize,
    width: usize,
    height: usize,
) -> bool {
    if app.work.search_query.trim().is_empty() {
        draw_message(
            buffer,
            x,
            y,
            width,
            height,
            &[
                "Search chats, bots, runs, files and memory together.",
                "Private chats never appear, in any form.",
            ],
        );
        return true;
    }
    if app.work.search_result.total == 0 {
        draw_message(
            buffer,
            x,
            y,
            width,
            height,
            &[
                "No matches",
                "Nothing public matches that search. Private chats are never searched.",
            ],
        );
        return true;
    }
    false
}

#[allow(clippy::too_many_arguments)]
fn draw_result_rows(
    buffer: &mut CellBuffer,
    app: &App,
    rows: &[Row],
    x: usize,
    y: usize,
    width: usize,
    height: usize,
    selected: usize,
) {
    let selected_row = rows
        .iter()
        .position(|row| matches!(row, Row::Hit(index) if *index == selected))
        .unwrap_or(0);
    let start = if selected_row >= height {
        selected_row + 1 - height
    } else {
        0
    };
    let start = start.min(rows.len().saturating_sub(height));
    let flat = app.work.search_result.flat();
    for (offset, row) in rows.iter().skip(start).take(height).enumerate() {
        let line = match row {
            Row::Heading(label) => heading_line(label, width),
            Row::Hit(index) => flat
                .get(*index)
                .map(|hit| hit_line(hit, *index == selected, width))
                .unwrap_or_default(),
            Row::Note(text) => {
                let mut line = Line::new();
                push_span(&mut line, text.clone(), Style::new().fg(Role::Warning));
                fit_line(&line, width)
            }
        };
        draw_line(buffer, x, y + offset, &fit_line(&line, width), width);
    }
}

fn draw_message(
    buffer: &mut CellBuffer,
    x: usize,
    y: usize,
    width: usize,
    height: usize,
    lines: &[&str],
) {
    for (index, text) in lines.iter().take(height).enumerate() {
        let mut line = Line::new();
        push_span(
            &mut line,
            text.to_string(),
            Style::new().fg(Role::Secondary),
        );
        draw_line(buffer, x, y + index, &fit_line(&line, width), width);
    }
}

fn build_rows(app: &App) -> Vec<Row> {
    let mut rows = Vec::new();
    if let Some(error) = &app.work.memory_error {
        rows.push(Row::Note(format!("memory unavailable: {error}")));
    }
    let mut flat_index = 0usize;
    for group in &app.work.search_result.groups {
        if group.hits.is_empty() {
            continue;
        }
        rows.push(Row::Heading(format!(
            "{} ({})",
            group.kind.label(),
            group.hits.len()
        )));
        for _ in &group.hits {
            rows.push(Row::Hit(flat_index));
            flat_index += 1;
        }
    }
    rows
}

fn heading_line(label: &str, width: usize) -> Line {
    let mut line = Line::new();
    push_span(
        &mut line,
        label.to_string(),
        Style::new().fg(Role::Tertiary).bold(),
    );
    fit_line(&line, width)
}

fn hit_line(hit: &crate::work::search::SearchHit, selected: bool, width: usize) -> Line {
    let base = if selected {
        Style::new().fg(Role::Text).bg(Role::Selection).bold()
    } else {
        Style::new().fg(Role::Secondary).bg(Role::Panel)
    };
    let title_style = if selected {
        base
    } else {
        Style::new().fg(Role::Text).bg(Role::Panel).bold()
    };
    let mut line = Line::new();
    push_span(
        &mut line,
        if selected { "> " } else { "  " },
        Style::new().fg(Role::Primary).bold(),
    );
    push_span(&mut line, hit.title.clone(), title_style);
    if !hit.subtitle.trim().is_empty() {
        push_span(
            &mut line,
            format!(" — {}", hit.subtitle),
            if selected {
                base
            } else {
                Style::new().fg(Role::Secondary).bg(Role::Panel)
            },
        );
    }
    fit_line(&line, width)
}

pub fn render_memory_overlay(
    buffer: &mut CellBuffer,
    app: &App,
    width: usize,
    height: usize,
    index: usize,
    scroll: usize,
) {
    let box_w = width.saturating_sub(4).clamp(24, 90);
    let inner_w = box_w.saturating_sub(4);
    let lines = match app.work.memory_docs.get(index) {
        Some(doc) => {
            let mut lines = Vec::new();
            push_wrapped(
                &mut lines,
                &format!("source: memory/{}", doc.source),
                Style::new().fg(Role::Tertiary),
                inner_w,
            );
            push_wrapped(
                &mut lines,
                doc.content.trim(),
                Style::new().fg(Role::Text),
                inner_w,
            );
            lines
        }
        None => {
            let mut lines = Vec::new();
            push_wrapped(
                &mut lines,
                "memory document is not loaded",
                Style::new().fg(Role::Secondary),
                inner_w,
            );
            lines
        }
    };
    let title = app
        .work
        .memory_docs
        .get(index)
        .map(|doc| format!("Memory · {}", doc.title))
        .unwrap_or_else(|| "Memory".to_string());
    draw_scroll_panel(
        buffer,
        app,
        width,
        height,
        box_w,
        &title,
        &lines,
        scroll,
        &[("j/k", "scroll"), ("esc", "close")],
    );
}
