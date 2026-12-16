use crate::app::App;
use crate::cell::{CellBuffer, Line, Style, draw_line, line_width, push_span};
use crate::input::mention::{MentionKind, MentionState};
use crate::theme::Role;
use crate::ui::botface;
use crate::ui::components::{PanelStyle, draw_panel, fit_line};
use crate::ui::status::presence_role;

pub fn mention_height(app: &App) -> usize {
    let Some(state) = app.active_mention() else {
        return 0;
    };
    let rows = state.len().clamp(1, 4);
    rows + 4
}

pub fn render(buffer: &mut CellBuffer, app: &App, x: usize, y: usize, width: usize, height: usize) {
    let Some(state) = app.active_mention() else {
        return;
    };
    if width < 20 || height < 5 {
        return;
    }
    draw_panel(
        buffer,
        x,
        y,
        width,
        height,
        PanelStyle::new(Role::Panel, Role::Focus, app.unicode, true),
    );
    let inner_w = width.saturating_sub(4);
    draw_header(buffer, x + 2, y + 1, inner_w);
    let list_h = height.saturating_sub(4);
    draw_rows(buffer, app, &state, x + 2, y + 2, inner_w, list_h);
    let mut slash_bar = Line::new();
    push_span(
        &mut slash_bar,
        "/model · /posture · /theme · /compact · /private · /clear",
        Style::new().fg(Role::Tertiary),
    );
    draw_line(
        buffer,
        x + 2,
        y + height - 2,
        &fit_line(&slash_bar, inner_w),
        inner_w,
    );
}

fn draw_header(buffer: &mut CellBuffer, x: usize, y: usize, width: usize) {
    let mut line = Line::new();
    push_span(
        &mut line,
        "ADDRESS A BOT (@) · SLASH ACTIONS (/)",
        Style::new().fg(Role::Tertiary).bold(),
    );
    let right = "↑↓ select · tab insert";
    let used = line_width(&line);
    if used + 2 + right.chars().count() <= width {
        push_span(
            &mut line,
            " ".repeat(width - used - right.chars().count()),
            Style::new(),
        );
        push_span(&mut line, right, Style::new().fg(Role::Tertiary));
    }
    draw_line(buffer, x, y, &fit_line(&line, width), width);
}

fn draw_rows(
    buffer: &mut CellBuffer,
    app: &App,
    state: &MentionState,
    x: usize,
    y: usize,
    w: usize,
    h: usize,
) {
    if state.is_empty() {
        let mut line = Line::new();
        push_span(&mut line, "no matches", Style::new().fg(Role::Secondary));
        draw_line(buffer, x, y, &fit_line(&line, w), w);
        return;
    }
    let selected = app.work.t6.mention_selected.min(state.len() - 1);
    let start = (selected + 1).saturating_sub(h);
    match state.kind {
        MentionKind::Bot => {
            for (off, bot) in state.bots.iter().skip(start).take(h).enumerate() {
                draw_bot_row(buffer, app, bot, start + off == selected, x, y + off, w);
            }
        }
        MentionKind::Slash => {
            for (off, (cmd, desc)) in state.commands.iter().skip(start).take(h).enumerate() {
                draw_slash_row(buffer, cmd, desc, start + off == selected, x, y + off, w);
            }
        }
    }
}

fn draw_bot_row(
    buffer: &mut CellBuffer,
    app: &App,
    bot: &crate::model::BotView,
    active: bool,
    x: usize,
    y: usize,
    w: usize,
) {
    let bg = if active { Role::Selection } else { Role::Panel };
    let presence = app.presence_for_bot(&bot.id);
    let mut line = Line::new();
    push_span(
        &mut line,
        if active { "▸ " } else { "  " },
        Style::new().fg(Role::Primary).bg(bg).bold(),
    );
    line.extend(botface::inline_badge(
        &bot.face,
        presence,
        &format!("@{}", bot.name),
        app.unicode,
    ));
    if !bot.job_description.trim().is_empty() {
        push_span(
            &mut line,
            format!("  {}", bot.job_description.trim()),
            Style::new().fg(Role::Secondary).bg(bg),
        );
    }
    let word = presence.word();
    let used = line_width(&line);
    if used + 2 + word.len() <= w {
        push_span(
            &mut line,
            " ".repeat(w - used - word.len()),
            Style::new().bg(bg),
        );
        push_span(
            &mut line,
            word,
            Style::new().fg(presence_role(presence)).bg(bg),
        );
    }
    buffer.fill_rect(x, y, w, 1, ' ', Style::new().bg(bg));
    draw_line(buffer, x, y, &fit_line(&line, w), w);
}

fn draw_slash_row(
    buffer: &mut CellBuffer,
    cmd: &str,
    desc: &str,
    active: bool,
    x: usize,
    y: usize,
    w: usize,
) {
    let bg = if active { Role::Selection } else { Role::Panel };
    let mut line = Line::new();
    push_span(
        &mut line,
        if active { "▸ " } else { "  " },
        Style::new().fg(Role::Primary).bg(bg).bold(),
    );
    push_span(
        &mut line,
        format!("{cmd:<12}"),
        Style::new().fg(Role::Focus).bg(bg).bold(),
    );
    push_span(&mut line, desc, Style::new().fg(Role::Secondary).bg(bg));
    buffer.fill_rect(x, y, w, 1, ' ', Style::new().bg(bg));
    draw_line(buffer, x, y, &fit_line(&line, w), w);
}
