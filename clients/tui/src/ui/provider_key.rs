use crate::app::App;
use crate::cell::{CellBuffer, Line, Style, draw_line, push_span};
use crate::theme::Role;
use crate::ui::components::{PanelStyle, centered_x, draw_panel, fit_line};
use crate::ui::text::chips_line;

pub fn render(
    buffer: &mut CellBuffer,
    app: &App,
    width: usize,
    height: usize,
    provider: &str,
    input: &str,
    error: Option<&str>,
) {
    let box_w = width.saturating_sub(4).clamp(36, 72);
    let box_h = 10.min(height.saturating_sub(2)).max(8);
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
    draw_heading(buffer, x + 2, y + 1, inner_w);
    draw_provider(buffer, app, x + 2, y + 3, inner_w, provider);
    draw_input(buffer, app, x + 2, y + 4, inner_w, input);
    draw_note(buffer, x + 2, y + 5, inner_w);
    if let Some(error) = error {
        draw_error(buffer, x + 2, y + 6, inner_w, error);
    }
    draw_footer(buffer, x + 2, y + box_h - 2, inner_w);
}

fn draw_heading(buffer: &mut CellBuffer, x: usize, y: usize, width: usize) {
    let mut title = Line::new();
    push_span(
        &mut title,
        "Add or replace provider key",
        Style::new().fg(Role::Text).bold(),
    );
    draw_line(buffer, x, y, &fit_line(&title, width), width);
}

fn draw_provider(
    buffer: &mut CellBuffer,
    app: &App,
    x: usize,
    y: usize,
    width: usize,
    provider: &str,
) {
    let name = app.provider_display_name(provider);
    let mut line = Line::new();
    push_span(
        &mut line,
        format!("{name} ({provider})"),
        Style::new().fg(Role::Primary).bold(),
    );
    push_span(
        &mut line,
        " · tab changes the provider",
        Style::new().fg(Role::Secondary),
    );
    draw_line(buffer, x, y, &fit_line(&line, width), width);
}

fn draw_input(buffer: &mut CellBuffer, app: &App, x: usize, y: usize, width: usize, input: &str) {
    let masked = if input.is_empty() {
        "paste the key".to_string()
    } else {
        let dots = if app.unicode { "\u{2022}" } else { "*" };
        format!(
            "{}{}",
            dots.repeat(input.chars().count().min(48)),
            if app.unicode { "▌" } else { "|" }
        )
    };
    let mut field = Line::new();
    push_span(&mut field, "> ", Style::new().fg(Role::Primary).bold());
    push_span(
        &mut field,
        masked,
        Style::new().fg(if input.is_empty() {
            Role::Tertiary
        } else {
            Role::Text
        }),
    );
    draw_line(buffer, x, y, &fit_line(&field, width), width);
}

fn draw_note(buffer: &mut CellBuffer, x: usize, y: usize, width: usize) {
    let mut note_line = Line::new();
    push_span(
        &mut note_line,
        "Key goes to the daemon and stays in the OS keychain; never logged.",
        Style::new().fg(Role::Tertiary),
    );
    draw_line(buffer, x, y, &fit_line(&note_line, width), width);
}

fn draw_error(buffer: &mut CellBuffer, x: usize, y: usize, width: usize, error: &str) {
    let mut line = Line::new();
    push_span(&mut line, error.to_string(), Style::new().fg(Role::Warning));
    draw_line(buffer, x, y, &fit_line(&line, width), width);
}

fn draw_footer(buffer: &mut CellBuffer, x: usize, y: usize, width: usize) {
    let hints = [("tab", "provider"), ("enter", "connect"), ("esc", "cancel")];
    let flags = [false; 3];
    let footer = chips_line(width, &hints, &flags);
    draw_line(buffer, x, y, &fit_line(&footer, width), width);
}
