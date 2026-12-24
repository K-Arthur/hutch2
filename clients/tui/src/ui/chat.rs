use crate::app::App;
use crate::cell::{CellBuffer, Style, draw_line, push_span};
use crate::glyphs::{run_glyph, run_word};
use crate::theme::Role;
use crate::ui::chrome::render_status;
use crate::ui::components::{draw_hints, draw_notice, fit_line};
use crate::ui::composer::{composer_height, composer_max_lines, draw_composer};
use crate::ui::conversation;
use crate::ui::edge_cases;
use crate::ui::handoff;
use crate::ui::mention;
use crate::ui::session_tabs;
use crate::ui::sidebar::render_sidebar;
use crate::ui::transcript::render_transcript_with_meta;

pub struct ChatGeometry {
    pub compact: bool,
    pub main_w: usize,
    pub content_x: usize,
    pub content_w: usize,
    pub tab_h: usize,
    pub composer_y: usize,
    pub composer_h: usize,
    pub composer_max_lines: usize,
    pub notice_y: usize,
    pub voice_y: usize,
    pub voice_h: usize,
    pub mention_y: usize,
    pub mention_h: usize,
    pub indicator_y: usize,
    pub indicator_h: usize,
    pub transcript_y: usize,
    pub transcript_h: usize,
}

pub fn chat_geometry(app: &App, width: usize, height: usize) -> ChatGeometry {
    let compact = width < 100 || height < 30;
    let sidebar_w = if !compact && app.sidebar_visible {
        30.min(width / 2)
    } else {
        0
    };
    let main_w = width.saturating_sub(sidebar_w);
    let content_x = sidebar_w + 2;
    let content_w = main_w.saturating_sub(4);
    let max_lines = composer_max_lines(app, height);
    let composer_h = composer_height(app, main_w.saturating_sub(4), max_lines);
    let composer_y = height.saturating_sub(1 + composer_h).max(1);
    let mention_h = mention::mention_height(app);
    let notice_h = usize::from(app.notice.is_some());
    let notice_y = composer_y.saturating_sub(1);
    let voice_h = crate::ui::voice::height(app);
    let voice_y = composer_y.saturating_sub(notice_h + voice_h);
    let mention_y = composer_y.saturating_sub(notice_h + voice_h + mention_h);
    let indicator_h = usize::from(app.active_run().is_some() || app.sending);
    let indicator_y = mention_y.saturating_sub(indicator_h);
    let tab_h = session_tabs::strip_height(app, content_w);
    let transcript_y = transcript_top(app, compact, content_w, tab_h, indicator_y);
    cx_geometry(ChatGeometryParts {
        compact,
        main_w,
        content_x,
        content_w,
        tab_h,
        composer_y,
        composer_h,
        composer_max_lines: max_lines,
        notice_y,
        voice_y,
        voice_h,
        mention_y,
        mention_h,
        indicator_y,
        indicator_h,
        transcript_y,
        transcript_h: indicator_y.saturating_sub(transcript_y),
    })
}

struct ChatGeometryParts {
    compact: bool,
    main_w: usize,
    content_x: usize,
    content_w: usize,
    tab_h: usize,
    composer_y: usize,
    composer_h: usize,
    composer_max_lines: usize,
    notice_y: usize,
    voice_y: usize,
    voice_h: usize,
    mention_y: usize,
    mention_h: usize,
    indicator_y: usize,
    indicator_h: usize,
    transcript_y: usize,
    transcript_h: usize,
}

fn cx_geometry(parts: ChatGeometryParts) -> ChatGeometry {
    ChatGeometry {
        compact: parts.compact,
        main_w: parts.main_w,
        content_x: parts.content_x,
        content_w: parts.content_w,
        tab_h: parts.tab_h,
        composer_y: parts.composer_y,
        composer_h: parts.composer_h,
        composer_max_lines: parts.composer_max_lines,
        notice_y: parts.notice_y,
        voice_y: parts.voice_y,
        voice_h: parts.voice_h,
        mention_y: parts.mention_y,
        mention_h: parts.mention_h,
        indicator_y: parts.indicator_y,
        indicator_h: parts.indicator_h,
        transcript_y: parts.transcript_y,
        transcript_h: parts.transcript_h,
    }
}

fn transcript_top(
    app: &App,
    compact: bool,
    content_w: usize,
    tab_h: usize,
    indicator_y: usize,
) -> usize {
    let mut y = 1 + tab_h + conversation::height_for(app, content_w, compact);
    if let Some(card) = app.current_chat_handoff() {
        y += handoff::card_height(app, content_w, &card);
    }
    let edge_h = edge_cases::banner_height(app, content_w);
    if edge_h > 0 && indicator_y.saturating_sub(y) >= edge_h + 2 {
        y += edge_h;
    }
    y
}

pub fn render(buffer: &mut CellBuffer, app: &App, width: usize, height: usize) {
    if width < 20 || height < 6 {
        return;
    }
    let compact = width < 100 || height < 30;
    let show_sidebar = !compact && app.sidebar_visible;
    let sidebar_w = if show_sidebar { 30.min(width / 2) } else { 0 };
    render_status(buffer, app, width, compact);
    if sidebar_w > 0 {
        render_sidebar(buffer, app, 0, 1, sidebar_w, height - 1);
    }
    let main_w = width.saturating_sub(sidebar_w);
    if main_w < 8 {
        return;
    }
    let geometry = chat_geometry(app, width, height);
    render_main(buffer, app, &geometry, height);
}

