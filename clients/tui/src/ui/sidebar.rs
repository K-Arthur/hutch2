use crate::app::{App, Screen};
use crate::cell::{CellBuffer, Line, Style, draw_line, line_width, push_span};
use crate::glyphs::daemon_glyph;
use crate::theme::Role;
use crate::ui::components::fit_line;
use crate::ui::sidebar_sections::{
    SidebarTarget, draw_action_rows, draw_bots_section, draw_chats_section, draw_go_to,
    draw_this_chat_section, go_to_items, right_chip_line,
};

pub use crate::ui::sidebar_sections::SidebarTarget as ClickTarget;

pub fn render_sidebar(
    buffer: &mut CellBuffer,
    app: &App,
    x: usize,
    y: usize,
    width: usize,
    height: usize,
) {
    if width < 6 || height == 0 {
        return;
    }
    let bg = Style::new().bg(Role::Sidebar);
    buffer.fill_rect(x, y, width, height, ' ', bg);
    let sep = if app.unicode { '\u{2502}' } else { '|' };
    for row in y..y + height {
        buffer.set(
            x + width - 1,
            row,
            sep,
            Style::new().fg(Role::Tertiary).bg(Role::Sidebar),
        );
    }
    let inner_x = x + 1;
    let inner_w = width.saturating_sub(2);
    let bottom = y + height.saturating_sub(3);
    let (bot_limit, chat_limit) = if height < 34 { (3, 2) } else { (4, 3) };
    let mut row = draw_action_rows(buffer, app, inner_x, inner_w, y, bottom);
    row = draw_go_to(buffer, app, inner_x, inner_w, row, bottom);
    if row < bottom {
        row = draw_bots_section(buffer, app, inner_x, inner_w, row, bottom, bot_limit);
    }
    if row < bottom {
        row = draw_chats_section(buffer, app, inner_x, inner_w, row, bottom, chat_limit);
    }
    if row < bottom {
        let _ = draw_this_chat_section(buffer, app, inner_x, inner_w, row, bottom);
    }
    draw_footer(buffer, app, inner_x, inner_w, y, height);
}

pub fn sidebar_click_target(
    app: &App,
    click_y: usize,
    total_height: usize,
) -> Option<SidebarTarget> {
    let y = 1usize;
    let height = total_height.saturating_sub(1);
    if click_y < y || click_y >= y + height {
        return None;
    }
    if height >= 3 {
        let footer_top = y + height - 3;
        if click_y == footer_top {
            return Some(SidebarTarget::Screen(Screen::Settings));
        }
        if click_y == footer_top + 1 {
            return Some(SidebarTarget::Screen(Screen::Themes));
        }
        if click_y >= footer_top {
            return None;
        }
    }
    let (bot_limit, chat_limit) = if height < 34 { (3, 2) } else { (4, 3) };
    match click_y - y {
        0 => return Some(SidebarTarget::NewChat),
        1 => return Some(SidebarTarget::PrivateChat),
        _ => {}
    }
    let goto = go_to_items(app);
    let goto_start = y + 4;
    if click_y >= goto_start && click_y < goto_start + goto.len() {
        return Some(SidebarTarget::Screen(goto[click_y - goto_start].0));
    }
    let bots_start = goto_start + goto.len() + 2;
    let shown_bots = app.bots.len().min(bot_limit);
    if click_y >= bots_start && click_y < bots_start + shown_bots {
        return app
            .bots
            .get(click_y - bots_start)
            .map(|bot| SidebarTarget::Bot(bot.id.clone()));
    }
    let chats = app.public_chats();
    let chats_start = bots_start + shown_bots + 2;
    let shown_chats = chats.len().min(chat_limit);
    if click_y >= chats_start && click_y < chats_start + shown_chats {
        return chats
            .get(click_y - chats_start)
            .map(|chat| SidebarTarget::Chat(chat.id.clone()));
    }
    None
}

fn draw_footer(buffer: &mut CellBuffer, app: &App, x: usize, w: usize, y: usize, height: usize) {
    if height < 3 {
        return;
    }
    let top = y + height - 3;
    let settings_active = matches!(
        app.screen,
        Screen::Settings | Screen::Models | Screen::Providers
    );
    let themes_active = app.screen == Screen::Themes;
    let s_bg = if settings_active {
        Role::Selection
    } else {
        Role::Sidebar
    };
    let t_bg = if themes_active {
        Role::Selection
    } else {
        Role::Sidebar
    };
    let settings = right_chip_line(
        "  Settings",
        "ctrl+,",
        if settings_active {
            Role::Text
        } else {
            Role::Secondary
        },
        s_bg,
        w,
        settings_active,
    );
    let themes = right_chip_line(
        "  Themes",
        "ctrl+shift+t",
        if themes_active {
            Role::Text
        } else {
            Role::Secondary
        },
        t_bg,
        w,
        themes_active,
    );
    buffer.fill_rect(x, top, w, 1, ' ', Style::new().bg(s_bg));
    draw_line(buffer, x, top, &fit_line(&settings, w), w);
    buffer.fill_rect(x, top + 1, w, 1, ' ', Style::new().bg(t_bg));
    draw_line(buffer, x, top + 1, &fit_line(&themes, w), w);
    let daemon = daemon_footer_line(app, w);
    draw_line(buffer, x, top + 2, &fit_line(&daemon, w), w);
}

fn daemon_footer_line(app: &App, w: usize) -> Line {
    let offline = !app.channel_connected || app.status.as_ref().is_some_and(|s| s.needs_start());
    let state = app
        .status
        .as_ref()
        .map(|status| status.state.as_str())
        .unwrap_or("unreachable");
    let glyph = if offline {
        if app.unicode { '×' } else { 'x' }
    } else {
        daemon_glyph(state, app.unicode)
    };
    let fg = if offline {
        Role::Error
    } else {
        Role::Secondary
    };
    let mut line = Line::new();
    let glyph_fg = if offline { Role::Error } else { Role::Primary };
    push_span(
        &mut line,
        format!("{glyph} "),
        Style::new().fg(glyph_fg).bg(Role::Sidebar),
    );
    let label = if offline {
        "daemon offline".to_string()
    } else {
        format!("daemon · {state}")
    };
    push_span(&mut line, label, Style::new().fg(fg).bg(Role::Sidebar));
    let right = "b hide";
    let used = line_width(&line);
    if used + 1 + right.len() <= w {
        push_span(
            &mut line,
            " ".repeat(w - used - right.len()),
            Style::new().bg(Role::Sidebar),
        );
        push_span(
            &mut line,
            right,
            Style::new().fg(Role::Tertiary).bg(Role::Sidebar),
        );
    }
    line
}
