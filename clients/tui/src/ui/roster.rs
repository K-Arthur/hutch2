use crate::app::App;
use crate::cell::{CellBuffer, Line, Style, draw_line, line_width, push_span};
use crate::model::BotView;
use crate::theme::Role;
use crate::ui::botface;
use crate::ui::chrome::{reserve_footer, screen_frame};
use crate::ui::components::{PanelStyle, draw_panel, fit_line};
use crate::ui::status::{presence_label_for, presence_role};
use crate::ui::text::push_wrapped;

const HINTS: [(&str, &str); 6] = [
    ("↑↓←→", "move"),
    ("enter", "open chat"),
    ("c", "settings"),
    ("a", "review"),
    ("n", "new bot"),
    ("esc", "back"),
];

/// The agent lifecycle keys, on their own row above the footer.
const LIFECYCLE: [(&str, &str); 7] = [
    ("m", "message"),
    ("e", "instructions"),
    ("t", "template"),
    ("d", "duplicate"),
    ("x", "archive"),
    ("v", "archived"),
    ("p", "packages"),
];

const CARD_H: usize = 7;
const CARD_GAP: usize = 1;
const FACE_W: usize = 9;

pub fn render(buffer: &mut CellBuffer, app: &App, width: usize, height: usize) {
    let frame = screen_frame(buffer, app, width, height);
    if frame.width < 16 || frame.height < 8 {
        return;
    }
    let content_bottom = reserve_footer(buffer, app, &frame, &HINTS, false).saturating_sub(1);
    let lifecycle = crate::ui::text::chips_line(frame.width.saturating_sub(4), &LIFECYCLE, &[]);
    draw_line(
        buffer,
        frame.x + 2,
        content_bottom,
        &fit_line(&lifecycle, frame.width.saturating_sub(4)),
        frame.width.saturating_sub(4),
    );
    let inner_x = frame.x + 2;
    let inner_w = frame.width.saturating_sub(4);
    let header_h = draw_header(buffer, app, inner_x, frame.y, inner_w);
    let grid_y = frame.y + header_h + 1;
    if grid_y >= content_bottom || inner_w < 20 {
        return;
    }
    let bots = &app.bots;
    if bots.is_empty() {
        draw_placeholder(
            buffer,
            inner_x,
            grid_y,
            inner_w,
            "No bots returned by /v1/bots.",
        );
        return;
    }
    let cols = if inner_w >= 70 { 2 } else { 1 };
    let gap = if cols == 2 { 2 } else { 0 };
    let card_w = (inner_w.saturating_sub(gap * (cols - 1))) / cols;
    let available_h = content_bottom.saturating_sub(grid_y);
    let row_h = CARD_H + CARD_GAP;
    let visible_rows = (available_h / row_h).max(1);
    let selected = app.work.roster_selected.min(bots.len() - 1);
    let selected_row = selected / cols;
    let start_row = if selected_row >= visible_rows {
        selected_row + 1 - visible_rows
    } else {
        0
    };
    let first = start_row * cols;
    let last = (first + visible_rows * cols).min(bots.len());
    for (index, bot) in bots.iter().enumerate().take(last).skip(first) {
        let offset = index - first;
        let row = offset / cols;
        let col = offset % cols;
        let x = inner_x + col * (card_w + gap);
        let y = grid_y + row * row_h;
        if y + CARD_H > content_bottom {
            break;
        }
        draw_card(buffer, app, bot, index == selected, x, y, card_w);
    }
}

fn draw_header(buffer: &mut CellBuffer, app: &App, x: usize, y: usize, width: usize) -> usize {
    let working = app
        .bots
        .iter()
        .filter(|bot| app.presence_for_bot(&bot.id).word() == "working")
        .count();
    let waiting = app
        .bots
        .iter()
        .filter(|bot| app.presence_for_bot(&bot.id).word() == "waiting on you")
        .count();
    let usable = width.saturating_sub(2);
    let lines = [
        header_title(app, usable, working, waiting),
        secondary_line(
            "Each bot keeps its own memory + About You; cross-reading only by an explicit grant.",
            usable,
        ),
    ];
    let height = lines.len() + 2;
    draw_panel(
        buffer,
        x,
        y,
        width,
        height,
        PanelStyle::new(Role::Panel, Role::Tertiary, app.unicode, false),
    );
    for (index, line) in lines.iter().enumerate() {
        draw_line(
            buffer,
            x + 1,
            y + 1 + index,
            &fit_line(line, width.saturating_sub(2)),
            width.saturating_sub(2),
        );
    }
    height
}

fn header_title(app: &App, width: usize, working: usize, waiting: usize) -> Line {
    let mut line = Line::new();
    push_span(
        &mut line,
        format!("Assistants · {} bots", app.bots.len()),
        Style::new().fg(Role::Text).bold(),
    );
    let right = format!(
        "{working} working · {waiting} waiting · {}",
        app.spend_label()
    );
    let used = line_width(&line);
    if used + 2 + right.chars().count() <= width {
        push_span(
            &mut line,
            " ".repeat(width - used - right.chars().count()),
            Style::new(),
        );
        push_span(&mut line, right, Style::new().fg(Role::Secondary));
    } else {
        push_span(
            &mut line,
            format!("  {right}"),
            Style::new().fg(Role::Secondary),
        );
    }
    fit_line(&line, width)
}

fn secondary_line(text: &str, width: usize) -> Line {
    let mut lines = Vec::new();
    push_wrapped(&mut lines, text, Style::new().fg(Role::Secondary), width);
    lines.into_iter().next().unwrap_or_default()
}

