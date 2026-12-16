use crate::app::App;
use crate::cell::{CellBuffer, Line, Style, draw_line, push_span, wrap_text};
use crate::theme::Role;
use crate::ui::components::{PanelStyle, draw_panel, fit_line};
use crate::ui::status_line::{daemon_offline, daily_cap_reached};
use crate::ui::text::chips_line;

pub fn has_recovery_banner(app: &App) -> bool {
    daemon_offline(app) || daily_cap_reached(app)
}

pub fn banner_height(app: &App, width: usize) -> usize {
    if width < 24 || !has_recovery_banner(app) {
        return 0;
    }
    let mut h = 0usize;
    if daemon_offline(app) {
        h += 5;
    }
    if daily_cap_reached(app) {
        h += 5;
    }
    h
}

pub fn render(buffer: &mut CellBuffer, app: &App, x: usize, mut y: usize, width: usize) -> usize {
    if width < 24 {
        return 0;
    }
    let start_y = y;
    if daemon_offline(app) {
        y += draw_offline_card(buffer, app, x, y, width);
    }
    if daily_cap_reached(app) {
        y += draw_cap_card(buffer, app, x, y, width);
    }
    y - start_y
}

fn draw_offline_card(
    buffer: &mut CellBuffer,
    app: &App,
    x: usize,
    y: usize,
    width: usize,
) -> usize {
    let h = 5usize;
    draw_panel(
        buffer,
        x,
        y,
        width,
        h,
        PanelStyle::new(Role::Panel, Role::Error, app.unicode, true),
    );
    let inner_w = width.saturating_sub(4);
    let title = if app.status.as_ref().is_some_and(|s| s.is_crashed()) {
        "× DAEMON CRASHED"
    } else {
        "× DAEMON STOPPED"
    };
    let mut tline = Line::new();
    push_span(&mut tline, title, Style::new().fg(Role::Error).bold());
    draw_line(buffer, x + 2, y + 1, &fit_line(&tline, inner_w), inner_w);
    let msg = "Hutch daemon is not running, so queued work and approvals are paused.";
    let wrapped = wrap_text(msg, inner_w, Style::new().fg(Role::Secondary));
    if let Some(line) = wrapped.first() {
        draw_line(buffer, x + 2, y + 2, &fit_line(line, inner_w), inner_w);
    }
    let hints = [("s", "start daemon"), ("r", "retry connection")];
    let chips = chips_line(inner_w, &hints, &[false, false]);
    draw_line(buffer, x + 2, y + 3, &fit_line(&chips, inner_w), inner_w);
    h
}

fn draw_cap_card(buffer: &mut CellBuffer, app: &App, x: usize, y: usize, width: usize) -> usize {
    let h = 5usize;
    draw_panel(
        buffer,
        x,
        y,
        width,
        h,
        PanelStyle::new(Role::Panel, Role::Warning, app.unicode, true),
    );
    let inner_w = width.saturating_sub(4);
    let today = app.spend.as_ref().and_then(|s| s.today_usd).unwrap_or(0.0);
    let cap = app
        .caps
        .as_ref()
        .and_then(|c| c.caps.per_day_usd)
        .unwrap_or(0.0);
    let mut tline = Line::new();
    push_span(
        &mut tline,
        format!("◐ DAILY SPEND CAP REACHED · ${today:.2} / ${cap:.2}"),
        Style::new().fg(Role::Warning).bold(),
    );
    draw_line(buffer, x + 2, y + 1, &fit_line(&tline, inner_w), inner_w);
    let msg =
        "Cloud model runs paused until 00:00 or cap raised. Local Ollama ($0.00) still works.";
    let wrapped = wrap_text(msg, inner_w, Style::new().fg(Role::Secondary));
    if let Some(line) = wrapped.first() {
        draw_line(buffer, x + 2, y + 2, &fit_line(line, inner_w), inner_w);
    }
    let hints = [
        ("e", "raise daily cap"),
        ("o", "switch to local Ollama ($0.00)"),
    ];
    let chips = chips_line(inner_w, &hints, &[false, false]);
    draw_line(buffer, x + 2, y + 3, &fit_line(&chips, inner_w), inner_w);
    h
}
