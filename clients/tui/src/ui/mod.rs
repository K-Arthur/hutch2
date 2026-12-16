pub mod activity;
pub mod approval;
pub mod chat;
pub mod chrome;
pub mod coding;
pub mod components;
pub mod first_run;
pub mod overlays;
pub mod run_detail;
pub mod sidebar;
pub mod spend;
pub mod start;
pub mod text;
pub mod transcript;

use crate::app::{App, Screen};
use crate::cell::{CellBuffer, Line, Style, draw_line, line_width, push_span};
use crate::theme::Role;
use crate::ui::components::{centered_x, fit_line};

pub fn render(app: &App, width: usize, height: usize) -> CellBuffer {
    let mut buffer = CellBuffer::new(width, height, Style::new());
    buffer.clear(Style::new().bg(Role::Ground));
    if width < 80 || height < 24 {
        draw_minimum_notice(&mut buffer, width, height);
        return buffer;
    }
    match app.screen {
        Screen::Start => start::render(&mut buffer, app, width, height),
        Screen::FirstRun => first_run::render(&mut buffer, app, width, height),
        Screen::Chat => chat::render(&mut buffer, app, width, height),
        Screen::Activity => activity::render(&mut buffer, app, width, height),
        Screen::RunDetail => run_detail::render(&mut buffer, app, width, height),
        Screen::Coding => coding::render(&mut buffer, app, width, height),
    }
    overlays::render(&mut buffer, app, width, height);
    buffer
}

fn draw_minimum_notice(buffer: &mut CellBuffer, width: usize, height: usize) {
    let mut line = Line::new();
    push_span(
        &mut line,
        format!("Hutch needs at least 80 by 24 cells (now {width} by {height})"),
        Style::new().fg(Role::Text),
    );
    let fitted = fit_line(&line, width.saturating_sub(2).max(1));
    let line_w = line_width(&fitted);
    draw_line(
        buffer,
        centered_x(width, line_w),
        height / 2,
        &fitted,
        line_w,
    );
}
