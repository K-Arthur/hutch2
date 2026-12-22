use crate::app::{App, Focus};
use crate::cell::{CellBuffer, Line, Style, draw_line, push_span};
use crate::glyphs::run_glyph;
use crate::theme::Role;
use crate::ui::chrome::{screen_frame, status_state};
use crate::ui::components::{draw_notice, fit_line};
use crate::ui::composer::composer_max_lines;
use crate::ui::transcript::{TranscriptView, render_view};
use crate::work::private::PRIVATE_FRAME_LABEL;

mod composer;
mod model;

use composer::{draw_private_composer, private_composer_height};
use model::draw_model_state;

pub struct PrivateGeometry {
    pub content_x: usize,
    pub content_w: usize,
    pub composer_y: usize,
    pub composer_h: usize,
    pub transcript_y: usize,
    pub transcript_h: usize,
}

pub fn private_geometry(app: &App, width: usize, height: usize) -> Option<PrivateGeometry> {
    let compact = width < 100 || height < 30;
    let sidebar_w = if !compact && app.sidebar_visible {
        30.min(width / 2)
    } else {
        0
    };
    let frame_w = width.saturating_sub(sidebar_w);
    let frame_h = height.saturating_sub(1);
    if frame_w < 18 || frame_h < 6 {
        return None;
    }
    let inner_x = sidebar_w + 3;
    let inner_w = frame_w.saturating_sub(2).saturating_sub(4);
    let inner_bottom = frame_h;
    if inner_w < 12 || inner_bottom <= 6 {
        return None;
    }
    let max_lines = composer_max_lines(app, height);
    let composer_h = private_composer_height(app, inner_w, max_lines);
    let composer_y = inner_bottom.saturating_sub(composer_h);
    let notice_h = usize::from(app.notice.is_some());
    let notice_y = composer_y.saturating_sub(notice_h);
    let has_run = app.private.run.is_some() || app.private.sending;
    let indicator_h = usize::from(has_run);
    let indicator_y = notice_y.saturating_sub(indicator_h);
    let model_h = model::state_height(app, inner_w, indicator_y.saturating_sub(2));
    let transcript_y = 2 + model_h;
    let transcript_h = indicator_y.saturating_sub(transcript_y);
    Some(PrivateGeometry {
        content_x: inner_x,
        content_w: inner_w,
        composer_y,
        composer_h,
        transcript_y,
        transcript_h,
    })
}

pub fn render(buffer: &mut CellBuffer, app: &App, width: usize, height: usize) {
    if width < 20 || height < 6 {
        return;
    }
    let frame = screen_frame(buffer, app, width, height);
    if frame.width < 18 || frame.height < 6 {
        return;
    }
    let x = frame.x + 1;
    let w = frame.width.saturating_sub(2);
    let (y, h) = (frame.y, frame.height);
    draw_dashed_frame(buffer, app, x, y, w, h, PRIVATE_FRAME_LABEL);
    let inner_x = x + 2;
    let inner_w = w.saturating_sub(4);
    let inner_bottom = y + h - 1;
    if inner_w < 12 || inner_bottom <= 6 {
        return;
    }
    let max_lines = composer_max_lines(app, height);
    let composer_h = private_composer_height(app, inner_w, max_lines);
    let composer_y = inner_bottom.saturating_sub(composer_h);
    let notice_h = usize::from(app.notice.is_some());
    let notice_y = composer_y.saturating_sub(notice_h);
    let has_run = app.private.run.is_some() || app.private.sending;
    let indicator_h = usize::from(has_run);
    let indicator_y = notice_y.saturating_sub(indicator_h);
    let mut cursor = y + 1;
    let model_h = draw_model_state(
        buffer,
        app,
        inner_x,
        cursor,
        inner_w,
        indicator_y.saturating_sub(cursor),
    );
    cursor += model_h;
    if indicator_y > cursor {
        let transcript_h = indicator_y - cursor;
        let compact_density = app.compact_density_for(width, height);
        draw_transcript(
            buffer,
            app,
            inner_x,
            cursor,
            inner_w,
            transcript_h,
            compact_density,
        );
    }
    if indicator_h == 1 && indicator_y > y {
        draw_indicator(buffer, app, inner_x, indicator_y, inner_w);
    }
    if notice_h == 1 && notice_y < inner_bottom {
        draw_notice(buffer, app, inner_x, notice_y, inner_w);
    }
    if composer_y + composer_h <= inner_bottom {
        draw_private_composer(buffer, app, inner_x, composer_y, inner_w, max_lines);
    }
}

pub fn composer_bounds(app: &App, width: usize, height: usize) -> Option<(usize, usize, usize)> {
    private_geometry(app, width, height)
        .map(|geometry| (geometry.content_x, geometry.composer_y, geometry.composer_h))
}

