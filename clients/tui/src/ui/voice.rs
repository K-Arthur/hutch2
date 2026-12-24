use crate::app::App;
use crate::cell::{CellBuffer, Line, Style, draw_line, push_span};
use crate::theme::Role;
use crate::ui::components::fit_line;
use crate::work::voice_text;

pub const BAR_HEIGHT: usize = 2;

pub fn height(app: &App) -> usize {
    if app.work.voice.visible() {
        BAR_HEIGHT
    } else {
        0
    }
}

fn state_role(app: &App) -> Role {
    match app.work.voice.display_state() {
        "listening" | "speaking" => Role::Primary,
        "thinking" | "starting" | "interrupted" => Role::Focus,
        "muted" => Role::Warning,
        "error" => Role::Error,
        _ => Role::Secondary,
    }
}

fn first_line(app: &App) -> Line {
    let voice = &app.work.voice;
    let role = state_role(app);
    let mut line = Line::new();
    push_span(
        &mut line,
        format!(
            "voice {} {}",
            voice.state_glyph(app.unicode),
            voice.state_word()
        ),
        Style::new().fg(role).bg(Role::Panel).bold(),
    );
    if voice.error.is_some() {
        let code =
            voice_text::error_code(voice).map_or(String::new(), |code| format!(" \u{00b7} {code}"));
        push_span(
            &mut line,
            format!("{code} \u{00b7} esc dismiss"),
            Style::new().fg(Role::Secondary).bg(Role::Panel),
        );
    } else {
        push_span(
            &mut line,
            format!(" \u{00b7} {}", voice.mode_label()),
            Style::new().fg(Role::Secondary).bg(Role::Panel),
        );
    }
    if voice.ptt_held {
        push_span(
            &mut line,
            " \u{00b7} talking",
            Style::new().fg(Role::Primary).bg(Role::Panel).bold(),
        );
    }
    push_span(
        &mut line,
        format!(" \u{00b7} {}", voice.meter(app.unicode, 10)),
        Style::new().fg(role).bg(Role::Panel),
    );
    line
}

fn second_line(app: &App) -> Line {
    let voice = &app.work.voice;
    let mut line = Line::new();
    let role = if voice.error.is_some() {
        Role::Error
    } else if !voice.partial.trim().is_empty() {
        Role::Text
    } else {
        Role::Secondary
    };
    push_span(
        &mut line,
        voice.summary(),
        Style::new().fg(role).bg(Role::Panel),
    );
    line
}

pub fn render(buffer: &mut CellBuffer, app: &App, x: usize, y: usize, width: usize) {
    if width < 12 || !app.work.voice.visible() {
        return;
    }
    let inner_w = width.saturating_sub(2);
    buffer.fill_rect(x, y, width, BAR_HEIGHT, ' ', Style::new().bg(Role::Panel));
    draw_line(
        buffer,
        x + 1,
        y,
        &fit_line(&first_line(app), inner_w),
        inner_w,
    );
    draw_line(
        buffer,
        x + 1,
        y + 1,
        &fit_line(&second_line(app), inner_w),
        inner_w,
    );
}
