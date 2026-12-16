use crate::app::{App, Overlay};
use crate::cell::{CellBuffer, Line, Style, draw_line, push_span};
use crate::theme::Role;
use crate::ui::components::{PanelStyle, centered_x, draw_panel, fit_line};
use crate::ui::overlays::panels as panels_mod;
use crate::ui::spend;
use crate::ui::text::chips_line;

mod panels;

pub const HELP_ENTRIES: [(&str, &str); 23] = [
    ("ctrl+k", "open the command palette"),
    ("ctrl+p", "switch chat or bot"),
    (
        "ctrl+g",
        "go to Feed, Activity, Assistants, Routines, Files",
    ),
    ("ctrl+b", "toggle the sidebar"),
    ("ctrl+.", "spend overlay"),
    ("ctrl+shift+t", "cycle theme"),
    ("ctrl+/", "toggle this help"),
    (
        "ctrl+c",
        "stop the run; second press with nothing running offers quit",
    ),
    ("esc", "back out one level; stop a running run"),
    ("enter", "send the composer message"),
    ("shift+enter", "start a new composer line"),
    ("ctrl+e", "expand the composer"),
    ("j / k", "move between blocks"),
    ("g / shift+g", "jump to newest / oldest block"),
    ("x", "collapse or expand; revoke on standing rules"),
    ("s", "stop the focused run"),
    ("d", "open the diff on a coding run"),
    ("r", "open receipts for the focused run"),
    ("a / c / d", "approval: approve once / class / deny"),
    ("v", "view the full record of the focused approval"),
    ("tab", "move between a batch's items"),
    (
        "A",
        "approve the whole batch when the batch card is focused",
    ),
    ("q", "quit from the palette or help overlay"),
];

pub fn render(buffer: &mut CellBuffer, app: &App, width: usize, height: usize) {
    match &app.overlay {
        Overlay::None => {}
        Overlay::Help => render_help(buffer, app, width, height),
        Overlay::Palette { filter, selected } => {
            render_palette(buffer, app, width, height, filter, *selected)
        }
        Overlay::Switcher { selected } => render_switcher(buffer, app, width, height, *selected),
        Overlay::Spend { scroll, form } => {
            spend::render(buffer, app, width, height, *scroll, form.as_ref())
        }
        Overlay::GoTo { selected } => render_go_to(buffer, app, width, height, *selected),
        Overlay::Record {
            approval_id,
            scroll,
        } => panels_mod::record(buffer, app, width, height, approval_id, *scroll),
        Overlay::RuleEdit(edit) => panels_mod::rule_edit(buffer, app, width, height, edit),
        Overlay::RunRecord { run_id, scroll } => {
            panels_mod::run_record(buffer, app, width, height, run_id, *scroll)
        }
        Overlay::Receipt {
            run_id,
            receipt_id,
            scroll,
        } => panels_mod::receipt(buffer, app, width, height, run_id, receipt_id, *scroll),
        Overlay::FullDiff { run_id, scroll } => {
            panels_mod::full_diff(buffer, app, width, height, run_id, *scroll)
        }
    }
}

fn render_help(buffer: &mut CellBuffer, app: &App, width: usize, height: usize) {
    let box_w = width.saturating_sub(4).min(84);
    let visible_max = height.saturating_sub(4).max(1);
    let visible = HELP_ENTRIES.len().min(visible_max);
    let box_h = visible + 2;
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
    let max_start = HELP_ENTRIES.len().saturating_sub(visible);
    let start = app.work.help_scroll.min(max_start);
    draw_help_entries(
        buffer,
        x + 2,
        y + 1,
        box_w.saturating_sub(4),
        visible,
        start,
    );
}

fn draw_help_entries(
    buffer: &mut CellBuffer,
    x: usize,
    y: usize,
    width: usize,
    visible: usize,
    start: usize,
) {
    for (offset, (key, label)) in HELP_ENTRIES.iter().skip(start).take(visible).enumerate() {
        draw_hint_line(buffer, x, y + offset, width, key, label);
    }
}

fn draw_hint_line(
    buffer: &mut CellBuffer,
    x: usize,
    y: usize,
    width: usize,
    key: &str,
    label: &str,
) {
    let mut line = Line::new();
    push_span(
        &mut line,
        key,
        Style::new().fg(Role::Text).bg(Role::Raised).bold(),
    );
    push_span(&mut line, " ", Style::new().fg(Role::Secondary));
    push_span(&mut line, label, Style::new().fg(Role::Secondary));
    draw_line(buffer, x, y, &fit_line(&line, width), width);
}

fn render_palette(
    buffer: &mut CellBuffer,
    app: &App,
    width: usize,
    height: usize,
    filter: &str,
    selected: usize,
) {
    let entries = app.palette_entries(filter);
    let box_w = width.saturating_sub(4).min(62);
    let box_h = (entries.len() + 3).min(height.saturating_sub(2)).max(4);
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
    draw_palette_filter(buffer, x, y, box_w, filter);
    let visible = box_h.saturating_sub(3);
    let start = selected.saturating_sub(visible.saturating_sub(1));
    draw_palette_entries(buffer, x, y, box_w, &entries, start, visible, selected);
    if entries.is_empty() {
        let mut line = Line::new();
        push_span(&mut line, "no matches", Style::new().fg(Role::Secondary));
        draw_line(
            buffer,
            x + 2,
            y + 2,
            &fit_line(&line, box_w.saturating_sub(4)),
            box_w.saturating_sub(4),
        );
    }
}