pub(crate) fn draw_dashed_frame(
    buffer: &mut CellBuffer,
    app: &App,
    x: usize,
    y: usize,
    width: usize,
    height: usize,
    label: &str,
) {
    if width < 4 || height < 2 || x >= buffer.width || y >= buffer.height {
        return;
    }
    let width = width.min(buffer.width - x);
    let height = height.min(buffer.height - y);
    if height < 2 {
        return;
    }
    let edge = Style::new().fg(Role::Primary).bg(Role::Ground);
    let (tl, tr, bl, br, horizontal, vertical) = if app.unicode {
        (
            '\u{250c}', '\u{2510}', '\u{2514}', '\u{2518}', '\u{2504}', '\u{2506}',
        )
    } else {
        ('+', '+', '+', '+', '-', '|')
    };
    buffer.set(x, y, tl, edge);
    buffer.set(x + width - 1, y, tr, edge);
    buffer.set(x, y + height - 1, bl, edge);
    buffer.set(x + width - 1, y + height - 1, br, edge);
    for col in x + 1..x + width - 1 {
        buffer.set(col, y, horizontal, edge);
        buffer.set(col, y + height - 1, horizontal, edge);
    }
    for row in y + 1..y + height - 1 {
        buffer.set(x, row, vertical, edge);
        buffer.set(x + width - 1, row, vertical, edge);
    }
    if width > 6 && !label.is_empty() {
        let text = format!(" {label} ");
        let fitted = if text.chars().count() > width - 4 {
            format!(" {} ", label.chars().take(width - 7).collect::<String>())
        } else {
            text
        };
        buffer.put_text(
            x + 2,
            y,
            &fitted,
            Style::new().fg(Role::Primary).bg(Role::Ground).bold(),
            width - 4,
        );
    }
}

fn draw_transcript(
    buffer: &mut CellBuffer,
    app: &App,
    x: usize,
    y: usize,
    width: usize,
    height: usize,
    compact: bool,
) {
    app.with_private_timeline_meta(|items, last_tool, transcribed_cost| {
        if items.is_empty() {
            let mut lines = vec![
                "Private chat · nothing typed here is saved or shown anywhere else.".to_string(),
            ];
            if app.private.loading_model {
                lines.push(
                    "Waiting for the daemon's model state before anything can be sent.".into(),
                );
            } else if app.private.model_error.is_some() {
                lines.push("Sending is blocked until the model state resolves.".into());
            } else {
                lines.push(
                    "Type a message below and press Enter when the model state above is clear."
                        .into(),
                );
            }
            for (index, text) in lines.iter().take(height).enumerate() {
                let line = Line::from(vec![push_span_text(text, Style::new().fg(Role::Secondary))]);
                draw_line(buffer, x, y + index, &fit_line(&line, width), width);
            }
            return;
        }
        let view = TranscriptView {
            items,
            collapsed: &app.private.collapsed,
            expanded: &app.private.expanded,
            stream_focus: app.private.stream_focus,
            focused: app.focus == Focus::Stream,
            inner_scroll: app.work.t6.private_inner_scroll,
            run_state: app.private.state(),
            run: app.private.run.as_ref(),
            records: &app.private.records,
            compact,
            last_tool,
            transcribed_cost,
        };
        render_view(buffer, app, &view, x, y, width, height);
    });
}

fn push_span_text(text: &str, style: Style) -> crate::cell::Span {
    crate::cell::Span::new(text, style)
}

fn draw_indicator(buffer: &mut CellBuffer, app: &App, x: usize, y: usize, width: usize) {
    let (glyph, role) = if app.private.cancel_requested {
        (run_glyph("cancelling", app.unicode), Role::Warning)
    } else {
        let (glyph, role, _) = status_state(app);
        (glyph, role)
    };
    let state = app.private.state();
    let word = crate::glyphs::run_word(state);
    let mut line = Line::new();
    push_span(&mut line, format!("{glyph} "), Style::new().fg(role).bold());
    push_span(
        &mut line,
        app.bot_name(),
        Style::new().fg(Role::Text).bold(),
    );
    push_span(&mut line, " is ", Style::new().fg(Role::Secondary));
    push_span(&mut line, word, Style::new().fg(role));
    if app.private_approvals().iter().any(|a| a.state == "pending") {
        push_span(
            &mut line,
            " · approval content is dropped when the run ends",
            Style::new().fg(Role::Warning),
        );
    }
    push_span(
        &mut line,
        format!(" · {}", crate::work::private::PRIVATE_FRAME_LABEL),
        Style::new().fg(Role::Tertiary),
    );
    draw_line(buffer, x, y, &fit_line(&line, width), width);
}
