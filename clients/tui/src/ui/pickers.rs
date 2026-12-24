use crate::app::App;
use crate::app::bot_settings::RESIDENT_FACES;
use crate::app::pickers::POSTURES;
use crate::cell::{CellBuffer, Line, Style, draw_line, push_span};
use crate::theme::Role;
use crate::ui::components::{PanelStyle, centered_x, draw_panel, fit_line};
use crate::ui::text::chips_line;

pub fn render_model_picker(
    buffer: &mut CellBuffer,
    app: &App,
    width: usize,
    height: usize,
    filter: &str,
    selected: usize,
    for_next_run: bool,
) {
    let choices = app.picker_model_choices(filter);
    let box_w = width.saturating_sub(4).clamp(32, 74);
    let box_h = (choices.len() + 6)
        .min(height.saturating_sub(2))
        .clamp(7, 20);
    let x = centered_x(width, box_w);
    let y = centered_x(height, box_h);
    let style = PanelStyle::new(Role::Panel, Role::Focus, app.unicode, true);
    draw_panel(buffer, x, y, box_w, box_h, style);
    let inner_w = box_w.saturating_sub(4);
    let bot = app
        .model_bot()
        .map(|b| b.name)
        .unwrap_or_else(|| app.bot_name());
    let suffix = persistent_title_suffix(app, &choices, selected);
    let title = if for_next_run {
        format!("Model for next run ({bot}){suffix}")
    } else {
        format!("Model for {bot}{suffix}")
    };
    draw_modal_title(buffer, x + 2, y + 1, inner_w, &title);
    draw_filter_line(buffer, app, x + 2, y + 2, inner_w, filter);
    draw_picker_choices(
        buffer,
        &choices,
        x + 2,
        y + 3,
        inner_w,
        box_h.saturating_sub(6),
        selected,
    );
    draw_modal_footer(
        buffer,
        x + 2,
        y + box_h,
        inner_w,
        "Prices come from the provider at request time. Unknown stays unknown.",
        &[
            ("↑↓", "move"),
            ("enter", "select"),
            ("p", "persistent"),
            ("s", "full list"),
            ("esc", "close"),
        ],
    );
}

fn persistent_title_suffix(
    app: &App,
    choices: &[crate::work::models::ModelChoice],
    selected: usize,
) -> String {
    let Some(choice) = choices.get(selected.min(choices.len().saturating_sub(1))) else {
        return String::new();
    };
    if !choice.persistent {
        return " · Persistent unavailable".to_string();
    }
    let state = if app.work.models_persistent {
        "on"
    } else {
        "off"
    };
    format!(" · Persistent {state}")
}

fn draw_modal_title(buffer: &mut CellBuffer, x: usize, y: usize, w: usize, title: &str) {
    let mut tline = Line::new();
    push_span(&mut tline, title, Style::new().fg(Role::Text).bold());
    draw_line(buffer, x, y, &fit_line(&tline, w), w);
}

fn draw_modal_footer(
    buffer: &mut CellBuffer,
    x: usize,
    bottom_y: usize,
    w: usize,
    note: &str,
    hints: &[(&str, &str)],
) {
    let mut nline = Line::new();
    push_span(&mut nline, note, Style::new().fg(Role::Tertiary));
    draw_line(buffer, x, bottom_y - 3, &fit_line(&nline, w), w);
    let flags = vec![false; hints.len()];
    let footer = chips_line(w, hints, &flags);
    draw_line(buffer, x, bottom_y - 2, &fit_line(&footer, w), w);
}