fn draw_palette_filter(buffer: &mut CellBuffer, x: usize, y: usize, box_w: usize, filter: &str) {
    let mut filter_line = Line::new();
    push_span(
        &mut filter_line,
        "> ",
        Style::new().fg(Role::Primary).bold(),
    );
    push_span(
        &mut filter_line,
        if filter.is_empty() {
            "type to filter…"
        } else {
            filter
        },
        Style::new().fg(Role::Secondary),
    );
    draw_line(
        buffer,
        x + 2,
        y + 1,
        &fit_line(&filter_line, box_w.saturating_sub(4)),
        box_w.saturating_sub(4),
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_palette_entries(
    buffer: &mut CellBuffer,
    x: usize,
    y: usize,
    box_w: usize,
    entries: &[(String, crate::input::PaletteAction)],
    start: usize,
    visible: usize,
    selected: usize,
) {
    for (offset, (label, _)) in entries.iter().skip(start).take(visible).enumerate() {
        let index = start + offset;
        let style = if index == selected {
            Style::new().fg(Role::Text).bg(Role::Selection).bold()
        } else {
            Style::new().fg(Role::Secondary).bg(Role::Panel)
        };
        let mut line = Line::new();
        push_span(&mut line, label.clone(), style);
        draw_line(
            buffer,
            x + 2,
            y + 2 + offset,
            &fit_line(&line, box_w.saturating_sub(4)),
            box_w.saturating_sub(4),
        );
    }
}

fn render_switcher(
    buffer: &mut CellBuffer,
    app: &App,
    width: usize,
    height: usize,
    selected: usize,
) {
    let entries = app.switcher_entries();
    let box_w = width.saturating_sub(4).min(52);
    let box_h = (entries.len() + 2).min(height.saturating_sub(2)).max(3);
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
    for (index, entry) in entries.iter().enumerate().take(box_h.saturating_sub(2)) {
        let style = if index == selected {
            Style::new().fg(Role::Text).bg(Role::Selection).bold()
        } else {
            Style::new().fg(Role::Secondary).bg(Role::Panel)
        };
        let mut line = Line::new();
        push_span(&mut line, entry.clone(), style);
        draw_line(
            buffer,
            x + 2,
            y + 1 + index,
            &fit_line(&line, box_w.saturating_sub(4)),
            box_w.saturating_sub(4),
        );
    }
}

pub const GO_TO_ENTRIES: [(&str, &str); 5] = [
    ("1", "Feed"),
    ("2", "Activity"),
    ("3", "Assistants"),
    ("4", "Routines"),
    ("5", "Files"),
];

fn render_go_to(buffer: &mut CellBuffer, app: &App, width: usize, height: usize, selected: usize) {
    let box_w = width.saturating_sub(4).clamp(20, 48);
    let box_h = (GO_TO_ENTRIES.len() + 4)
        .min(height.saturating_sub(2))
        .max(4);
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
    let mut title = Line::new();
    push_span(&mut title, "Go to", Style::new().fg(Role::Text).bold());
    push_span(
        &mut title,
        "  a number or letter jumps there",
        Style::new().fg(Role::Tertiary),
    );
    draw_line(
        buffer,
        x + 2,
        y + 1,
        &fit_line(&title, box_w.saturating_sub(4)),
        box_w.saturating_sub(4),
    );
    draw_go_to_entries(
        buffer,
        x + 2,
        y + 2,
        box_w.saturating_sub(4),
        box_h.saturating_sub(4),
        selected,
    );
    let hints = [("j/k", "move"), ("enter", "choose"), ("esc", "close")];
    let line = chips_line(box_w.saturating_sub(4), &hints, &[false; 3]);
    draw_line(
        buffer,
        x + 2,
        y + box_h - 2,
        &fit_line(&line, box_w.saturating_sub(4)),
        box_w.saturating_sub(4),
    );
}

fn draw_go_to_entries(
    buffer: &mut CellBuffer,
    x: usize,
    y: usize,
    width: usize,
    visible: usize,
    selected: usize,
) {
    for (index, (number, label)) in GO_TO_ENTRIES.iter().enumerate().take(visible) {
        let style = if index == selected {
            Style::new().fg(Role::Text).bg(Role::Selection).bold()
        } else {
            Style::new().fg(Role::Secondary)
        };
        let mut line = Line::new();
        push_span(
            &mut line,
            number.to_string(),
            Style::new().fg(Role::Text).bg(Role::Raised).bold(),
        );
        push_span(&mut line, format!(" {label}"), style);
        draw_line(buffer, x, y + index, &fit_line(&line, width), width);
    }
}