fn render_main(buffer: &mut CellBuffer, app: &App, geometry: &ChatGeometry, height: usize) {
    let mut y = 1usize;
    if geometry.tab_h > 0 {
        y += session_tabs::render(buffer, app, geometry.content_x, y, geometry.content_w);
    }
    y += render_header(buffer, app, geometry, y);
    let avail_after_header = geometry.indicator_y.saturating_sub(y);
    let edge_h = edge_cases::banner_height(app, geometry.content_w);
    if edge_h > 0 && avail_after_header >= edge_h + 2 {
        y += edge_cases::render(buffer, app, geometry.content_x, y, geometry.content_w);
    }
    let transcript_h = geometry.indicator_y.saturating_sub(y);
    if geometry.content_w > 0 && transcript_h > 0 {
        let compact_density = app.compact_density();
        app.with_timeline_meta(|items, last_tool, transcribed_cost| {
            render_transcript_with_meta(
                buffer,
                app,
                items,
                compact_density,
                geometry.content_x,
                y,
                geometry.content_w,
                transcript_h,
                last_tool,
                transcribed_cost,
            );
        });
    }
    render_bottom_panels(buffer, app, geometry, height);
}

fn render_bottom_panels(
    buffer: &mut CellBuffer,
    app: &App,
    geometry: &ChatGeometry,
    height: usize,
) {
    if geometry.indicator_h > 0 {
        render_indicator(
            buffer,
            app,
            geometry.content_x,
            geometry.indicator_y,
            geometry.content_w,
        );
    }
    if geometry.mention_h > 0 && geometry.mention_y < height {
        mention::render(
            buffer,
            app,
            geometry.content_x,
            geometry.mention_y,
            geometry.content_w,
            geometry.mention_h,
        );
    }
    if geometry.voice_h > 0 && geometry.voice_y + geometry.voice_h <= height {
        crate::ui::voice::render(
            buffer,
            app,
            geometry.content_x,
            geometry.voice_y,
            geometry.content_w,
        );
    }
    if geometry.notice_y < height {
        draw_notice(
            buffer,
            app,
            geometry.content_x,
            geometry.notice_y,
            geometry.content_w,
        );
    }
    if geometry.composer_y + geometry.composer_h <= height && geometry.content_w > 0 {
        draw_composer(
            buffer,
            app,
            geometry.content_x,
            geometry.composer_y,
            geometry.content_w,
            app.unicode,
            geometry.composer_max_lines,
        );
    }
}

fn render_header(
    buffer: &mut CellBuffer,
    app: &App,
    geometry: &ChatGeometry,
    mut y: usize,
) -> usize {
    let start = y;
    let content_w = geometry.content_w;
    if content_w < 20 {
        return 0;
    }
    let compact = geometry.compact || app.compact_density();
    y += if compact {
        conversation::render_compact(buffer, app, geometry.content_x, y, content_w)
    } else {
        conversation::render(buffer, app, geometry.content_x, y, content_w)
    };
    if let Some(card) = app.current_chat_handoff() {
        y += handoff::render_card(buffer, app, geometry.content_x, y, content_w, &card);
    }
    let _ = start;
    y - start
}

fn render_indicator(buffer: &mut CellBuffer, app: &App, x: usize, y: usize, width: usize) {
    let state = app
        .current_run
        .as_ref()
        .map(|run| run.state.as_str())
        .unwrap_or("starting");
    let glyph = run_glyph(state, app.unicode);
    let role = if state == "waiting_approval" {
        Role::Warning
    } else if crate::transcript::is_terminal_state(state) {
        Role::Secondary
    } else {
        Role::Primary
    };
    let bot = app.bot_by_id(&app.active_bot_id);
    let face = bot.map(|b| b.face.as_str()).unwrap_or("hutch");
    let name = bot.map(|b| b.name.as_str()).unwrap_or("Hutch");
    let presence = if state == "waiting_approval" {
        crate::work::presence::Presence::Waiting
    } else {
        crate::work::presence::Presence::Working
    };
    let stilled = app.reduced_motion || app.performance_mode || app.screen_reader_mode;
    let mut line =
        crate::ui::botface::inline_badge_with_motion(face, presence, name, app.unicode, stilled);
    push_span(&mut line, " is ", Style::new().fg(Role::Secondary));
    push_span(&mut line, run_word(state), Style::new().fg(role));
    let _ = glyph;
    if state != "waiting_approval" {
        push_span(
            &mut line,
            " · text arrives as it comes · no fake progress",
            Style::new().fg(Role::Secondary),
        );
    }
    let hint_width = 8usize;
    let left_width = width.saturating_sub(hint_width + 2);
    let fitted = fit_line(&line, left_width);
    draw_line(buffer, x, y, &fitted, left_width);
    if width > hint_width {
        draw_hints(
            buffer,
            x + width - hint_width,
            y,
            hint_width,
            &[("esc", "stop")],
            0,
            false,
        );
    }
}
