use crate::app::{App, Focus};
use crate::cell::{
    CellBuffer, Line, Style, draw_line, line_width, push_span, wrap_spans, wrap_text,
};
use crate::logo::{
    draw_logo, draw_wordmark_only, logo_height, logo_width, wordmark_height, wordmark_width,
};
use crate::theme::Role;
use crate::ui::components::{
    PanelStyle, centered_x, draw_hints, draw_notice, draw_panel, fit_line,
};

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
    let steps = build_steps(app, max_w);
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
        " back \u{00b7} the daemon runs locally; nothing here leaves the machine",
        Style::new().fg(Role::Secondary),
    );
    line
}

fn build_steps(app: &App, max_w: usize) -> Vec<Line> {
    let mut lines = step_one(app, max_w);
    lines.extend(step_two(app, max_w));
    lines.extend(step_three(max_w));
    lines.extend(step_four(app, max_w));
    lines
}

fn step_one(app: &App, max_w: usize) -> Vec<Line> {
    let mut lines = Vec::new();
    let mut first = Line::new();
    if app.channel_connected {
        push_span(
            &mut first,
            "\u{2713} ",
            Style::new().fg(Role::Success).bold(),
        );
        push_span(
            &mut first,
            "1 \u{00b7} Daemon found on this machine (127.0.0.1)",
            Style::new().fg(Role::Text),
        );
    } else {
        push_span(&mut first, "\u{2715} ", Style::new().fg(Role::Error).bold());
        push_span(
            &mut first,
            "1 \u{00b7} Daemon not found on this machine (127.0.0.1)",
            Style::new().fg(Role::Text),
        );
    }
    lines.extend(wrap_spans(&first, max_w));
    if app.channel_connected
        && let Some(status) = &app.status
        && !status.is_running()
    {
        let mut state = Line::new();
        push_span(
            &mut state,
            format!("    daemon state: {}", status.word),
            Style::new().fg(Role::Secondary),
        );
        lines.extend(wrap_spans(&state, max_w));
    }
    lines
}

fn step_two(app: &App, max_w: usize) -> Vec<Line> {
    let mut lines = Vec::new();
    let mut step2 = Line::new();
    push_span(
        &mut step2,
        "\u{25cf} ",
        Style::new().fg(Role::Primary).bold(),
    );
    push_span(
        &mut step2,
        "2 \u{00b7} Connect a model",
        Style::new().fg(Role::Text),
    );
    lines.extend(wrap_spans(&step2, max_w));
    for option in [
        "    a  paste a provider key \u{2014} not available through this channel yet",
        "    b  sign in with a subscription \u{2014} no exchange in this build",
        "    c  use a local model (Ollama) \u{2014} not available through this channel",
    ] {
        push_wrapped(&mut lines, option, Style::new().fg(Role::Secondary), max_w);
    }
    if app.is_configured() {
        let text = format!(
            "    configured: {} / {} (from the channel; not verified here)",
            app.provider_label(),
            app.model_label()
        );
        push_wrapped(&mut lines, &text, Style::new().fg(Role::Secondary), max_w);
    }
    lines
}

fn step_three(max_w: usize) -> Vec<Line> {
    let mut lines = Vec::new();
    let mut step3 = Line::new();
    push_span(
        &mut step3,
        "\u{25cb} ",
        Style::new().fg(Role::Secondary).bold(),
    );
    push_span(
        &mut step3,
        "3 \u{00b7} Choose the workspace folder",
        Style::new().fg(Role::Text),
    );
    lines.extend(wrap_spans(&step3, max_w));
    push_wrapped(
        &mut lines,
        "    not available through this channel yet",
        Style::new().fg(Role::Secondary),
        max_w,
    );
    lines
}

fn step_four(app: &App, max_w: usize) -> Vec<Line> {
    let mut lines = Vec::new();
    let mut step4 = Line::new();
    push_span(
        &mut step4,
        "\u{25cb} ",
        Style::new().fg(Role::Secondary).bold(),
    );
    push_span(
        &mut step4,
        "4 \u{00b7} Name your main assistant",
        Style::new().fg(Role::Text),
    );
    lines.extend(wrap_spans(&step4, max_w));
    let current = format!("    current: {}", app.bot_name());
    push_wrapped(
        &mut lines,
        &current,
        Style::new().fg(Role::Secondary),
        max_w,
    );
    lines
}

fn push_wrapped(lines: &mut Vec<Line>, text: &str, style: Style, max_w: usize) {
    let mut line = Line::new();
    push_span(&mut line, text.to_string(), style);
    lines.extend(wrap_spans(&line, max_w));
}

fn input_box_height(app: &App, box_w: usize) -> usize {
    if app.can_rename_bot() {
        return 4;
    }
    let inner = box_w.saturating_sub(4).max(2);
    let lines = wrap_text(
        "blocked: the main bot is implicit; channel PATCH needs a configured bot",
        inner,
        Style::new().fg(Role::Secondary),
    );
    lines.len().max(1) + 2
}

fn draw_input_box(
    buffer: &mut CellBuffer,
    app: &App,
    x: usize,
    y: usize,
    width: usize,
    unicode: bool,
) {
    if app.can_rename_bot() {
        draw_configured_input_box(buffer, app, x, y, width, unicode);
    } else {
        draw_blocked_input_box(buffer, app, x, y, width, unicode);
    }
}

fn draw_configured_input_box(
    buffer: &mut CellBuffer,
    app: &App,
    x: usize,
    y: usize,
    width: usize,
    unicode: bool,
) {
    let inner = width.saturating_sub(4).max(2);
    let focused = app.focus == Focus::Composer;
    let border = if focused { Role::Focus } else { Role::Tertiary };
    draw_panel(
        buffer,
        x,
        y,
        width,
        4,
        PanelStyle::new(Role::Panel, border, unicode, focused),
    );
    let mut input = Line::new();
    push_span(&mut input, "> ", Style::new().fg(Role::Primary).bold());
    let text = if app.rename_input.is_empty() {
        "type the assistant's name"
    } else {
        app.rename_input.as_str()
    };
    let text_style = if app.rename_input.is_empty() {
        Style::new().fg(Role::Secondary)
    } else {
        Style::new().fg(Role::Text)
    };
    push_span(&mut input, text.to_string(), text_style);
    if focused {
        push_span(
            &mut input,
            "\u{258c}",
            Style::new().fg(Role::Primary).bold(),
        );
    }
    draw_line(buffer, x + 2, y + 1, &fit_line(&input, inner), inner);
    draw_hints(
        buffer,
        x + 2,
        y + 2,
        inner,
        &[("enter", "save name")],
        1,
        false,
    );
}

fn draw_blocked_input_box(
    buffer: &mut CellBuffer,
    _app: &App,
    x: usize,
    y: usize,
    width: usize,
    unicode: bool,
) {
    let inner = width.saturating_sub(4).max(2);
    let lines = wrap_text(
        "blocked: the main bot is implicit; channel PATCH needs a configured bot",
        inner,
        Style::new().fg(Role::Secondary),
    );
    let height = lines.len().max(1) + 2;
    draw_panel(
        buffer,
        x,
        y,
        width,
        height,
        PanelStyle::new(Role::Panel, Role::Tertiary, unicode, false),
    );
    for (index, line) in lines.iter().enumerate() {
        draw_line(buffer, x + 2, y + 1 + index, line, inner);
    }
}
