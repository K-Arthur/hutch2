use crate::app::{App, Focus};
use crate::cell::{CellBuffer, Line, Style, draw_line, line_width, push_span, wrap_spans};
use crate::glyphs::run_glyph;
use crate::theme::Role;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ComposerMode {
    Default,
    Focused,
    Live,
}

pub fn composer_mode(app: &App) -> ComposerMode {
    if app.active_run().is_some() {
        ComposerMode::Live
    } else if app.focus == Focus::Composer {
        ComposerMode::Focused
    } else {
        ComposerMode::Default
    }
}

pub fn key_chip(buffer: &mut CellBuffer, x: usize, y: usize, key: &str, warning: bool) -> usize {
    let style = if warning {
        Style::new().fg(Role::Warning).bg(Role::Raised).bold()
    } else {
        Style::new().fg(Role::Text).bg(Role::Raised).bold()
    };
    buffer.put_text(x, y, key, style, usize::MAX)
}

pub fn draw_hints(
    buffer: &mut CellBuffer,
    x: usize,
    y: usize,
    max_width: usize,
    hints: &[(&str, &str)],
    gap: usize,
    warning_last: bool,
) -> usize {
    let mut used = 0usize;
    for (index, (key, label)) in hints.iter().enumerate() {
        let width = key.chars().count() + 1 + label.chars().count();
        let extra = if index == 0 { 0 } else { gap };
        if used + extra + width > max_width {
            break;
        }
        let cursor = x + used + extra;
        let warning = warning_last && index + 1 == hints.len();
        let after = key_chip(buffer, cursor, y, key, warning);
        let label_style = if warning {
            Style::new().fg(Role::Warning)
        } else {
            Style::new().fg(Role::Secondary)
        };
        buffer.put_text(
            after + 1,
            y,
            label,
            label_style,
            max_width.saturating_sub(used + extra),
        );
        used += extra + width;
    }
    used
}

#[derive(Clone, Copy, Debug)]
pub struct PanelStyle {
    pub bg: Role,
    pub border: Role,
    pub unicode: bool,
    pub bold: bool,
}

impl PanelStyle {
    pub const fn new(bg: Role, border: Role, unicode: bool, bold: bool) -> Self {
        Self {
            bg,
            border,
            unicode,
            bold,
        }
    }
}

pub fn draw_panel(
    buffer: &mut CellBuffer,
    x: usize,
    y: usize,
    width: usize,
    height: usize,
    panel: PanelStyle,
) {
    if width < 2 || height < 2 || x >= buffer.width || y >= buffer.height {
        return;
    }
    let width = width.min(buffer.width - x);
    let height = height.min(buffer.height - y);
    buffer.fill_rect(x, y, width, height, ' ', Style::new().bg(panel.bg));
    let mut style = Style::new().fg(panel.border).bg(panel.bg);
    if panel.bold {
        style = style.bold();
    }
    buffer.draw_box(x, y, width, height, style, panel.unicode);
}

pub fn fit_line(line: &Line, width: usize) -> Line {
    if width == 0 {
        return Vec::new();
    }
    if line_width(line) <= width {
        return line.clone();
    }
    let mut out = Line::new();
    let mut used = 0usize;
    let limit = width.saturating_sub(1);
    for span in line {
        let mut text = String::new();
        for ch in span.text.chars() {
            if used >= limit {
                break;
            }
            text.push(ch);
            used += 1;
        }
        push_span(&mut out, text, span.style);
        if used >= limit {
            break;
        }
    }
    let style = line.last().map(|span| span.style).unwrap_or_default();
    push_span(&mut out, "\u{2026}", style);
    out
}

pub fn draw_notice(buffer: &mut CellBuffer, app: &App, x: usize, y: usize, width: usize) -> bool {
    let Some(notice) = &app.notice else {
        return false;
    };
    let mut line = Line::new();
    push_span(&mut line, "! ", Style::new().fg(Role::Warning).bold());
    push_span(&mut line, notice.clone(), Style::new().fg(Role::Secondary));
    draw_line(buffer, x, y, &fit_line(&line, width), width);
    true
}

pub fn draw_action_button(
    buffer: &mut CellBuffer,
    x: usize,
    y: usize,
    label: &str,
    focused: bool,
) -> usize {
    let bg = if focused {
        Role::Selection
    } else {
        Role::Panel
    };
    let fg = if focused {
        Role::Focus
    } else {
        Role::Secondary
    };
    let mut line = Line::new();
    push_span(
        &mut line,
        "enter ",
        Style::new().fg(Role::Text).bg(Role::Raised).bold(),
    );
    push_span(&mut line, label, Style::new().fg(fg).bg(bg).bold());
    let width = line_width(&line) + 4;
    draw_panel(buffer, x, y, width, 1, PanelStyle::new(bg, bg, true, false));
    draw_line(buffer, x + 2, y, &line, width.saturating_sub(4));
    width
}

