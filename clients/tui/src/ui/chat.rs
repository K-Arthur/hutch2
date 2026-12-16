use crate::app::App;
use crate::cell::{CellBuffer, Line, Style, draw_line, push_span};
use crate::glyphs::{run_glyph, run_word};
use crate::theme::Role;
use crate::ui::chrome::render_status;
use crate::ui::components::{composer_height, draw_composer, draw_hints, draw_notice, fit_line};
use crate::ui::conversation;
use crate::ui::handoff;
use crate::ui::sidebar::render_sidebar;
use crate::ui::transcript::render_transcript;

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
    let main_x = sidebar_w;
    let main_w = width.saturating_sub(sidebar_w);
    if main_w < 8 {
        return;
    }
    render_main(buffer, app, main_x, main_w, height, compact);
}

fn render_main(
    buffer: &mut CellBuffer,
    app: &App,
    main_x: usize,
    main_w: usize,
    height: usize,
    compact_layout: bool,
) {
    let composer_w = main_w.saturating_sub(4);
    let composer_h = composer_height(app, composer_w);
    let composer_y = height.saturating_sub(1 + composer_h);
    let notice_h = usize::from(app.notice.is_some());
    let indicator_h = if app.active_run().is_some() || app.sending {
        1
    } else {
        0
    };
    let notice_y = composer_y.saturating_sub(1);
    let avail_bottom = composer_y.saturating_sub(notice_h);
    let indicator_y = avail_bottom.saturating_sub(indicator_h);
    let content_x = main_x + 2;
    let content_w = main_w.saturating_sub(4);
    let y = render_header(buffer, app, content_x, content_w, compact_layout);
    let transcript_h = indicator_y.saturating_sub(y);
    if content_w > 0 && transcript_h > 0 {
        let items = app.timeline();
        let compact_density = app.compact_density();
        render_transcript(
            buffer,
            app,
            &items,
            compact_density,
            content_x,
            y,
            content_w,
            transcript_h,
        );
    }
    if indicator_h > 0 {
        render_indicator(buffer, app, content_x, indicator_y, content_w);
    }
    if notice_h > 0 && notice_y < height {
        draw_notice(buffer, app, content_x, notice_y, content_w);
    }
    let composer_x = main_x + 2;
    if composer_y + composer_h <= height && composer_w > 0 {
        draw_composer(buffer, app, composer_x, composer_y, composer_w, app.unicode);
    }
}

fn render_header(
    buffer: &mut CellBuffer,
    app: &App,
    content_x: usize,
    content_w: usize,
    compact_layout: bool,
) -> usize {
    let mut y = 1usize;
    if content_w < 20 {
        return y;
    }
    let compact = compact_layout || app.compact_density();
    y += if compact {
        conversation::render_compact(buffer, app, content_x, y, content_w)
    } else {
        conversation::render(buffer, app, content_x, y, content_w)
    };
    if let Some(card) = app.current_chat_handoff() {
        y += handoff::render_card(buffer, app, content_x, y, content_w, &card);
    }
    y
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
    let mut line = Line::new();
    push_span(&mut line, format!("{glyph} "), Style::new().fg(role).bold());
    push_span(
        &mut line,
        app.bot_name(),
        Style::new().fg(Role::Text).bold(),
    );
    push_span(&mut line, " is ", Style::new().fg(Role::Secondary));
    push_span(&mut line, run_word(state), Style::new().fg(role));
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
