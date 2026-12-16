use crate::app::App;
use crate::cell::{Line, Style};
use crate::theme::Role;
use crate::ui::settings::{Entry, push_row};
use crate::ui::settings_common::{label_line, on_off, tint_selected};
use crate::ui::t5_common::{section_header, wrapped};

pub(crate) fn push_motion_rows(
    entries: &mut Vec<Entry>,
    ranges: &mut [(usize, usize)],
    app: &App,
    width: usize,
) {
    entries.push(Entry {
        line: section_header("MOTION · terminal-local modes", width),
    });
    push_row(entries, ranges, 7, row_performance(app, width));
    push_row(entries, ranges, 8, row_reduced(app, width));
    push_row(entries, ranges, 9, row_desktop_motion(app, width));
    push_row(entries, ranges, 10, row_density(app, width));
}

fn row_performance(app: &App, width: usize) -> Vec<Line> {
    let selected = app.work.settings_selected == 7;
    let mut lines = vec![label_line(
        "Performance mode",
        on_off(app.performance_mode),
        selected,
        width,
    )];
    let detail = "stills pulse, cursor blink and attention; chunks streamed text; sidebar on state changes only; pages history; compact density on · desktop/tui-preferences.json";
    for line in wrapped(detail, Style::new().fg(Role::Secondary), width) {
        lines.push(tint_selected(line, selected));
    }
    lines
}

fn row_reduced(app: &App, width: usize) -> Vec<Line> {
    let selected = app.work.settings_selected == 8;
    let mut lines = vec![label_line(
        "Reduced motion (system)",
        on_off(app.reduced_motion),
        selected,
        width,
    )];
    let detail = "prefers-reduced-motion signal: HUTCH_TUI_REDUCED_MOTION or the OS check; respected first and independently; performance mode never overrides it";
    for line in wrapped(detail, Style::new().fg(Role::Secondary), width) {
        lines.push(tint_selected(line, selected));
    }
    lines
}

fn row_desktop_motion(app: &App, width: usize) -> Vec<Line> {
    let selected = app.work.settings_selected == 9;
    let mut lines = vec![label_line(
        "Desktop-shared motion",
        "unavailable",
        selected,
        width,
    )];
    let detail = "no desktop or daemon store holds a desktop-shared motion setting in this build; stays shown honestly";
    for line in wrapped(detail, Style::new().fg(Role::Secondary), width) {
        lines.push(tint_selected(line, selected));
    }
    lines
}

fn row_density(app: &App, width: usize) -> Vec<Line> {
    let selected = app.work.settings_selected == 10;
    let value = if app.compact_density() {
        "compact"
    } else {
        "full"
    };
    let mut lines = vec![label_line("Display density", value, selected, width)];
    let detail = "ctrl+e also switches full and compact; compact is a view, not different data; performance mode turns it on and restores the prior density when off";
    for line in wrapped(detail, Style::new().fg(Role::Secondary), width) {
        lines.push(tint_selected(line, selected));
    }
    lines
}
