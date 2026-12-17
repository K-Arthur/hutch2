use crate::app::{App, Screen};
use crate::cell::{CellBuffer, Line, Style, draw_line, push_span};
use crate::glyphs::run_glyph;
use crate::theme::Role;
use crate::ui::components::fit_line;

const TAB_MIN: usize = 8;
const TAB_MAX: usize = 22;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TabHit {
    Tab(String),
}

struct TabLayout {
    start: usize,
    before: usize,
    after: usize,
    widths: Vec<usize>,
}

pub fn strip_height(app: &App, width: usize) -> usize {
    if app.screen == Screen::Chat && app.tab_entries().len() > 1 && width >= 16 {
        1
    } else {
        0
    }
}

pub fn render(buffer: &mut CellBuffer, app: &App, x: usize, y: usize, width: usize) -> usize {
    if strip_height(app, width) == 0 {
        return 0;
    }
    let entries = app.tab_entries();
    let titles: Vec<String> = entries
        .iter()
        .map(|entry| format!("{}{}", marker_for(app, &entry.id), entry.title))
        .collect();
    let active = entries.iter().position(|entry| entry.active);
    let layout = compute_layout(&titles, active, width);
    let mut cursor = x;
    if layout.before > 0 {
        cursor += draw_overflow(buffer, cursor, y, format!("<{}", layout.before));
    }
    for (offset, width_slot) in layout.widths.iter().enumerate() {
        let index = layout.start + offset;
        if let Some(entry) = entries.get(index) {
            draw_tab(buffer, &titles[index], entry.active, cursor, y, *width_slot);
            cursor += width_slot;
        }
    }
    if layout.after > 0 {
        draw_overflow(buffer, cursor, y, format!("{}>", layout.after));
    }
    1
}

pub fn hit_test(
    app: &App,
    main_x: usize,
    content_w: usize,
    col: usize,
    row: usize,
) -> Option<TabHit> {
    if row != 1 || strip_height(app, content_w) == 0 {
        return None;
    }
    let entries = app.tab_entries();
    let titles: Vec<String> = entries
        .iter()
        .map(|entry| format!("{}{}", marker_for(app, &entry.id), entry.title))
        .collect();
    let active = entries.iter().position(|entry| entry.active);
    let layout = compute_layout(&titles, active, content_w);
    let mut cursor = main_x + 2;
    if layout.before > 0 {
        cursor += overflow_width(layout.before);
    }
    for (offset, width_slot) in layout.widths.iter().enumerate() {
        if col >= cursor && col < cursor + width_slot {
            return entries
                .get(layout.start + offset)
                .cloned()
                .map(|entry| TabHit::Tab(entry.id));
        }
        cursor += width_slot;
    }
    None
}

fn marker_for(app: &App, id: &str) -> String {
    let Some(chat) = app.public_chats().into_iter().find(|chat| chat.id == id) else {
        return String::new();
    };
    let Some(run_id) = chat.run_ids.first() else {
        return String::new();
    };
    if app
        .work
        .approvals
        .iter()
        .any(|approval| approval.state == "pending" && &approval.run_id == run_id)
    {
        return if app.unicode {
            "◐ ".to_string()
        } else {
            "! ".to_string()
        };
    }
    let Some(run) = app.runs.iter().find(|run| &run.id == run_id) else {
        return String::new();
    };
    if !run.terminal {
        return format!("{} ", run_glyph(&run.state, app.unicode));
    }
    if app.screen == Screen::Chat && id == app.active_chat_id {
        return String::new();
    }
    if app.tabs.seen(id) != Some(run_id.as_str()) {
        return if run.state == "failed" || run.state == "interrupted" {
            format!("{} ", run_glyph(&run.state, app.unicode))
        } else if app.unicode {
            "• ".to_string()
        } else {
            "* ".to_string()
        };
    }
    String::new()
}

fn draw_tab(buffer: &mut CellBuffer, title: &str, active: bool, x: usize, y: usize, width: usize) {
    let bg = if active { Role::Selection } else { Role::Panel };
    let fg = if active { Role::Text } else { Role::Secondary };
    buffer.fill_rect(x, y, width, 1, ' ', Style::new().bg(bg));
    let prefix = if active { "▸ " } else { "  " };
    let room = width.saturating_sub(prefix.chars().count() + 1);
    let body = fit_title(title, room);
    let mut line = Line::new();
    push_span(
        &mut line,
        format!("{prefix}{body}"),
        Style::new().fg(fg).bg(bg).bold_if(active),
    );
    draw_line(buffer, x, y, &fit_line(&line, width), width);
}

fn fit_title(text: &str, max_chars: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= max_chars {
        return text.to_string();
    }
    if max_chars <= 1 {
        return chars.into_iter().take(max_chars).collect();
    }
    let mut out: String = chars.into_iter().take(max_chars - 1).collect();
    out.push('…');
    out
}

fn draw_overflow(buffer: &mut CellBuffer, x: usize, y: usize, text: String) -> usize {
    let width = text.chars().count() + 1;
    let mut line = Line::new();
    push_span(
        &mut line,
        format!("{text} "),
        Style::new().fg(Role::Tertiary).bold(),
    );
    draw_line(buffer, x, y, &line, width);
    width
}

fn overflow_width(count: usize) -> usize {
    count.to_string().len() + 2
}

fn compute_layout(titles: &[String], active: Option<usize>, available: usize) -> TabLayout {
    let count = titles.len();
    if count == 0 {
        return TabLayout {
            start: 0,
            before: 0,
            after: 0,
            widths: Vec::new(),
        };
    }
    let desired: Vec<usize> = titles
        .iter()
        .map(|title| (title.chars().count() + 3).clamp(TAB_MIN, TAB_MAX))
        .collect();
    if desired.iter().sum::<usize>() <= available {
        return TabLayout {
            start: 0,
            before: 0,
            after: 0,
            widths: desired,
        };
    }
    let active_idx = active.unwrap_or(0).min(count - 1);
    let mut visible = (available / TAB_MIN).max(1).min(count);
    loop {
        let start = active_idx
            .saturating_sub(visible.saturating_sub(1) / 2)
            .min(count - visible);
        let before = start;
        let after = count - start - visible;
        let markers = (if before > 0 {
            overflow_width(before)
        } else {
            0
        }) + (if after > 0 { overflow_width(after) } else { 0 });
        if visible * TAB_MIN + markers <= available || visible <= 1 {
            let widths =
                allocate_widths(&desired, start, visible, available.saturating_sub(markers));
            return TabLayout {
                start,
                before,
                after,
                widths,
            };
        }
        visible -= 1;
    }
}

fn allocate_widths(
    desired: &[usize],
    start: usize,
    visible: usize,
    slot_available: usize,
) -> Vec<usize> {
    let mut widths = vec![TAB_MIN; visible];
    if visible == 1 && slot_available < TAB_MIN {
        widths[0] = slot_available.max(1);
    }
    let mut extra = slot_available.saturating_sub(widths.iter().sum::<usize>());
    for (offset, width) in widths.iter_mut().enumerate() {
        if extra == 0 {
            break;
        }
        let cap = desired
            .get(start + offset)
            .copied()
            .unwrap_or(TAB_MIN)
            .saturating_sub(*width);
        let add = cap.min(extra);
        *width += add;
        extra -= add;
    }
    widths
}
