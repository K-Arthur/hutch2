//! The Routines screen's filter heading and empty state.

use crate::app::App;
use crate::cell::{CellBuffer, Line, Style, draw_line, push_span};
use crate::theme::Role;
use crate::ui::components::fit_line;
use crate::work::routines::RoutineView;

pub(super) fn routine_filter_line(app: &App) -> Line {
    let all = &app.work.routines_all;
    let count = |test: &dyn Fn(&RoutineView) -> bool| all.iter().filter(|row| test(row)).count();
    let on = count(&|row| !row.paused);
    let failing = count(&|row| row.outcome.as_ref().is_some_and(|o| o.status == "failed"));
    let needs = count(&|row| row.waiting_for_you);
    let paused = count(&|row| row.paused);
    let mut line = Line::new();
    push_span(
        &mut line,
        app.work.routines_filter.label(),
        Style::new().fg(Role::Text).bold(),
    );
    push_span(
        &mut line,
        format!(
            " · f filter · on {on} · failing {failing} · needs you {needs} · paused {paused} · {} shown",
            app.work.routines.len()
        ),
        Style::new().fg(Role::Secondary),
    );
    line
}

pub(super) fn draw_routine_empty(
    buffer: &mut CellBuffer,
    app: &App,
    x: usize,
    y: usize,
    width: usize,
) {
    let mut line = Line::new();
    let message = if app.work.routines_filter == crate::work::routines::RoutineFilter::All {
        "No routines configured: no bot has a cron schedule or event trigger, and no watcher source names a bot."
    } else {
        "No routines match this filter. Press f to change it."
    };
    push_span(&mut line, message, Style::new().fg(Role::Secondary));
    draw_line(buffer, x, y, &fit_line(&line, width), width);
}
