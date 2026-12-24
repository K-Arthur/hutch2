use crate::app::App;
use crate::cell::{CellBuffer, Line, Style, draw_line, push_span, wrap_spans, wrap_text};
use crate::theme::Role;
use crate::ui::chrome::{reserve_footer, screen_frame};
use crate::ui::components::{PanelStyle, draw_panel, fit_line};
use crate::ui::feed_cards::draw_cards;
use crate::ui::t5_common::draw_header;

mod rail;
mod why;

const HINTS: [(&str, &str); 8] = [
    ("j/k", "move"),
    ("enter", "open"),
    ("i", "why"),
    ("e", "edit instructions"),
    ("d", "discuss"),
    ("x", "close"),
    ("pgup/pgdn", "scroll"),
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
    let header_h = draw_header(
        buffer,
        app,
        inner_x,
        frame.y,
        inner_w,
        "Feed",
        "e edit instructions · d discuss · i why",
        "Records from the brief job, watchers and digest. Instructions are owned by the daemon with version history.",
    );
    let mut y = frame.y + header_h + 1;
    if y >= content_bottom || inner_w < 20 {
        return;
    }
    y = draw_meta(buffer, app, inner_x, y, inner_w, content_bottom);
    if y >= content_bottom {
        return;
    }
    if app.work.brief.is_none() {
        draw_empty_state(buffer, app, inner_x, y, inner_w, content_bottom - y);
        return;
    }
    let area_h = content_bottom.saturating_sub(y);
    if area_h < 3 {
        return;
    }
    draw_body(
        buffer,
        app,
        inner_x,
        y,
        inner_w,
        area_h,
        !frame.compact && inner_w >= 78,
    );
}

fn draw_body(
    buffer: &mut CellBuffer,
    app: &App,
    inner_x: usize,
    y: usize,
    inner_w: usize,
    area_h: usize,
    split: bool,
) {
    if split {
        draw_split(buffer, app, inner_x, y, inner_w, area_h);
    } else if app.work.feed_why_open {
        match app.feed_selected_card() {
            Some(card) => why::draw_why(
                buffer,
                app,
                inner_x,
                y,
                inner_w,
                area_h,
                &card,
                app.work.feed_why_scroll,
            ),
            None => rail::draw_rail(buffer, app, inner_x, y, inner_w, area_h),
        }
    } else {
        draw_cards(buffer, app, inner_x, y, inner_w, area_h);
    }
}

fn draw_split(
    buffer: &mut CellBuffer,
    app: &App,
    inner_x: usize,
    y: usize,
    inner_w: usize,
    area_h: usize,
) {
    let rail_w = 28;
    let cards_w = inner_w.saturating_sub(rail_w + 2);
    draw_cards(buffer, app, inner_x, y, cards_w, area_h);
    let right_x = inner_x + cards_w + 2;
    if app.work.feed_why_open {
        if let Some(card) = app.feed_selected_card() {
            why::draw_why(
                buffer,
                app,
                right_x,
                y,
                rail_w,
                area_h,
                &card,
                app.work.feed_why_scroll,
            );
        }
    } else {
        rail::draw_rail(buffer, app, right_x, y, rail_w, area_h);
    }
}

fn draw_meta(
    buffer: &mut CellBuffer,
    app: &App,
    x: usize,
    y: usize,
    width: usize,
    bottom: usize,
) -> usize {
    let lines = meta_lines(app, width);
    let mut cursor = y;
    for line in lines {
        if cursor >= bottom {
            break;
        }
        draw_line(buffer, x, cursor, &fit_line(&line, width), width);
        cursor += 1;
    }
    cursor
}

fn meta_lines(app: &App, width: usize) -> Vec<Line> {
    let looked = app
        .work
        .brief
        .as_ref()
        .map(|brief| {
            if !brief.prepared_at.trim().is_empty() {
                format!("{} {}", brief.prepared_at.trim(), brief.timezone)
            } else if !brief.scheduled_for_local.trim().is_empty() {
                format!("{} {}", brief.scheduled_for_local.trim(), brief.timezone)
            } else {
                "not recorded".to_string()
            }
        })
        .unwrap_or_else(|| "not yet".to_string());
    let next = match &app.work.feed_next_look {
        Some(look) => {
            if let Some(error) = &look.error {
                format!("unknown ({error})")
            } else if look.next_label.trim().is_empty() {
                "not recorded".to_string()
            } else if look.configured {
                look.next_label.clone()
            } else {
                format!("{} (default schedule)", look.next_label)
            }
        }
        None => "not loaded".to_string(),
    };
    let mut line = Line::new();
    push_span(
        &mut line,
        "LOOKED AT ",
        Style::new().fg(Role::Tertiary).bold(),
    );
    push_span(&mut line, looked, Style::new().fg(Role::Secondary));
    push_span(
        &mut line,
        " · NEXT LOOK ",
        Style::new().fg(Role::Tertiary).bold(),
    );
    push_span(&mut line, next, Style::new().fg(Role::Secondary));
    push_span(&mut line, " · ", Style::new().fg(Role::Tertiary));
    push_span(&mut line, app.spend_label(), Style::new().fg(Role::Text));
    let mut lines = wrap_spans(&line, width.max(1));
    if let Some(error) = &app.work.brief_error
        && app.work.brief.is_some()
    {
        lines.extend(wrap_text(
            &format!("brief refresh error: {error}"),
            width.max(1),
            Style::new().fg(Role::Warning),
        ));
    }
    lines
}

