use crate::app::{App, Focus};
use crate::cell::{CellBuffer, Line, Style, draw_line, push_span};
use crate::glyphs::run_glyph;
use crate::theme::Role;
use crate::ui::chrome::{screen_frame, status_state};
use crate::ui::components::{draw_notice, fit_line};
use crate::ui::transcript::{TranscriptView, render_view};
use crate::work::private::PRIVATE_FRAME_LABEL;

mod composer;
mod model;

use composer::{draw_private_composer, private_composer_height};
use model::draw_model_state;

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
    let y = frame.y;
    let h = frame.height;
    draw_dashed_frame(buffer, app, x, y, w, h, PRIVATE_FRAME_LABEL);
    let inner_x = x + 2;
    let inner_w = w.saturating_sub(4);
    let inner_top = y + 1;
    let inner_bottom = y + h - 1;
    if inner_w < 12 || inner_bottom <= inner_top + 4 {
        return;
    }
    let composer_h = private_composer_height(app, inner_w);
    let composer_y = inner_bottom.saturating_sub(composer_h);
    let notice_h = usize::from(app.notice.is_some());
    let notice_y = composer_y.saturating_sub(notice_h);
    let has_run = app.private.run.is_some() || app.private.sending;
    let indicator_h = usize::from(has_run);
    let indicator_y = notice_y.saturating_sub(indicator_h);
    let mut cursor = inner_top;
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
    if indicator_h == 1 && indicator_y >= inner_top {
        draw_indicator(buffer, app, inner_x, indicator_y, inner_w);
    }
    if notice_h == 1 && notice_y < inner_bottom {
        draw_notice(buffer, app, inner_x, notice_y, inner_w);
    }
    if composer_y + composer_h <= inner_bottom {
        draw_private_composer(buffer, app, inner_x, composer_y, inner_w);
    }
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
    let items = app.private_timeline();
    if items.is_empty() {
        let mut lines =
            vec!["Private chat · nothing typed here is saved or shown anywhere else.".to_string()];
        if app.private.loading_model {
            lines.push("Waiting for the daemon's model state before anything can be sent.".into());
        } else if app.private.model_error.is_some() {
            lines.push("Sending is blocked until the model state resolves.".into());
        } else {
            lines.push(
                "Type a message below and press Enter when the model state above is clear.".into(),
            );
        }
        for (index, text) in lines.iter().take(height).enumerate() {
            let line = Line::from(vec![push_span_text(text, Style::new().fg(Role::Secondary))]);
            draw_line(buffer, x, y + index, &fit_line(&line, width), width);
        }
        return;
    }
    let view = TranscriptView {
        items: &items,
        collapsed: &app.private.collapsed,
        expanded: &app.private.expanded,
        stream_focus: if app.focus == Focus::Stream {
            app.private.stream_focus
        } else {
            None
        },
        focused: app.focus == Focus::Stream,
        run_state: app.private.state(),
        run: app.private.run.as_ref(),
        records: &app.private.records,
        compact,
    };
    render_view(buffer, app, &view, x, y, width, height);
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
