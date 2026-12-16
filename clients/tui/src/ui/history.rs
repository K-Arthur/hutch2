use crate::api;
use crate::app::App;
use crate::cell::{CellBuffer, Line, Style, draw_line, line_width, push_span};
use crate::theme::Role;
use crate::ui::chrome::{reserve_footer, screen_frame};
use crate::ui::components::{PanelStyle, draw_panel, fit_line};
use crate::ui::status::{chat_presence, presence_glyph_for};
use crate::work::chats::Chat;
use crate::work::time::{format_rfc3339, now_secs, parse_rfc3339_secs, short_date, short_time};

const HINTS: [(&str, &str); 3] = [("j/k", "move"), ("enter", "resume"), ("esc", "back")];

enum Row {
    Heading(String),
    Chat(usize),
}

pub fn render(buffer: &mut CellBuffer, app: &App, width: usize, height: usize) {
    let frame = screen_frame(buffer, app, width, height);
    if frame.width < 16 || frame.height < 8 {
        return;
    }
    let content_bottom = reserve_footer(buffer, app, &frame, &HINTS, false);
    let inner_x = frame.x + 2;
    let inner_w = frame.width.saturating_sub(4);
    let chats = app.history_chats();
    let total = chats.len();
    let (start, end, selected, page) = if app.performance_mode && total > 0 {
        const PAGE: usize = 10;
        let selected = app.work.history_selected.min(total - 1);
        let page = selected / PAGE;
        let start = page * PAGE;
        let end = (start + PAGE).min(total);
        let pages = total.div_ceil(PAGE);
        (start, end, selected - start, Some((page + 1, pages)))
    } else {
        (0, total, app.work.history_selected, None)
    };
    let page_chats = &chats[start..end];
    let header_h = draw_header(buffer, app, total, page, inner_x, frame.y, inner_w);
    let mut y = frame.y + header_h + 1;
    if y >= content_bottom || inner_w < 20 {
        return;
    }
    draw_input(buffer, app, inner_x, y, inner_w);
    y += 4;
    if y >= content_bottom {
        return;
    }
    draw_list(
        buffer,
        app,
        page_chats,
        selected,
        inner_x,
        y,
        inner_w,
        content_bottom - y,
    );
}

