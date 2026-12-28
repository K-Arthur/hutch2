use crate::app::{App, Screen};
use crate::cell::{CellBuffer, Line, Style, draw_line, line_width, push_span};
use crate::theme::Role;
use crate::ui::components::fit_line;
use crate::ui::status::{presence_glyph_for, presence_role};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SidebarTarget {
    NewChat,
    PrivateChat,
    Screen(Screen),
    Bot(String),
    Chat(String),
}

pub fn go_to_items(app: &App) -> Vec<(Screen, &'static str, String, bool)> {
    let pending = app
        .work
        .approvals
        .iter()
        .filter(|approval| approval.state == "pending")
        .count();
    let pending_badge = if pending > 0 {
        format!("{} {pending}", if app.unicode { "◐" } else { "!" })
    } else {
        String::new()
    };
    let bot_count = if app.bots.is_empty() {
        String::new()
    } else {
        app.bots.len().to_string()
    };
    vec![
        (Screen::Feed, "Feed", String::new(), false),
        (Screen::Activity, "Activity", pending_badge, pending > 0),
        (Screen::Assistants, "Assistants", bot_count, false),
        (
            Screen::Conversations,
            "Conversations",
            conversation_count(app),
            false,
        ),
        (Screen::Routines, "Routines", String::new(), false),
        (Screen::Files, "Files", String::new(), false),
        (Screen::Search, "Search", "/".to_string(), false),
        (Screen::History, "History", String::new(), false),
    ]
}

fn conversation_count(app: &App) -> String {
    match app.work.abc.conversations.len() {
        0 => String::new(),
        count => count.to_string(),
    }
}

pub fn draw_action_rows(
    buffer: &mut CellBuffer,
    app: &App,
    x: usize,
    w: usize,
    mut row: usize,
    bottom: usize,
) -> usize {
    let new_line = right_chip_line("+ New chat", "ctrl+n", Role::Text, Role::Sidebar, w, false);
    draw_row(buffer, x, &mut row, bottom, w, &new_line);
    let priv_icon = if app.unicode { "◇ " } else { "<> " };
    let priv_line = right_chip_line(
        &format!("{priv_icon}Private chat"),
        "ctrl+shift+p",
        Role::Secondary,
        Role::Sidebar,
        w,
        app.screen == Screen::PrivateChat,
    );
    draw_row(buffer, x, &mut row, bottom, w, &priv_line);
    row + 1
}

/// A GO TO row is lit for its own screen and the screens reached from it.
fn go_to_active(current: Screen, row: Screen) -> bool {
    current == row
        || (row == Screen::Assistants
            && matches!(
                current,
                Screen::BotSettings | Screen::BotPackages | Screen::AgentInstructions
            ))
        || (row == Screen::Conversations && current == Screen::Conversation)
}

pub fn draw_go_to(
    buffer: &mut CellBuffer,
    app: &App,
    x: usize,
    w: usize,
    mut row: usize,
    bottom: usize,
) -> usize {
    if !draw_title(buffer, x, &mut row, bottom, w, "GO TO", None) {
        return row;
    }
    for (screen, label, badge, warn) in go_to_items(app) {
        let active = go_to_active(app.screen, screen);
        let row_bg = if active {
            Role::Selection
        } else {
            Role::Sidebar
        };
        let fg = if active { Role::Text } else { Role::Secondary };
        let mut line = Line::new();
        let prefix = if active {
            if app.unicode { "▸ " } else { "> " }
        } else {
            "  "
        };
        push_span(
            &mut line,
            prefix,
            Style::new().fg(Role::Primary).bg(row_bg).bold(),
        );
        let label_style = if active {
            Style::new().fg(fg).bg(row_bg).bold()
        } else {
            Style::new().fg(fg).bg(row_bg)
        };
        push_span(&mut line, label, label_style);
        if !badge.is_empty() {
            let used = line_width(&line);
            let badge_w = badge.chars().count();
            if used + 1 + badge_w <= w {
                push_span(
                    &mut line,
                    " ".repeat(w - used - badge_w),
                    Style::new().bg(row_bg),
                );
                let badge_style = if warn {
                    Style::new().fg(Role::Warning).bg(Role::Raised).bold()
                } else {
                    Style::new().fg(Role::Tertiary).bg(row_bg)
                };
                push_span(&mut line, badge, badge_style);
            }
        }
        draw_row_bg(buffer, x, &mut row, bottom, w, &line, row_bg);
    }
    row + 1
}

pub fn draw_bots_section(
    buffer: &mut CellBuffer,
    app: &App,
    x: usize,
    w: usize,
    mut row: usize,
    bottom: usize,
    limit: usize,
) -> usize {
    if !draw_title(buffer, x, &mut row, bottom, w, "BOTS", Some("ctrl+b")) {
        return row;
    }
    for bot in app.bots.iter().take(limit) {
        let presence = app.presence_for_bot(&bot.id);
        let glyph = presence_glyph_for(app, presence);
        let role = presence_role(presence);
        let word = presence.word();
        let mut line = Line::new();
        push_span(
            &mut line,
            format!("{glyph} "),
            Style::new().fg(role).bg(Role::Sidebar).bold(),
        );
        push_span(
            &mut line,
            bot.name.clone(),
            Style::new().fg(Role::Text).bg(Role::Sidebar),
        );
        let word_w = word.chars().count();
        let name_w = 2 + bot.name.chars().count();
        if name_w + 1 + word_w <= w {
            push_span(
                &mut line,
                " ".repeat(w - name_w - word_w),
                Style::new().bg(Role::Sidebar),
            );
            push_span(&mut line, word, Style::new().fg(role).bg(Role::Sidebar));
        }
        draw_row(buffer, x, &mut row, bottom, w, &line);
    }
    row + 1
}