fn draw_card(
    buffer: &mut CellBuffer,
    app: &App,
    bot: &BotView,
    selected: bool,
    x: usize,
    y: usize,
    width: usize,
) {
    let presence = app.presence_for_bot(&bot.id);
    let border = if selected {
        Role::Focus
    } else if presence == crate::work::presence::Presence::Waiting {
        Role::Warning
    } else {
        Role::Tertiary
    };
    draw_panel(
        buffer,
        x,
        y,
        width,
        CARD_H,
        PanelStyle::new(Role::Panel, border, app.unicode, selected),
    );
    let face = botface::face_lines(&bot.face, app.presence_for_bot(&bot.id), app.unicode);
    for (index, line) in face.iter().take(CARD_H.saturating_sub(2)).enumerate() {
        draw_line(
            buffer,
            x + 1,
            y + 1 + index,
            &fit_line(line, FACE_W),
            FACE_W,
        );
    }
    let content_x = x + 1 + FACE_W + 2;
    let content_w = width.saturating_sub(FACE_W + 4);
    if content_w < 6 {
        return;
    }
    let lines = card_content(app, bot, selected, content_w);
    for (index, line) in lines.iter().take(CARD_H.saturating_sub(2)).enumerate() {
        draw_line(
            buffer,
            content_x,
            y + 1 + index,
            &fit_line(line, content_w),
            content_w,
        );
    }
}

fn card_content(app: &App, bot: &BotView, selected: bool, width: usize) -> Vec<Line> {
    let presence = app.presence_for_bot(&bot.id);
    let name_line = bot_name_line(app, bot, presence, selected, width);
    let mut role_line = Line::new();
    push_span(
        &mut role_line,
        if bot.job_description.trim().is_empty() {
            "no job description".to_string()
        } else {
            bot.job_description.trim().to_string()
        },
        Style::new().fg(Role::Secondary),
    );
    let mut model_line = Line::new();
    push_span(
        &mut model_line,
        format!("model {} · {}", model_label(bot), provider_label(bot)),
        Style::new().fg(Role::Secondary),
    );
    let mut memory_line = Line::new();
    push_span(
        &mut memory_line,
        memory_label(bot),
        Style::new().fg(Role::Secondary),
    );
    if bot.tools.as_ref().is_some_and(|tools| !tools.is_empty()) {
        push_span(
            &mut memory_line,
            format!(" · {} tools", bot.tools.as_ref().map_or(0, Vec::len)),
            Style::new().fg(Role::Tertiary),
        );
    }
    if let Some(origin) = crate::ui::abc_common::origin_label(app, &bot.id) {
        push_span(
            &mut memory_line,
            format!(" · {origin}"),
            Style::new().fg(Role::Tertiary),
        );
    }
    vec![
        name_line,
        role_line,
        model_line,
        memory_line,
        action_line(presence, width),
    ]
}

fn action_line(presence: crate::work::presence::Presence, width: usize) -> Line {
    let mut line = Line::new();
    let (key, label, role) = if presence == crate::work::presence::Presence::Waiting {
        ("a", " review", Role::Warning)
    } else {
        ("enter", " open chat", Role::Secondary)
    };
    push_span(
        &mut line,
        key,
        Style::new().fg(Role::Text).bg(Role::Raised).bold(),
    );
    push_span(&mut line, label, Style::new().fg(role));
    let right = "c settings";
    let used = line_width(&line);
    if used + 2 + right.len() <= width {
        push_span(
            &mut line,
            " ".repeat(width - used - right.len()),
            Style::new(),
        );
        push_span(
            &mut line,
            "c",
            Style::new().fg(Role::Text).bg(Role::Raised).bold(),
        );
        push_span(&mut line, " settings", Style::new().fg(Role::Secondary));
    }
    line
}

fn bot_name_line(
    app: &App,
    bot: &BotView,
    presence: crate::work::presence::Presence,
    selected: bool,
    width: usize,
) -> Line {
    let state = presence_label_for(app, presence);
    let mut name_line = Line::new();
    push_span(
        &mut name_line,
        if selected { "> " } else { "  " },
        Style::new().fg(Role::Primary).bold(),
    );
    push_span(
        &mut name_line,
        bot.name.clone(),
        Style::new().fg(Role::Text).bold(),
    );
    let used = line_width(&name_line);
    if used + 1 + state.chars().count() <= width {
        push_span(
            &mut name_line,
            " ".repeat(width - used - state.chars().count()),
            Style::new(),
        );
    } else {
        push_span(&mut name_line, " ", Style::new());
    }
    push_span(
        &mut name_line,
        state,
        Style::new().fg(presence_role(presence)).bold(),
    );
    name_line
}

fn model_label(bot: &BotView) -> String {
    bot.model
        .as_ref()
        .and_then(|model| model.model.clone())
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| "not configured".to_string())
}

fn provider_label(bot: &BotView) -> String {
    bot.model
        .as_ref()
        .and_then(|model| model.provider.clone())
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| "no provider".to_string())
}

fn memory_label(bot: &BotView) -> String {
    let shared = bot
        .memory
        .as_ref()
        .map(|memory| memory.shared_with.clone())
        .unwrap_or_default();
    if shared.is_empty() {
        "memory: this bot + About You · not shared".to_string()
    } else {
        format!(
            "memory: this bot + About You · shared with {}",
            shared.join(", ")
        )
    }
}

fn draw_placeholder(buffer: &mut CellBuffer, x: usize, y: usize, width: usize, text: &str) {
    let mut line = Line::new();
    push_span(&mut line, text, Style::new().fg(Role::Secondary));
    draw_line(buffer, x, y, &fit_line(&line, width), width);
}
