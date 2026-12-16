use crate::app::{App, Focus, SetupMode};
use crate::cell::{CellBuffer, Line, Style, draw_line, push_span, wrap_text};
use crate::theme::Role;
use crate::ui::components::{PanelStyle, draw_hints, draw_panel, fit_line};

use super::steps::waiting_text;

pub(super) fn input_box_height(app: &App, box_w: usize) -> usize {
    let inner = box_w.saturating_sub(4).max(2);
    match app.setup_mode {
        SetupMode::ProviderKey | SetupMode::Local | SetupMode::Workspace => return 4,
        SetupMode::Idle => {}
    }
    if app.can_rename_bot() || app.can_create_bot() {
        return 4;
    }
    let lines = wrap_text(&waiting_text(app), inner, Style::new().fg(Role::Secondary));
    lines.len().max(1) + 2
}

pub(super) fn draw_input_box(
    buffer: &mut CellBuffer,
    app: &App,
    x: usize,
    y: usize,
    width: usize,
    unicode: bool,
) {
    match app.setup_mode {
        SetupMode::ProviderKey => draw_setup_input_box(
            buffer,
            x,
            y,
            width,
            unicode,
            "provider key",
            &app.masked_setup_input(),
            "enter connect \u{00b7} tab provider \u{00b7} esc cancel",
        ),
        SetupMode::Workspace => draw_setup_input_box(
            buffer,
            x,
            y,
            width,
            unicode,
            "workspace path",
            &app.setup_input,
            "enter save \u{00b7} esc cancel",
        ),
        SetupMode::Local => draw_hint_box(
            buffer,
            x,
            y,
            width,
            unicode,
            "local model",
            "press a number \u{00b7} tab switches \u{00b7} enter rescans \u{00b7} esc cancels",
        ),
        SetupMode::Idle => {
            if app.can_rename_bot() || app.can_create_bot() {
                draw_name_input_box(buffer, app, x, y, width, unicode);
            } else {
                draw_waiting_box(buffer, app, x, y, width, unicode);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_setup_input_box(
    buffer: &mut CellBuffer,
    x: usize,
    y: usize,
    width: usize,
    unicode: bool,
    label: &str,
    value: &str,
    hint: &str,
) {
    let inner = width.saturating_sub(4).max(2);
    draw_panel(
        buffer,
        x,
        y,
        width,
        4,
        PanelStyle::new(Role::Panel, Role::Focus, unicode, true),
    );
    let mut input = Line::new();
    push_span(
        &mut input,
        format!("{label}: "),
        Style::new().fg(Role::Secondary),
    );
    let text = if value.is_empty() { "(empty)" } else { value };
    push_span(&mut input, text.to_string(), Style::new().fg(Role::Text));
    push_span(
        &mut input,
        "\u{258c}",
        Style::new().fg(Role::Primary).bold(),
    );
    draw_line(buffer, x + 2, y + 1, &fit_line(&input, inner), inner);
    let mut hints = Line::new();
    push_span(
        &mut hints,
        hint.to_string(),
        Style::new().fg(Role::Secondary),
    );
    draw_line(buffer, x + 2, y + 2, &fit_line(&hints, inner), inner);
}

fn draw_hint_box(
    buffer: &mut CellBuffer,
    x: usize,
    y: usize,
    width: usize,
    unicode: bool,
    label: &str,
    hint: &str,
) {
    let inner = width.saturating_sub(4).max(2);
    draw_panel(
        buffer,
        x,
        y,
        width,
        4,
        PanelStyle::new(Role::Panel, Role::Focus, unicode, true),
    );
    let mut title = Line::new();
    push_span(
        &mut title,
        label.to_string(),
        Style::new().fg(Role::Primary).bold(),
    );
    draw_line(buffer, x + 2, y + 1, &fit_line(&title, inner), inner);
    let mut hints = Line::new();
    push_span(
        &mut hints,
        hint.to_string(),
        Style::new().fg(Role::Secondary),
    );
    draw_line(buffer, x + 2, y + 2, &fit_line(&hints, inner), inner);
}

fn draw_name_input_box(
    buffer: &mut CellBuffer,
    app: &App,
    x: usize,
    y: usize,
    width: usize,
    unicode: bool,
) {
    let inner = width.saturating_sub(4).max(2);
    let focused = app.focus == Focus::Composer;
    let border = if focused { Role::Focus } else { Role::Tertiary };
    draw_panel(
        buffer,
        x,
        y,
        width,
        4,
        PanelStyle::new(Role::Panel, border, unicode, focused),
    );
    let mut input = Line::new();
    push_span(&mut input, "> ", Style::new().fg(Role::Primary).bold());
    let placeholder = if app.can_rename_bot() {
        "type the assistant's name"
    } else {
        "type a name for your assistant"
    };
    let text = if app.rename_input.is_empty() {
        placeholder
    } else {
        app.rename_input.as_str()
    };
    let text_style = if app.rename_input.is_empty() {
        Style::new().fg(Role::Secondary)
    } else {
        Style::new().fg(Role::Text)
    };
    push_span(&mut input, text.to_string(), text_style);
    if focused {
        push_span(
            &mut input,
            "\u{258c}",
            Style::new().fg(Role::Primary).bold(),
        );
    }
    draw_line(buffer, x + 2, y + 1, &fit_line(&input, inner), inner);
    let action = if app.can_rename_bot() {
        "save name"
    } else {
        "create assistant"
    };
    draw_hints(buffer, x + 2, y + 2, inner, &[("enter", action)], 1, false);
}

fn draw_waiting_box(
    buffer: &mut CellBuffer,
    app: &App,
    x: usize,
    y: usize,
    width: usize,
    unicode: bool,
) {
    let inner = width.saturating_sub(4).max(2);
    let lines = wrap_text(&waiting_text(app), inner, Style::new().fg(Role::Secondary));
    let height = lines.len().max(1) + 2;
    draw_panel(
        buffer,
        x,
        y,
        width,
        height,
        PanelStyle::new(Role::Panel, Role::Tertiary, unicode, false),
    );
    for (index, line) in lines.iter().enumerate() {
        draw_line(buffer, x + 2, y + 1 + index, line, inner);
    }
}