pub fn draw_chats_section(
    buffer: &mut CellBuffer,
    app: &App,
    x: usize,
    w: usize,
    mut row: usize,
    bottom: usize,
    limit: usize,
) -> usize {
    if !draw_title(buffer, x, &mut row, bottom, w, "CHATS", Some("ctrl+p")) {
        return row;
    }
    for chat in app.public_chats().iter().take(limit) {
        let active = app.screen == Screen::Chat && chat.id == app.active_chat_id;
        let bg = if active {
            Role::Selection
        } else {
            Role::Sidebar
        };
        let label = if chat.kind == crate::work::chats::ChatKind::Main {
            "Main chat".to_string()
        } else {
            format!("Job · {}", chat.title)
        };
        let prefix = if active {
            if app.unicode { "▸ " } else { "> " }
        } else {
            "  "
        };
        let mut line = Line::new();
        push_span(
            &mut line,
            prefix,
            Style::new().fg(Role::Primary).bg(bg).bold(),
        );
        let style = if active {
            Style::new().fg(Role::Text).bg(bg).bold()
        } else {
            Style::new().fg(Role::Secondary).bg(bg)
        };
        push_span(&mut line, label, style);
        draw_row_bg(buffer, x, &mut row, bottom, w, &line, bg);
    }
    row + 1
}

pub fn draw_this_chat_section(
    buffer: &mut CellBuffer,
    app: &App,
    x: usize,
    w: usize,
    mut row: usize,
    bottom: usize,
) -> usize {
    if !draw_title(buffer, x, &mut row, bottom, w, "THIS CHAT", None) {
        return row;
    }
    let items = [
        format!("model {}", app.model_label()),
        format!("provider {}", app.provider_label()),
        app.spend_label(),
        format!("workspace {}", app.workspace_label()),
    ];
    for text in items {
        let mut line = Line::new();
        push_span(
            &mut line,
            text,
            Style::new().fg(Role::Secondary).bg(Role::Sidebar),
        );
        for part in crate::cell::wrap_spans(&line, w) {
            draw_row(buffer, x, &mut row, bottom, w, &part);
            if row >= bottom {
                return row;
            }
        }
    }
    row
}

pub(super) fn right_chip_line(
    label: &str,
    chip: &str,
    fg: Role,
    bg: Role,
    width: usize,
    bold: bool,
) -> Line {
    let mut line = Line::new();
    let mut style = Style::new().fg(fg).bg(bg);
    if bold {
        style = style.bold();
    }
    push_span(&mut line, label, style);
    let used = line_width(&line);
    let chip_w = chip.chars().count();
    if used + 1 + chip_w <= width {
        push_span(
            &mut line,
            " ".repeat(width - used - chip_w),
            Style::new().bg(bg),
        );
        push_span(
            &mut line,
            chip,
            Style::new().fg(Role::Text).bg(Role::Raised).bold(),
        );
    }
    line
}

fn draw_title(
    buffer: &mut CellBuffer,
    x: usize,
    row: &mut usize,
    bottom: usize,
    width: usize,
    title: &str,
    right: Option<&str>,
) -> bool {
    if *row >= bottom {
        return false;
    }
    let mut line = Line::new();
    push_span(
        &mut line,
        title,
        Style::new().fg(Role::Tertiary).bg(Role::Sidebar).bold(),
    );
    if let Some(hint) = right {
        let used = line_width(&line);
        let hint_w = hint.chars().count();
        if used + 1 + hint_w <= width {
            push_span(
                &mut line,
                " ".repeat(width - used - hint_w),
                Style::new().bg(Role::Sidebar),
            );
            push_span(
                &mut line,
                hint,
                Style::new().fg(Role::Tertiary).bg(Role::Sidebar),
            );
        }
    }
    draw_line(buffer, x, *row, &fit_line(&line, width), width);
    *row += 1;
    *row < bottom
}

fn draw_row(
    buffer: &mut CellBuffer,
    x: usize,
    row: &mut usize,
    bottom: usize,
    width: usize,
    line: &Line,
) {
    draw_row_bg(buffer, x, row, bottom, width, line, Role::Sidebar);
}

fn draw_row_bg(
    buffer: &mut CellBuffer,
    x: usize,
    row: &mut usize,
    bottom: usize,
    width: usize,
    line: &Line,
    bg: Role,
) {
    if *row >= bottom {
        return;
    }
    buffer.fill_rect(x, *row, width, 1, ' ', Style::new().bg(bg));
    draw_line(buffer, x, *row, &fit_line(line, width), width);
    *row += 1;
}
