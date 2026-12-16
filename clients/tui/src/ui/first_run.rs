use crate::app::App;
use crate::cell::{CellBuffer, Line, Style, draw_line, line_width, push_span};
use crate::logo::{
    draw_logo, draw_wordmark_only, logo_height, logo_width, wordmark_height, wordmark_width,
};
use crate::theme::Role;
use crate::ui::components::{centered_x, draw_notice, fit_line};

mod inputs;
mod steps;
use inputs::{draw_input_box, input_box_height};
use steps::build_steps;

pub fn render(buffer: &mut CellBuffer, app: &App, width: usize, height: usize) {
    if width < 20 || height < 8 {
        return;
    }
    let compact = width < 100 || height < 30;
    let max_w = if compact {
        width - 4
    } else {
        width.saturating_sub(4).min(84)
    };
    let steps = build_steps(app, max_w, compact);
    let logo_w = if compact {
        wordmark_width(app.unicode)
    } else {
        logo_width(app.unicode)
    };
    let logo_h = if compact {
        wordmark_height(app.unicode)
    } else {
        logo_height(app.unicode)
    };
    let box_w = if compact {
        width - 4
    } else {
        (width * 72 / 100).max(60).min(width - 4)
    };
    let box_h = input_box_height(app, box_w);
    let notice_h = usize::from(app.notice.is_some());
    let gap = usize::from(!compact);
    let block_count = 5 + notice_h;
    let total = logo_h + 1 + steps.len() + notice_h + box_h + 1 + gap * (block_count - 1);
    let top = if total < height {
        (height - total) / 2
    } else {
        0
    };
    let mut y = top;

    draw_logo_at(buffer, app, width, y, logo_w, compact);
    y += logo_h + gap;

    let mut heading = Line::new();
    push_span(
        &mut heading,
        "FIRST RUN \u{00b7} CONNECT HUTCH",
        Style::new().fg(Role::Secondary).bold(),
    );
    draw_centered(buffer, width, y, &heading, max_w);
    y += 1 + gap;

    for line in &steps {
        draw_centered(buffer, width, y, line, max_w);
        y += 1;
    }

    draw_tail(buffer, app, width, y, compact);
}

fn draw_logo_at(
    buffer: &mut CellBuffer,
    app: &App,
    width: usize,
    y: usize,
    logo_w: usize,
    compact: bool,
) {
    let logo_x = centered_x(width, logo_w);
    if compact {
        draw_wordmark_only(
            buffer,
            logo_x,
            y,
            app.unicode,
            Style::new().fg(Role::Text),
            Style::new().fg(Role::Primary),
        );
    } else {
        draw_logo(
            buffer,
            logo_x,
            y,
            app.unicode,
            Style::new().fg(Role::Primary),
            Style::new().fg(Role::Text),
        );
    }
}

fn draw_tail(buffer: &mut CellBuffer, app: &App, width: usize, y: usize, compact: bool) {
    let max_w = if compact {
        width - 4
    } else {
        width.saturating_sub(4).min(84)
    };
    let box_w = if compact {
        width - 4
    } else {
        (width * 72 / 100).max(60).min(width - 4)
    };
    let box_h = input_box_height(app, box_w);
    let gap = usize::from(!compact);
    let notice_h = usize::from(app.notice.is_some());
    let mut current = y;
    if notice_h == 1 {
        current += gap;
        let notice_x = (width.saturating_sub(max_w)) / 2;
        draw_notice(buffer, app, notice_x, current, max_w);
        current += 1;
    }
    current += gap;
    draw_input_box(
        buffer,
        app,
        centered_x(width, box_w),
        current,
        box_w,
        app.unicode,
    );
    current += box_h + gap;
    let footer = footer_line();
    draw_centered(buffer, width, current, &footer, max_w);
}

fn draw_centered(buffer: &mut CellBuffer, width: usize, y: usize, line: &Line, max_width: usize) {
    let fitted = fit_line(line, max_width);
    let line_w = line_width(&fitted).min(max_width);
    let x = centered_x(width, line_w);
    draw_line(buffer, x, y, &fitted, line_w);
}

fn footer_line() -> Line {
    let mut line = Line::new();
    push_span(
        &mut line,
        "esc",
        Style::new().fg(Role::Text).bg(Role::Raised).bold(),
    );
    push_span(
        &mut line,
        " back \u{00b7} keys stay in the keychain; a hosted model gets one test call",
        Style::new().fg(Role::Secondary),
    );
    line
}