fn draw_header(
    buffer: &mut CellBuffer,
    app: &App,
    total: usize,
    page: Option<(usize, usize)>,
    x: usize,
    y: usize,
    width: usize,
) -> usize {
    let usable = width.saturating_sub(2);
    let mut title = Line::new();
    push_span(&mut title, "History", Style::new().fg(Role::Text).bold());
    let mut right = format!("{total} saved chats · private chats are never listed");
    if let Some((current, pages)) = page {
        right.push_str(&format!(" · page {current}/{pages} · older pages in"));
    }
    let used = line_width(&title);
    if used + 2 + right.chars().count() <= usable {
        push_span(
            &mut title,
            " ".repeat(usable - used - right.chars().count()),
            Style::new(),
        );
        push_span(&mut title, right, Style::new().fg(Role::Secondary));
    } else {
        push_span(
            &mut title,
            format!("  {right}"),
            Style::new().fg(Role::Secondary),
        );
    }
    let mut subtitle = Line::new();
    push_span(
        &mut subtitle,
        "Resume reopens a chat exactly as it was left.",
        Style::new().fg(Role::Secondary),
    );
    let lines = [fit_line(&title, usable), fit_line(&subtitle, usable)];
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

fn draw_input(buffer: &mut CellBuffer, app: &App, x: usize, y: usize, width: usize) {
    draw_panel(
        buffer,
        x,
        y,
        width,
        3,
        PanelStyle::new(Role::Panel, Role::Focus, app.unicode, true),
    );
    let inner_w = width.saturating_sub(2);
    let mut line = Line::new();
    push_span(&mut line, "> ", Style::new().fg(Role::Primary).bold());
    let text = if app.work.history_filter.is_empty() {
        "search history…".to_string()
    } else {
        app.work.history_filter.clone()
    };
    push_span(
        &mut line,
        text,
        Style::new().fg(if app.work.history_filter.is_empty() {
            Role::Secondary
        } else {
            Role::Text
        }),
    );
    let cursor = if app.unicode { "▌" } else { "|" };
    push_span(&mut line, cursor, Style::new().fg(Role::Focus).bold());
    draw_line(buffer, x + 1, y + 1, &fit_line(&line, inner_w), inner_w);
}

#[allow(clippy::too_many_arguments)]
fn draw_list(
    buffer: &mut CellBuffer,
    app: &App,
    chats: &[Chat],
    selected: usize,
    x: usize,
    y: usize,
    width: usize,
    height: usize,
) {
    if height < 3 {
        return;
    }
    draw_panel(
        buffer,
        x,
        y,
        width,
        height,
        PanelStyle::new(Role::Panel, Role::Tertiary, app.unicode, false),
    );
    let inner_x = x + 1;
    let inner_w = width.saturating_sub(2);
    let inner_h = height.saturating_sub(2);
    if chats.is_empty() {
        let mut line = Line::new();
        let text = if app.work.history_filter.trim().is_empty() {
            "No saved chats. Private chats are never listed."
        } else {
            "No saved chats match that filter."
        };
        push_span(&mut line, text, Style::new().fg(Role::Secondary));
        draw_line(buffer, inner_x, y + 1, &fit_line(&line, inner_w), inner_w);
        return;
    }
    let rows = build_rows(app, chats, today_start_secs());
    let selected = selected.min(chats.len().saturating_sub(1));
    draw_history_rows(
        buffer,
        app,
        chats,
        &rows,
        inner_x,
        y + 1,
        inner_w,
        inner_h,
        selected,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_history_rows(
    buffer: &mut CellBuffer,
    app: &App,
    chats: &[Chat],
    rows: &[Row],
    x: usize,
    y: usize,
    width: usize,
    height: usize,
    selected: usize,
) {
    let selected_row = rows
        .iter()
        .position(|row| matches!(row, Row::Chat(index) if *index == selected))
        .unwrap_or(0);
    let start = if selected_row >= height {
        selected_row + 1 - height
    } else {
        0
    };
    let start = start.min(rows.len().saturating_sub(height));
    for (offset, row) in rows.iter().skip(start).take(height).enumerate() {
        let line = match row {
            Row::Heading(label) => heading_line(label, width),
            Row::Chat(index) => {
                if let Some(chat) = chats.get(*index) {
                    chat_line(app, chat, *index == selected, width)
                } else {
                    Line::new()
                }
            }
        };
        draw_line(buffer, x, y + offset, &fit_line(&line, width), width);
    }
}

fn build_rows(app: &App, chats: &[Chat], today_start: i64) -> Vec<Row> {
    let mut rows = Vec::new();
    let mut last_label = String::new();
    for (index, chat) in chats.iter().enumerate() {
        let created = latest_time(app, chat);
        let label = day_label(&created, today_start);
        if label != last_label {
            rows.push(Row::Heading(label.clone()));
            last_label = label;
        }
        rows.push(Row::Chat(index));
    }
    rows
}

fn heading_line(label: &str, width: usize) -> Line {
    let mut line = Line::new();
    push_span(
        &mut line,
        label.to_string(),
        Style::new().fg(Role::Tertiary).bold(),
    );
    fit_line(&line, width)
}

fn chat_line(app: &App, chat: &Chat, selected: bool, width: usize) -> Line {
    let presence = chat_presence(app, chat);
    let glyph = presence_glyph_for(app, presence);
    let base = if selected {
        Style::new().fg(Role::Text).bg(Role::Selection).bold()
    } else {
        Style::new().fg(Role::Secondary).bg(Role::Panel)
    };
    let created = latest_time(app, chat);
    let today_start = today_start_secs();
    let stamp = if parse_rfc3339_secs(&created).is_some_and(|secs| today_start - secs < 2 * 86_400)
    {
        short_time(&created)
    } else {
        short_date(&created)
    };
    let time_text = if stamp.is_empty() {
        "time unknown".to_string()
    } else {
        stamp
    };
    let mut line = Line::new();
    push_span(
        &mut line,
        if selected { "> " } else { "  " },
        Style::new().fg(Role::Primary).bold(),
    );
    push_span(
        &mut line,
        format!("{glyph} "),
        if selected {
            base
        } else {
            Style::new()
                .fg(crate::ui::status::presence_role(presence))
                .bold()
        },
    );
    push_span(
        &mut line,
        format!(
            "{} · {} · {}",
            app.bot_label(&chat.bot_id),
            chat.title,
            time_text
        ),
        base,
    );
    push_span(
        &mut line,
        format!(
            " · {} run{} · {}",
            chat.run_ids.len(),
            if chat.run_ids.len() == 1 { "" } else { "s" },
            chat_cost_label(app, chat)
        ),
        base,
    );
    fit_line(&line, width)
}

fn chat_cost_label(app: &App, chat: &Chat) -> String {
    if chat.run_ids.is_empty() {
        return "cost unknown".to_string();
    }
    let mut total = 0.0;
    for run_id in &chat.run_ids {
        let Some(run) = app.runs.iter().find(|run| &run.id == run_id) else {
            return "cost unknown".to_string();
        };
        if !run.cost.known {
            return "cost unknown".to_string();
        }
        let Some(amount) = run.cost.amount_usd else {
            return "cost unknown".to_string();
        };
        total += amount;
    }
    format_money(total)
}

fn format_money(amount: f64) -> String {
    if amount == 0.0 {
        "$0.000".to_string()
    } else if amount < 1.0 {
        format!("${amount:.3}")
    } else {
        format!("${amount:.2}")
    }
}

fn latest_time(app: &App, chat: &Chat) -> String {
    chat.run_ids
        .iter()
        .filter_map(|run_id| app.runs.iter().find(|run| &run.id == run_id))
        .map(|run| run.created_at.clone())
        .max()
        .unwrap_or_default()
}

fn day_label(created_at: &str, today_start: i64) -> String {
    let Some(secs) = parse_rfc3339_secs(created_at) else {
        return "OLDER".to_string();
    };
    let today_index = today_start.div_euclid(86_400);
    let created_index = secs.div_euclid(86_400);
    let diff = today_index - created_index;
    match diff {
        d if d <= 0 => "TODAY".to_string(),
        1 => "YESTERDAY".to_string(),
        2..=7 => "LAST 7 DAYS".to_string(),
        _ => "OLDER".to_string(),
    }
}

fn today_start_secs() -> i64 {
    let today = api::today_utc();
    parse_rfc3339_secs(&format!("{today}T00:00:00Z"))
        .or_else(|| parse_rfc3339_secs(&format_rfc3339(now_secs())))
        .unwrap_or(0)
}
