use crate::app::{App, Focus};
use crate::cell::{CellBuffer, Line, Style, draw_line, push_span};
use crate::theme::Role;
use crate::ui::components::fit_line;
use crate::ui::composer::{ComposerMode, composer_lines, input_lines_capped};
use crate::ui::text::chips_line;
use crate::work::private::PRIVATE_UNSAVED_HINT;

use super::draw_dashed_frame;

const COMPOSER_LABEL: &str = "private · not saved";
const PRIVATE_PLACEHOLDER: &str = "Private message… (not saved)";

pub(super) fn private_composer_height(app: &App, width: usize, max_lines: usize) -> usize {
    private_composer_lines(app, width, max_lines).len().max(1) + 3
}

fn private_composer_lines(app: &App, width: usize, max_lines: usize) -> Vec<Line> {
    let live = app.private.active_run().is_some() || app.private.sending;
    let mode = if live {
        ComposerMode::Live
    } else if app.focus == Focus::Composer {
        ComposerMode::Focused
    } else {
        ComposerMode::Default
    };
    if live {
        return composer_lines(app, width, mode, max_lines);
    }
    input_lines_capped(
        app,
        width,
        mode == ComposerMode::Focused,
        app.unicode,
        PRIVATE_PLACEHOLDER,
        max_lines,
    )
}

pub(super) fn draw_private_composer(
    buffer: &mut CellBuffer,
    app: &App,
    x: usize,
    y: usize,
    width: usize,
    max_lines: usize,
) {
    let inner_w = width.saturating_sub(4);
    let lines = private_composer_lines(app, inner_w, max_lines);
    let height = lines.len().max(1) + 3;
    draw_dashed_frame(buffer, app, x, y, width, height, COMPOSER_LABEL);
    for (index, line) in lines.iter().enumerate() {
        draw_line(
            buffer,
            x + 2,
            y + 1 + index,
            &fit_line(line, inner_w),
            inner_w,
        );
    }
    let hint_y = y + lines.len().max(1) + 1;
    let mut hint = Line::new();
    push_span(
        &mut hint,
        PRIVATE_UNSAVED_HINT,
        Style::new().fg(Role::Secondary),
    );
    let hints = [("enter", "send"), ("ctrl+w", "close"), ("esc", "close")];
    let used = crate::cell::line_width(&hint);
    if used + 2 < inner_w {
        push_span(&mut hint, "  ", Style::new());
        for span in chips_line(inner_w, &hints, &[false; 3]) {
            push_span(&mut hint, span.text, span.style);
        }
    }
    draw_line(buffer, x + 2, hint_y, &fit_line(&hint, inner_w), inner_w);
}
