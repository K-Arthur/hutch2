use crate::app::App;
use crate::app::bot_settings::{RESIDENT_FACES, resident_display, resident_index};
use crate::cell::{CellBuffer, Line, draw_line};
use crate::model::BotView;
use crate::theme::Role;
use crate::ui::botface;
use crate::ui::chrome::{reserve_footer, screen_frame};
use crate::ui::components::{PanelStyle, draw_panel, fit_line};
use crate::ui::t5_common::{draw_header, keep_visible};
use crate::work::BotFieldKind;

#[path = "bot_settings_rows.rs"]
mod rows;
use rows::{
    edit_or, heading_with_right, push_autonomy_section, push_budget_section, push_row, row_line,
};

const HINTS: [(&str, &str); 6] = [
    ("↑↓", "move"),
    ("enter", "edit"),
    ("f", "cycle face"),
    ("space", "toggle"),
    ("d", "duplicate"),
    ("esc", "back"),
];

pub fn render(buffer: &mut CellBuffer, app: &App, width: usize, height: usize) {
    let frame = screen_frame(buffer, app, width, height);
    if frame.width < 16 || frame.height < 8 {
        return;
    }
    let content_bottom = reserve_footer(buffer, app, &frame, &HINTS, false);
    let inner_x = frame.x + 2;
    let inner_w = frame.width.saturating_sub(4);
    let Some(bot) = app.current_settings_bot().cloned() else {
        return;
    };
    let face_name = resident_display(&bot.face);
    let header_h = draw_header(
        buffer,
        app,
        inner_x,
        frame.y,
        inner_w,
        &format!("Assistants › {} · settings", bot.name),
        &format!("{face_name} · saves as you go"),
        &format!("Bot id: {} · shared in desktop & TUI", bot.id),
    );
    let mut y = frame.y + header_h + 1;
    if y >= content_bottom || inner_w < 20 {
        return;
    }
    let panel_h = content_bottom.saturating_sub(y);
    if panel_h < 4 {
        return;
    }
    draw_panel(
        buffer,
        inner_x,
        y,
        inner_w,
        panel_h,
        PanelStyle::new(Role::Panel, Role::Tertiary, app.unicode, false),
    );
    y += 1;
    let body_h = panel_h.saturating_sub(2);
    let body_w = inner_w.saturating_sub(2);
    draw_sections(buffer, app, &bot, inner_x + 1, y, body_w, body_h);
}

fn draw_sections(
    buffer: &mut CellBuffer,
    app: &App,
    bot: &BotView,
    x: usize,
    y: usize,
    w: usize,
    h: usize,
) {
    let (lines, ranges) = build_lines(app, bot, w);
    let selected = app.work.t6.bot_settings_selected.min(10);
    let (start_l, end_l) = ranges.get(selected).copied().unwrap_or((0, 0));
    let start = keep_visible(start_l, end_l, h);
    for (offset, line) in lines.iter().skip(start).take(h).enumerate() {
        draw_line(buffer, x, y + offset, &fit_line(line, w), w);
    }
    if start == 0 && h >= 5 && w >= 40 {
        let face_lines = botface::face_lines(&bot.face, app.presence_for_bot(&bot.id), app.unicode);
        for (i, fl) in face_lines.iter().enumerate() {
            draw_line(buffer, x + 1, y + 1 + i, &fit_line(fl, 9), 9);
        }
    }
}

fn build_lines(app: &App, bot: &BotView, w: usize) -> (Vec<Line>, Vec<(usize, usize)>) {
    let mut lines = Vec::new();
    let mut ranges = vec![(0, 0); 11];
    let idx = resident_index(&bot.face) + 1;
    let right = format!("{idx} of {} residents", RESIDENT_FACES.len());
    lines.push(heading_with_right("IDENTITY & RESIDENT FACE", &right, w));
    let pad = if w >= 40 { 12 } else { 0 };
    let name_val = edit_or(app, BotFieldKind::Name, &bot.name);
    push_row(
        &mut lines,
        &mut ranges,
        0,
        row_line(app, 0, pad, "Name", &name_val, "edit →", w),
    );
    let role_raw = bot.job_description.trim();
    let role_fallback = if role_raw.is_empty() {
        "no job description"
    } else {
        role_raw
    };
    let role_val = edit_or(app, BotFieldKind::Role, role_fallback);
    push_row(
        &mut lines,
        &mut ranges,
        1,
        row_line(app, 1, pad, "Role", &role_val, "edit →", w),
    );
    let face_val = format!(
        "{} · {} faces available",
        resident_display(&bot.face),
        RESIDENT_FACES.len()
    );
    push_row(
        &mut lines,
        &mut ranges,
        2,
        row_line(app, 2, pad, "Resident face", &face_val, "cycle →", w),
    );
    lines.push(Line::new());
    push_budget_section(app, bot, w, &mut lines, &mut ranges);
    lines.push(Line::new());
    push_autonomy_section(app, bot, w, &mut lines, &mut ranges);
    (lines, ranges)
}
