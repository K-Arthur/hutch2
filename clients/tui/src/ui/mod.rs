pub mod abc_common;
pub mod abc_dialog;
mod abc_editor;
pub mod abc_list;
pub mod abc_packages;
pub mod abc_thread;
mod abc_thread_boxes;
pub mod activity;
pub mod all_bots;
pub mod approval;
pub mod bot_settings;
pub mod botface;
pub mod chat;
pub mod chrome;
pub mod coding;
pub mod components;
pub mod composer;
pub mod computer;
pub mod computer_live;
pub mod conversation;
pub mod creator;
mod creator_plan;
mod creator_rows;
pub mod edge_cases;
pub mod engine;
pub mod feed;
pub mod feed_cards;
pub mod feed_editor;
pub mod files;
pub mod first_run;
pub mod handoff;
pub mod help;
pub mod history;
pub mod mention;
pub mod models;
pub mod navigation_overlays;
pub mod overlays;
pub mod palette;
pub mod pickers;
pub mod private;
pub mod provider_catalog;
pub mod provider_key;
pub mod providers;
pub mod question;
pub mod roster;
pub mod routines;
mod routines_filter;
pub mod run_detail;
pub mod runs;
pub mod search;
pub mod session_tabs;
pub mod settings;
mod settings_common;
mod settings_motion;
pub mod sidebar;
pub mod sidebar_sections;
pub mod spend;
pub mod start;
pub mod status;
pub mod status_line;
pub mod switcher;
pub mod t5_common;
pub mod t5_overlays;
pub mod text;
pub mod themes;
pub mod themes_preview;
pub mod transcript;
pub mod voice;

use crate::app::{App, Screen};
use crate::cell::{CellBuffer, Line, Style, draw_line, line_width, push_span};
use crate::theme::Role;
use crate::ui::components::{centered_x, fit_line};

pub fn render(app: &App, width: usize, height: usize) -> CellBuffer {
    let mut buffer = CellBuffer::new(width, height, Style::new());
    buffer.clear(Style::new().bg(Role::Ground));
    if width < 80 || height < 24 {
        draw_minimum_notice(&mut buffer, width, height);
        return buffer;
    }
    match app.screen {
        Screen::Start => start::render(&mut buffer, app, width, height),
        Screen::FirstRun => first_run::render(&mut buffer, app, width, height),
        Screen::Chat => chat::render(&mut buffer, app, width, height),
        Screen::Activity => activity::render(&mut buffer, app, width, height),
        Screen::RunDetail => run_detail::render(&mut buffer, app, width, height),
        Screen::Coding => coding::render(&mut buffer, app, width, height),
        Screen::Assistants if app.work.abc.show_archived => {
            abc_packages::render_archived(&mut buffer, app, width, height)
        }
        Screen::Assistants => roster::render(&mut buffer, app, width, height),
        Screen::AllBots => all_bots::render(&mut buffer, app, width, height),
        Screen::Runs => runs::render(&mut buffer, app, width, height),
        Screen::Models => models::render(&mut buffer, app, width, height),
        Screen::History => history::render(&mut buffer, app, width, height),
        Screen::Search => search::render(&mut buffer, app, width, height),
        Screen::Themes => themes::render(&mut buffer, app, width, height),
        Screen::Settings => settings::render(&mut buffer, app, width, height),
        Screen::Providers => providers::render(&mut buffer, app, width, height),
        Screen::Routines => routines::render(&mut buffer, app, width, height),
        Screen::Files => files::render(&mut buffer, app, width, height),
        Screen::Creator => creator::render(&mut buffer, app, width, height),
        Screen::Feed => feed::render(&mut buffer, app, width, height),
        Screen::PrivateChat => private::render(&mut buffer, app, width, height),
        Screen::BotSettings => bot_settings::render(&mut buffer, app, width, height),
        Screen::Computer => computer::render(&mut buffer, app, width, height),
        Screen::ComputerLive => computer_live::render(&mut buffer, app, width, height),
        Screen::Conversations => abc_list::render(&mut buffer, app, width, height),
        Screen::Conversation => abc_thread::render(&mut buffer, app, width, height),
        Screen::BotPackages => abc_packages::render(&mut buffer, app, width, height),
        Screen::AgentInstructions => abc_editor::render(&mut buffer, app, width, height),
    }
    if matches!(
        app.screen,
        Screen::Assistants | Screen::Conversations | Screen::Conversation | Screen::BotPackages
    ) {
        abc_dialog::render(&mut buffer, app, width, height);
    }
    overlays::render(&mut buffer, app, width, height);
    buffer
}

fn draw_minimum_notice(buffer: &mut CellBuffer, width: usize, height: usize) {
    let mut line = Line::new();
    push_span(
        &mut line,
        format!("Hutch needs at least 80 by 24 cells (now {width} by {height})"),
        Style::new().fg(Role::Text),
    );
    let fitted = fit_line(&line, width.saturating_sub(2).max(1));
    let line_w = line_width(&fitted);
    draw_line(
        buffer,
        centered_x(width, line_w),
        height / 2,
        &fitted,
        line_w,
    );
}