fn draw_empty_state(
    buffer: &mut CellBuffer,
    app: &App,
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
    let inner_w = width.saturating_sub(4);
    let lines = empty_state_lines(app, inner_w.max(1));
    let visible = height.saturating_sub(2);
    for (offset, line) in lines.iter().take(visible).enumerate() {
        draw_line(
            buffer,
            x + 2,
            y + 1 + offset,
            &fit_line(line, inner_w),
            inner_w,
        );
    }
}

fn empty_state_lines(app: &App, width: usize) -> Vec<Line> {
    let mut lines = instructions_state_lines(app, width);
    lines.extend(brief_state_lines(app, width));
    lines
}

fn instructions_state_lines(app: &App, width: usize) -> Vec<Line> {
    let instructions = app.work.feed_instructions.as_ref();
    let has_instructions = instructions.is_some_and(|view| view.exists);
    let heading = if has_instructions {
        "Your Feed instructions"
    } else {
        "Tell Hutch what to look for"
    };
    let mut header = Line::new();
    push_span(
        &mut header,
        format!("◎ {heading}"),
        Style::new().fg(Role::Text).bold(),
    );
    let mut lines = wrap_spans(&header, width);
    let body = match instructions {
        Some(view) if view.exists => {
            let preview: String = view
                .content
                .lines()
                .filter(|line| !line.trim().is_empty())
                .take(3)
                .collect::<Vec<_>>()
                .join(" / ");
            format!("{preview}  · press e to edit or restore an earlier version")
        }
        Some(_) => "Hutch looks for things you care about and offers to do something with each one. Nothing happens until you say Let's do it. Press e to write your instructions."
            .to_string(),
        None => match &app.work.feed_instructions_error {
            Some(error) => format!("Feed instructions unavailable: {error}"),
            None => "Loading Feed instructions from the daemon".to_string(),
        },
    };
    let body_role = if app.work.feed_instructions_error.is_some() {
        Role::Warning
    } else {
        Role::Secondary
    };
    lines.extend(wrap_text(&body, width, Style::new().fg(body_role)));
    if instructions.is_some_and(|view| !view.exists) {
        lines.extend(starter_chip_lines(width));
    }
    lines
}

fn brief_state_lines(app: &App, width: usize) -> Vec<Line> {
    if let Some(message) = &app.work.brief_not_ready {
        return wrap_text(
            &format!("No morning brief has been produced yet ({message})."),
            width,
            Style::new().fg(Role::Tertiary),
        );
    }
    if let Some(error) = &app.work.brief_error {
        return wrap_text(
            &format!("The morning brief could not be read ({error}). No sample cards are drawn."),
            width,
            Style::new().fg(Role::Warning),
        );
    }
    if app.work.brief.is_none() && app.work.feed_instructions.is_some() {
        return wrap_text(
            "No morning brief is loaded yet. Cards appear once the brief job and watchers produce records.",
            width,
            Style::new().fg(Role::Tertiary),
        );
    }
    Vec::new()
}

fn starter_chip_lines(width: usize) -> Vec<Line> {
    let mut lines = Vec::new();
    let mut first = Line::new();
    push_span(
        &mut first,
        "STARTERS  ",
        Style::new().fg(Role::Tertiary).bold(),
    );
    for (index, starter) in crate::work::feed::STARTERS.iter().enumerate() {
        if index > 0 {
            push_span(&mut first, "  ", Style::new());
        }
        push_span(
            &mut first,
            format!("[ {starter} ]"),
            Style::new().fg(Role::Primary),
        );
    }
    lines.extend(wrap_spans(&first, width.max(1)));
    let mut hint = Line::new();
    push_span(&mut hint, "Press ", Style::new().fg(Role::Secondary));
    push_span(
        &mut hint,
        "e",
        Style::new().fg(Role::Text).bg(Role::Raised).bold(),
    );
    push_span(
        &mut hint,
        " to write your own instructions.",
        Style::new().fg(Role::Secondary),
    );
    lines.extend(wrap_spans(&hint, width.max(1)));
    lines
}