pub fn composer_lines(app: &App, inner_width: usize, mode: ComposerMode) -> Vec<Line> {
    let width = inner_width.max(4);
    let mut lines = if mode == ComposerMode::Live {
        composer_live_lines(app, width)
    } else {
        composer_input_lines(app, width, mode == ComposerMode::Focused)
    };
    let max_lines = if app.composer_expanded { 8 } else { 4 };
    if lines.len() > max_lines {
        lines.truncate(max_lines);
        if let Some(last) = lines.last_mut() {
            push_span(last, "\u{2026}", Style::new().fg(Role::Secondary));
        }
    }
    lines
}

fn composer_live_lines(app: &App, width: usize) -> Vec<Line> {
    let mut lines = Vec::new();
    let glyph = run_glyph("running", app.unicode);
    let mut note = Line::new();
    push_span(
        &mut note,
        format!("{glyph} {} is working", app.bot_name()),
        Style::new().fg(Role::Primary).bold(),
    );
    push_span(
        &mut note,
        " \u{00b7} you can type ahead",
        Style::new().fg(Role::Secondary),
    );
    lines.extend(wrap_spans(&note, width));
    if !app.composer.is_empty() {
        let mut input = Line::new();
        push_span(&mut input, "> ", Style::new().fg(Role::Primary));
        push_span(
            &mut input,
            app.composer.clone(),
            Style::new().fg(Role::Text),
        );
        lines.extend(wrap_spans(&input, width));
    }
    lines
}

fn composer_input_lines(app: &App, width: usize, focused: bool) -> Vec<Line> {
    let marker_style = if focused {
        Style::new().fg(Role::Primary).bold()
    } else {
        Style::new().fg(Role::Secondary)
    };
    let text_style = if focused {
        Style::new().fg(Role::Text)
    } else {
        Style::new().fg(Role::Secondary)
    };
    let placeholder = if !app.channel_connected
        || app
            .status
            .as_ref()
            .is_some_and(|status| status.needs_start())
    {
        "Daemon offline — press s to start daemon or r to retry\u{2026}"
    } else {
        "Ask Hutch, or give a bot a job\u{2026}"
    };
    let text = if app.composer.is_empty() {
        placeholder
    } else {
        app.composer.as_str()
    };
    let spans = vec![
        crate::cell::Span::new("> ", marker_style),
        crate::cell::Span::new(text, text_style),
    ];
    let mut wrapped = wrap_spans(&spans, width);
    if focused && let Some(last) = wrapped.last_mut() {
        push_span(last, "\u{258c}", marker_style);
    }
    wrapped
}

pub fn composer_height(app: &App, box_width: usize) -> usize {
    let inner_width = box_width.saturating_sub(4);
    let mode = composer_mode(app);
    let lines = composer_lines(app, inner_width, mode);
    lines.len().max(1) + 3
}

pub fn draw_composer(
    buffer: &mut CellBuffer,
    app: &App,
    x: usize,
    y: usize,
    box_width: usize,
    unicode: bool,
) -> usize {
    let mode = composer_mode(app);
    let inner_width = box_width.saturating_sub(4);
    let lines = composer_lines(app, inner_width, mode);
    let height = lines.len().max(1) + 3;
    let border = match mode {
        ComposerMode::Default => Role::Tertiary,
        ComposerMode::Focused | ComposerMode::Live => Role::Focus,
    };
    draw_panel(
        buffer,
        x,
        y,
        box_width,
        height,
        PanelStyle::new(Role::Panel, border, unicode, mode == ComposerMode::Focused),
    );
    for (index, line) in lines.iter().enumerate() {
        draw_line(buffer, x + 2, y + 1 + index, line, inner_width);
    }
    let hint_y = y + lines.len().max(1) + 1;
    let hints = [
        ("enter", "send"),
        ("shift+enter", "newline"),
        ("ctrl+k", "commands"),
        ("/", "actions"),
        ("esc", "stop"),
    ];
    draw_hints(
        buffer,
        x + 2,
        hint_y,
        inner_width,
        &hints,
        1,
        mode == ComposerMode::Live,
    );
    height
}

pub fn centered_x(container_width: usize, content_width: usize) -> usize {
    container_width.saturating_sub(content_width) / 2
}
