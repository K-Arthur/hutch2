use crate::app::App;
use crate::cell::{CellBuffer, Line, Style, draw_line, push_span, wrap_spans};
use crate::theme::Role;
use crate::ui::components::{PanelStyle, draw_panel, fit_line};
use crate::ui::overlays::draw_scroll_panel;
use crate::ui::text::push_wrapped;
use crate::work::handoff::Handoff;

pub fn card_lines(app: &App, handoff: &Handoff, width: usize) -> Vec<Line> {
    let mut lines = Vec::new();
    let arrow = if app.unicode { "⇢" } else { "->" };
    let from = if handoff.from_chat.trim().is_empty() || handoff.from_chat == "main" {
        "MAIN CHAT".to_string()
    } else {
        handoff.from_chat.to_uppercase()
    };
    let mut header = Line::new();
    push_span(
        &mut header,
        format!("{arrow} HANDED OFF FROM {from}"),
        Style::new().fg(Role::Focus).bold(),
    );
    push_span(
        &mut header,
        "  only what is listed was passed",
        Style::new().fg(Role::Secondary),
    );
    lines.extend(wrap_spans(&header, width));
    for item in &handoff.items {
        let mut line = Line::new();
        push_span(&mut line, "· ", Style::new().fg(Role::Secondary));
        push_span(&mut line, item.label.clone(), Style::new().fg(Role::Text));
        lines.extend(wrap_spans(&line, width));
    }
    lines.push(footer_line(handoff, width));
    lines
}

fn footer_line(handoff: &Handoff, width: usize) -> Line {
    let source = if handoff.from_chat.trim().is_empty() {
        "source chat".to_string()
    } else if handoff.from_chat == "main" {
        "main chat".to_string()
    } else {
        handoff.from_chat.clone()
    };
    let mut line = Line::new();
    let text = format!("Nothing else from the {source} came with it.");
    push_span(&mut line, text.clone(), Style::new().fg(Role::Secondary));
    let hint_w = 14usize;
    let used = crate::cell::line_width(&line);
    if used + hint_w <= width {
        let spaces = width - used - hint_w;
        push_span(&mut line, " ".repeat(spaces), Style::new());
        push_span(
            &mut line,
            "v".to_string(),
            Style::new().fg(Role::Text).bg(Role::Raised).bold(),
        );
        push_span(&mut line, " view items", Style::new().fg(Role::Secondary));
    }
    line
}

pub fn card_height(app: &App, width: usize, handoff: &Handoff) -> usize {
    let inner_w = width.saturating_sub(2);
    card_lines(app, handoff, inner_w).len() + 2
}

pub fn render_card(
    buffer: &mut CellBuffer,
    app: &App,
    x: usize,
    y: usize,
    width: usize,
    handoff: &Handoff,
) -> usize {
    let inner_w = width.saturating_sub(2);
    let lines = card_lines(app, handoff, inner_w);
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

pub fn render_items_overlay(
    buffer: &mut CellBuffer,
    app: &App,
    width: usize,
    height: usize,
    chat_id: &str,
    scroll: usize,
) {
    let box_w = width.saturating_sub(4).clamp(24, 90);
    let chat = app.chats().into_iter().find(|chat| chat.id == chat_id);
    let lines = match chat.and_then(|chat| chat.handoff) {
        Some(handoff) => item_lines(app, &handoff, box_w.saturating_sub(4)),
        None => vec![plain_line("hand-off record is not loaded for this chat")],
    };
    draw_scroll_panel(
        buffer,
        app,
        width,
        height,
        box_w,
        "Hand-off items",
        &lines,
        scroll,
        &[("j/k", "scroll"), ("esc", "close")],
    );
}

fn item_lines(app: &App, handoff: &Handoff, width: usize) -> Vec<Line> {
    let mut lines = Vec::new();
    let arrow = if app.unicode { "→" } else { "->" };
    push_wrapped(
        &mut lines,
        &format!(
            "task: {} · {arrow} {} from {} · {} item(s) declared",
            handoff.task,
            handoff.to_bot,
            handoff.from_chat,
            handoff.items.len()
        ),
        Style::new().fg(Role::Secondary),
        width,
    );
    for (index, item) in handoff.items.iter().enumerate() {
        push_wrapped(
            &mut lines,
            &format!("item {} · id {}", index + 1, item.id),
            Style::new().fg(Role::Text).bold(),
            width,
        );
        push_wrapped(
            &mut lines,
            &format!("label: {}", item.label),
            Style::new().fg(Role::Text),
            width,
        );
        push_wrapped(
            &mut lines,
            &format!("content: {}", item.content),
            Style::new().fg(Role::Secondary),
            width,
        );
    }
    if handoff.items.is_empty() {
        let mut line = Line::new();
        push_span(
            &mut line,
            "the record declares no items",
            Style::new().fg(Role::Secondary),
        );
        lines.push(line);
    }
    lines
}

fn plain_line(text: &str) -> Line {
    let mut line = Line::new();
    push_span(
        &mut line,
        text.to_string(),
        Style::new().fg(Role::Secondary),
    );
    line
}
