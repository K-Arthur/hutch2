use crate::app::App;
use crate::cell::{CellBuffer, Line, Style, push_span};
use crate::theme::Role;
use crate::ui::components::fit_line;
use crate::ui::overlays::draw_scroll_panel;
use crate::ui::text::push_wrapped;

pub fn render_source(
    buffer: &mut CellBuffer,
    app: &App,
    width: usize,
    height: usize,
    title: &str,
    lines: &[String],
    scroll: usize,
) {
    let box_w = width.saturating_sub(4).clamp(20, 96);
    let inner_w = box_w.saturating_sub(4);
    let built = source_lines(lines, inner_w);
    draw_scroll_panel(
        buffer,
        app,
        width,
        height,
        box_w,
        title,
        &built,
        scroll,
        &[("j/k", "scroll"), ("esc", "close")],
    );
}

fn source_lines(lines: &[String], width: usize) -> Vec<Line> {
    let mut built = Vec::new();
    for raw in lines {
        if let Some((key, value)) = raw.split_once(": ") {
            let mut line = Line::new();
            push_span(
                &mut line,
                format!("{key}: "),
                Style::new().fg(Role::Secondary).bold(),
            );
            push_span(&mut line, value.to_string(), Style::new().fg(Role::Text));
            let wrapped = crate::cell::wrap_spans(&line, width);
            built.extend(wrapped);
        } else {
            push_wrapped(&mut built, raw, Style::new().fg(Role::Secondary), width);
        }
    }
    if built.is_empty() {
        built.push(Line::new());
    }
    built
}

pub fn render_deliverable(
    buffer: &mut CellBuffer,
    app: &App,
    width: usize,
    height: usize,
    index: usize,
    scroll: usize,
) {
    let box_w = width.saturating_sub(4).clamp(20, 96);
    let inner_w = box_w.saturating_sub(4);
    let lines = match app.work.deliverables.get(index) {
        Some(item) => deliverable_lines(item, inner_w),
        None => {
            let mut line = Line::new();
            push_span(
                &mut line,
                "this deliverable is no longer loaded",
                Style::new().fg(Role::Secondary),
            );
            vec![fit_line(&line, inner_w)]
        }
    };
    let title = app
        .work
        .deliverables
        .get(index)
        .map(|item| format!("Deliverable · {}", item.name))
        .unwrap_or_else(|| "Deliverable".to_string());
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

fn deliverable_lines(item: &crate::work::files::Deliverable, width: usize) -> Vec<Line> {
    let mut lines = deliverable_header_lines(item, width);
    lines.push(Line::new());
    deliverable_source_lines(item, width, &mut lines);
    lines.push(Line::new());
    deliverable_content_lines(item, width, &mut lines);
    lines
}

fn deliverable_header_lines(item: &crate::work::files::Deliverable, width: usize) -> Vec<Line> {
    let mut lines = Vec::new();
    let mut meta = Line::new();
    push_span(
        &mut meta,
        item.name.clone(),
        Style::new().fg(Role::Text).bold(),
    );
    push_span(
        &mut meta,
        format!("  · {}", item.state_word()),
        Style::new().fg(Role::Primary),
    );
    lines.extend(crate::cell::wrap_spans(&meta, width));
    push_wrapped(
        &mut lines,
        &format!(
            "kind {} · size {} · made by {} · {}",
            item.kind,
            item.size,
            item.author(),
            item.when
        ),
        Style::new().fg(Role::Secondary),
        width,
    );
    if !item.from_chat_title.is_empty() || !item.run_id.is_empty() {
        push_wrapped(
            &mut lines,
            &format!(
                "from chat {} ({}) · run {}",
                item.from_chat_title, item.from_chat_id, item.run_id
            ),
            Style::new().fg(Role::Secondary),
            width,
        );
    }
    if !item.prompt.trim().is_empty() {
        push_wrapped(
            &mut lines,
            "PROMPT",
            Style::new().fg(Role::Tertiary).bold(),
            width,
        );
        push_wrapped(
            &mut lines,
            item.prompt.trim(),
            Style::new().fg(Role::Text),
            width,
        );
    }
    lines
}

fn deliverable_source_lines(
    item: &crate::work::files::Deliverable,
    width: usize,
    lines: &mut Vec<Line>,
) {
    push_wrapped(
        lines,
        "SOURCES",
        Style::new().fg(Role::Tertiary).bold(),
        width,
    );
    if item.source_items.is_empty() {
        push_wrapped(
            lines,
            if item.sources.trim().is_empty() {
                "no sources recorded on the sidecar"
            } else {
                item.sources.trim()
            },
            Style::new().fg(Role::Secondary),
            width,
        );
        return;
    }
    for source in &item.source_items {
        let seq = source
            .seq
            .map(|value| format!("seq {value}"))
            .unwrap_or_else(|| "seq not recorded".to_string());
        push_wrapped(
            lines,
            &format!(
                "- {} · {} · {} · {}",
                source.kind, source.label, source.detail, seq
            ),
            Style::new().fg(Role::Secondary),
            width,
        );
    }
}

fn deliverable_content_lines(
    item: &crate::work::files::Deliverable,
    width: usize,
    lines: &mut Vec<Line>,
) {
    push_wrapped(
        lines,
        "CONTENT · READ-ONLY",
        Style::new().fg(Role::Tertiary).bold(),
        width,
    );
    if item.is_html() {
        push_wrapped(
            lines,
            "HTML preview is available in the Desktop Files panel; showing source.",
            Style::new().fg(Role::Secondary),
            width,
        );
    }
    if let Some(error) = &item.content_error {
        push_wrapped(
            lines,
            &format!("content unavailable: {error}"),
            Style::new().fg(Role::Warning),
            width,
        );
    } else if item.content.trim().is_empty() {
        push_wrapped(
            lines,
            if item.is_html() {
                "the draft HTML file is empty"
            } else {
                "the draft markdown file is empty"
            },
            Style::new().fg(Role::Secondary),
            width,
        );
    } else {
        for raw in item.content.lines() {
            push_wrapped(lines, raw, Style::new().fg(Role::Text), width);
        }
    }
}