fn draw_picker_choices(
    buffer: &mut CellBuffer,
    choices: &[crate::work::models::ModelChoice],
    x: usize,
    y: usize,
    inner_w: usize,
    list_h: usize,
    selected: usize,
) {
    let target = selected.min(choices.len().saturating_sub(1));
    let start = (target + 1).saturating_sub(list_h);
    if choices.is_empty() {
        let mut empty = Line::new();
        push_span(
            &mut empty,
            "no matching models",
            Style::new().fg(Role::Secondary),
        );
        draw_line(buffer, x, y, &fit_line(&empty, inner_w), inner_w);
        return;
    }
    for (off, choice) in choices.iter().skip(start).take(list_h).enumerate() {
        let active = start + off == target;
        let bg = if active { Role::Selection } else { Role::Panel };
        let mut line = Line::new();
        push_span(
            &mut line,
            if choice.current { "✓ " } else { "  " },
            Style::new().fg(Role::Success).bg(bg).bold(),
        );
        push_span(
            &mut line,
            choice.id.clone(),
            Style::new().fg(Role::Text).bg(bg).bold(),
        );
        let tag = if choice.current {
            "current"
        } else {
            &choice.tier
        };
        let persistent = if choice.persistent {
            " · Persistent"
        } else {
            ""
        };
        push_span(
            &mut line,
            format!(" · {} · {tag}{persistent}", choice.provider),
            Style::new().fg(Role::Secondary).bg(bg),
        );
        buffer.fill_rect(x, y + off, inner_w, 1, ' ', Style::new().bg(bg));
        draw_line(buffer, x, y + off, &fit_line(&line, inner_w), inner_w);
    }
}

#[allow(clippy::too_many_arguments)]
pub fn render_private_model_picker(
    buffer: &mut CellBuffer,
    app: &App,
    width: usize,
    height: usize,
    filter: &str,
    selected: usize,
) {
    let choices = app.private_model_choices(filter);
    let box_w = width.saturating_sub(4).clamp(32, 74);
    let box_h = (choices.len() + 7)
        .min(height.saturating_sub(2))
        .clamp(8, 20);
    let x = centered_x(width, box_w);
    let y = centered_x(height, box_h);
    let style = PanelStyle::new(Role::Panel, Role::Focus, app.unicode, true);
    draw_panel(buffer, x, y, box_w, box_h, style);
    let inner_w = box_w.saturating_sub(4);
    draw_modal_title(
        buffer,
        x + 2,
        y + 1,
        inner_w,
        "Private model · choose provider and model",
    );
    draw_filter_line(buffer, app, x + 2, y + 2, inner_w, filter);
    draw_picker_choices(
        buffer,
        &choices,
        x + 2,
        y + 3,
        inner_w,
        box_h.saturating_sub(7),
        selected,
    );
    draw_modal_footer(
        buffer,
        x + 2,
        y + box_h,
        inner_w,
        "Cloud provider sees the chat; warns before send. Nothing is saved.",
        &[("↑↓", "move"), ("enter", "choose"), ("esc", "close")],
    );
}

pub fn render_posture_switcher(
    buffer: &mut CellBuffer,
    app: &App,
    width: usize,
    height: usize,
    selected: usize,
) {
    let box_w = width.saturating_sub(4).clamp(32, 68);
    let box_h = (POSTURES.len() + 6).min(height.saturating_sub(2)).max(8);
    let x = centered_x(width, box_w);
    let y = centered_x(height, box_h);
    let style = PanelStyle::new(Role::Panel, Role::Focus, app.unicode, true);
    draw_panel(buffer, x, y, box_w, box_h, style);
    let inner_w = box_w.saturating_sub(4);
    draw_modal_title(buffer, x + 2, y + 1, inner_w, "Permission posture");
    draw_posture_rows(buffer, x + 2, y + 2, y + box_h, inner_w, selected);
    let mut barred = Line::new();
    push_span(
        &mut barred,
        "Pay and sign are barred in every posture.",
        Style::new().fg(Role::Warning),
    );
    draw_line(
        buffer,
        x + 2,
        y + box_h - 3,
        &fit_line(&barred, inner_w),
        inner_w,
    );
    let hints = [("↑↓", "move"), ("enter", "apply"), ("esc", "close")];
    draw_line(
        buffer,
        x + 2,
        y + box_h - 2,
        &fit_line(&chips_line(inner_w, &hints, &[false; 3]), inner_w),
        inner_w,
    );
}

