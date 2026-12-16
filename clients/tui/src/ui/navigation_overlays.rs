use crate::app::App;
use crate::cell::{CellBuffer, Line, Style, draw_line, push_span};
use crate::keys::{ACTIONS, GO_TO_ENTRIES};
use crate::theme::Role;
use crate::ui::components::{PanelStyle, centered_x, draw_panel, fit_line};
use crate::ui::text::chips_line;

pub fn render_new_chat(
    buffer: &mut CellBuffer,
    app: &App,
    width: usize,
    height: usize,
    selected: usize,
) {
    let bots = app.new_chat_bots();
    let box_w = width.saturating_sub(4).clamp(30, 52);
    let box_h = (bots.len() + 4).min(height.saturating_sub(2)).max(5);
    let x = centered_x(width, box_w);
    let y = centered_x(height, box_h);
    draw_menu(buffer, app, x, y, box_w, box_h);
    let inner_w = box_w.saturating_sub(4);
    draw_title(buffer, x + 2, y + 1, inner_w, "New chat · choose a bot");
    let content_h = box_h.saturating_sub(4);
    let target = selected.min(bots.len().saturating_sub(1));
    let start = (target + 1).saturating_sub(content_h);
    for (offset, bot) in bots.iter().skip(start).take(content_h).enumerate() {
        let index = start + offset;
        let selected_row = index == target;
        let base = row_style(selected_row);
        let presence = app.presence_for_bot(&bot.id);
        let glyph = crate::ui::status::presence_glyph(app.unicode, presence);
        let mut line = Line::new();
        push_span(
            &mut line,
            format!("{glyph} "),
            if selected_row {
                base
            } else {
                base.fg(crate::ui::status::presence_role(presence)).bold()
            },
        );
        push_span(&mut line, bot.name.clone(), base);
        push_span(
            &mut line,
            format!(" · {}", presence.word()),
            Style::new().fg(Role::Secondary),
        );
        draw_line(
            buffer,
            x + 2,
            y + 2 + offset,
            &fit_line(&line, inner_w),
            inner_w,
        );
    }
    draw_footer(
        buffer,
        x + 2,
        y + box_h - 2,
        inner_w,
        &[("j/k", "move"), ("enter", "choose"), ("esc", "close")],
    );
}

pub fn render_actions(
    buffer: &mut CellBuffer,
    app: &App,
    width: usize,
    height: usize,
    selected: usize,
) {
    let box_w = width.saturating_sub(4).clamp(30, 52);
    let box_h = (ACTIONS.len() + 4).min(height.saturating_sub(2)).max(5);
    let x = centered_x(width, box_w);
    let y = centered_x(height, box_h);
    draw_menu(buffer, app, x, y, box_w, box_h);
    let inner_w = box_w.saturating_sub(4);
    draw_title(buffer, x + 2, y + 1, inner_w, "Actions");
    let content_h = box_h.saturating_sub(4);
    let target = selected.min(ACTIONS.len().saturating_sub(1));
    let start = (target + 1).saturating_sub(content_h);
    for (offset, (label, description)) in ACTIONS.iter().skip(start).take(content_h).enumerate() {
        let index = start + offset;
        let base = row_style(index == target);
        let mut line = Line::new();
        push_span(&mut line, format!("{label} "), base);
        push_span(
            &mut line,
            format!("· {description}"),
            Style::new().fg(Role::Secondary),
        );
        draw_line(
            buffer,
            x + 2,
            y + 2 + offset,
            &fit_line(&line, inner_w),
            inner_w,
        );
    }
    draw_footer(
        buffer,
        x + 2,
        y + box_h - 2,
        inner_w,
        &[("j/k", "move"), ("enter", "choose"), ("esc", "close")],
    );
}

pub fn render_go_to(
    buffer: &mut CellBuffer,
    app: &App,
    width: usize,
    height: usize,
    selected: usize,
) {
    let box_w = width.saturating_sub(4).clamp(20, 48);
    let box_h = (GO_TO_ENTRIES.len() + 4)
        .min(height.saturating_sub(2))
        .max(5);
    let x = centered_x(width, box_w);
    let y = centered_x(height, box_h);
    draw_menu(buffer, app, x, y, box_w, box_h);
    let inner_w = box_w.saturating_sub(4);
    let mut title = Line::new();
    push_span(&mut title, "Go to", Style::new().fg(Role::Text).bold());
    push_span(
        &mut title,
        "  a number or letter jumps there",
        Style::new().fg(Role::Tertiary),
    );
    draw_line(buffer, x + 2, y + 1, &fit_line(&title, inner_w), inner_w);
    let content_h = box_h.saturating_sub(4);
    let target = selected.min(GO_TO_ENTRIES.len().saturating_sub(1));
    let start = (target + 1).saturating_sub(content_h);
    for (offset, (number, label)) in GO_TO_ENTRIES.iter().skip(start).take(content_h).enumerate() {
        let index = start + offset;
        let base = row_style(index == target);
        let mut line = Line::new();
        push_span(
            &mut line,
            number.to_string(),
            Style::new().fg(Role::Text).bg(Role::Raised).bold(),
        );
        push_span(
            &mut line,
            format!(" {label}"),
            if index == target {
                base
            } else {
                Style::new().fg(Role::Secondary).bg(Role::Panel)
            },
        );
        draw_line(
            buffer,
            x + 2,
            y + 2 + offset,
            &fit_line(&line, inner_w),
            inner_w,
        );
    }
    draw_footer(
        buffer,
        x + 2,
        y + box_h - 2,
        inner_w,
        &[("j/k", "move"), ("enter", "choose"), ("esc", "close")],
    );
}

fn draw_menu(buffer: &mut CellBuffer, app: &App, x: usize, y: usize, width: usize, height: usize) {
    draw_panel(
        buffer,
        x,
        y,
        width,
        height,
        PanelStyle::new(Role::Panel, Role::Focus, app.unicode, true),
    );
}

fn draw_title(buffer: &mut CellBuffer, x: usize, y: usize, width: usize, text: &str) {
    let mut line = Line::new();
    push_span(
        &mut line,
        text.to_string(),
        Style::new().fg(Role::Text).bold(),
    );
    draw_line(buffer, x, y, &fit_line(&line, width), width);
}

fn row_style(selected: bool) -> Style {
    if selected {
        Style::new().fg(Role::Text).bg(Role::Selection).bold()
    } else {
        Style::new().fg(Role::Secondary).bg(Role::Panel)
    }
}

fn draw_footer(buffer: &mut CellBuffer, x: usize, y: usize, width: usize, hints: &[(&str, &str)]) {
    let line = chips_line(width, hints, &vec![false; hints.len()]);
    draw_line(buffer, x, y, &fit_line(&line, width), width);
}