fn draw_posture_rows(
    buffer: &mut CellBuffer,
    x: usize,
    start_y: usize,
    bottom_y: usize,
    inner_w: usize,
    selected: usize,
) {
    let target = selected.min(POSTURES.len() - 1);
    for (idx, (name, desc)) in POSTURES.iter().enumerate() {
        let row_y = start_y + idx;
        if row_y + 2 >= bottom_y {
            break;
        }
        let bg = if idx == target {
            Role::Selection
        } else {
            Role::Panel
        };
        let mut line = Line::new();
        push_span(
            &mut line,
            if idx == 0 { "✓ " } else { "  " },
            Style::new().fg(Role::Success).bg(bg).bold(),
        );
        push_span(&mut line, *name, Style::new().fg(Role::Text).bg(bg).bold());
        push_span(
            &mut line,
            format!(" · {desc}"),
            Style::new().fg(Role::Secondary).bg(bg),
        );
        if idx > 0 {
            push_span(
                &mut line,
                " · needs a daemon policy route",
                Style::new().fg(Role::Tertiary).bg(bg),
            );
        }
        buffer.fill_rect(x, row_y, inner_w, 1, ' ', Style::new().bg(bg));
        draw_line(buffer, x, row_y, &fit_line(&line, inner_w), inner_w);
    }
}

#[allow(clippy::too_many_arguments)]
pub fn render_new_bot(
    buffer: &mut CellBuffer,
    app: &App,
    width: usize,
    height: usize,
    name: &str,
    role: &str,
    face_index: usize,
    field: usize,
    error: Option<&str>,
) {
    let box_w = width.saturating_sub(4).clamp(32, 60);
    let box_h = 10usize.min(height.saturating_sub(2)).max(8);
    let x = centered_x(width, box_w);
    let y = centered_x(height, box_h);
    let style = PanelStyle::new(Role::Panel, Role::Focus, app.unicode, true);
    draw_panel(buffer, x, y, box_w, box_h, style);
    let inner_w = box_w.saturating_sub(4);
    draw_modal_title(buffer, x + 2, y + 1, inner_w, "New assistant · create bot");
    draw_new_bot_rows(buffer, x + 2, y + 3, inner_w, name, role, face_index, field);
    if let Some(err) = error {
        let mut e = Line::new();
        push_span(&mut e, format!("! {err}"), Style::new().fg(Role::Error));
        draw_line(buffer, x + 2, y + 6, &fit_line(&e, inner_w), inner_w);
    }
    let hints = [("tab", "field"), ("enter", "create"), ("esc", "cancel")];
    draw_line(
        buffer,
        x + 2,
        y + box_h - 2,
        &fit_line(&chips_line(inner_w, &hints, &[false; 3]), inner_w),
        inner_w,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_new_bot_rows(
    buffer: &mut CellBuffer,
    x: usize,
    y: usize,
    inner_w: usize,
    name: &str,
    role: &str,
    face_index: usize,
    field: usize,
) {
    let face = RESIDENT_FACES[face_index % RESIDENT_FACES.len()].1;
    let rows = [
        (
            "Name",
            format!("{name}{}", if field == 0 { "\u{258c}" } else { "" }),
        ),
        (
            "Role",
            format!("{role}{}", if field == 1 { "\u{258c}" } else { "" }),
        ),
        ("Face", format!("{face} (space/↑↓ cycle)")),
    ];
    for (idx, (label, val)) in rows.iter().enumerate() {
        let bg = if idx == field {
            Role::Selection
        } else {
            Role::Panel
        };
        let mut line = Line::new();
        push_span(
            &mut line,
            format!("{label:<6} "),
            Style::new().fg(Role::Secondary).bg(bg),
        );
        push_span(
            &mut line,
            val.clone(),
            Style::new().fg(Role::Text).bg(bg).bold(),
        );
        buffer.fill_rect(x, y + idx, inner_w, 1, ' ', Style::new().bg(bg));
        draw_line(buffer, x, y + idx, &fit_line(&line, inner_w), inner_w);
    }
}

fn draw_filter_line(
    buffer: &mut CellBuffer,
    app: &App,
    x: usize,
    y: usize,
    w: usize,
    filter: &str,
) {
    let mut line = Line::new();
    push_span(&mut line, "> ", Style::new().fg(Role::Primary).bold());
    let text = if filter.is_empty() {
        "type to filter…"
    } else {
        filter
    };
    let style = if filter.is_empty() {
        Style::new().fg(Role::Tertiary)
    } else {
        Style::new().fg(Role::Text)
    };
    push_span(&mut line, text, style);
    let cursor = if app.unicode { "▌" } else { "|" };
    push_span(&mut line, cursor, Style::new().fg(Role::Focus).bold());
    draw_line(buffer, x, y, &fit_line(&line, w), w);
}
