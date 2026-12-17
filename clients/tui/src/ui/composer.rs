use crate::app::{App, Focus};
use crate::cell::{CellBuffer, Line, Span, Style, draw_line, push_span, wrap_spans};
use crate::glyphs::run_glyph;
use crate::theme::Role;
use crate::ui::components::{PanelStyle, draw_hints, draw_panel};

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

pub fn composer_max_lines(app: &App, viewport_height: usize) -> usize {
    let base = if app.composer_expanded { 8 } else { 4 };
    let budget = (viewport_height / 3).max(6);
    base.min(budget.saturating_sub(3).max(1))
}

pub fn composer_lines(
    app: &App,
    inner_width: usize,
    mode: ComposerMode,
    max_lines: usize,
) -> Vec<Line> {
    let width = inner_width.max(4);
    let lines = if mode == ComposerMode::Live {
        composer_live_lines(app, width)
    } else {
        composer_input_lines(app, width, mode == ComposerMode::Focused, app.unicode)
    };
    tail_lines(lines, max_lines.max(1))
}

fn tail_lines(mut lines: Vec<Line>, max_lines: usize) -> Vec<Line> {
    if lines.len() <= max_lines {
        return lines;
    }
    let mut out = lines.split_off(lines.len() - max_lines);
    if let Some(first) = out.first_mut() {
        first.insert(0, Span::new("\u{2026}", Style::new().fg(Role::Secondary)));
    }
    out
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
        let focused = app.focus == Focus::Composer;
        lines.extend(input_spans(app, false, focused, app.unicode, width));
    }
    lines
}

pub fn composer_input_lines(app: &App, width: usize, focused: bool, unicode: bool) -> Vec<Line> {
    let placeholder = if !app.channel_connected
        || app
            .status
            .as_ref()
            .is_some_and(|status| status.needs_start())
    {
        "Daemon offline — press s to start daemon or o for local Ollama\u{2026}"
    } else {
        "Ask Hutch, or give a bot a job\u{2026}"
    };
    input_lines(app, width, focused, unicode, placeholder)
}

pub fn input_lines_capped(
    app: &App,
    width: usize,
    focused: bool,
    unicode: bool,
    placeholder: &str,
    max_lines: usize,
) -> Vec<Line> {
    tail_lines(
        input_lines(app, width, focused, unicode, placeholder),
        max_lines.max(1),
    )
}

pub fn input_lines(
    app: &App,
    width: usize,
    focused: bool,
    unicode: bool,
    placeholder: &str,
) -> Vec<Line> {
    let mut lines = input_spans(app, true, focused, unicode, width);
    if app.composer.is_empty() {
        lines = wrap_spans(
            &[
                Span::new(
                    "> ",
                    if focused {
                        Style::new().fg(Role::Primary).bold()
                    } else {
                        Style::new().fg(Role::Secondary)
                    },
                ),
                Span::new(
                    placeholder,
                    if focused {
                        Style::new().fg(Role::Text)
                    } else {
                        Style::new().fg(Role::Secondary)
                    },
                ),
            ],
            width,
        );
        if focused && let Some(last) = lines.last_mut() {
            push_span(
                last,
                cursor_glyph(unicode),
                Style::new().fg(Role::Primary).bold(),
            );
        }
    }
    lines
}

fn input_spans(
    app: &App,
    visible_when_empty: bool,
    focused: bool,
    unicode: bool,
    width: usize,
) -> Vec<Line> {
    if app.composer.is_empty() && !visible_when_empty {
        return Vec::new();
    }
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
    let cursor = if app.composer_seen_len == app.composer.len() {
        app.composer_cursor_clamped()
    } else {
        app.composer.len()
    };
    let before = &app.composer[..cursor];
    let after = &app.composer[cursor..];
    let mut spans = vec![Span::new("> ", marker_style), Span::new(before, text_style)];
    if focused {
        spans.push(Span::new(cursor_glyph(unicode), marker_style));
    }
    spans.push(Span::new(after, text_style));
    wrap_spans(&spans, width)
}

fn cursor_glyph(unicode: bool) -> &'static str {
    if unicode { "\u{258c}" } else { "|" }
}

pub fn composer_height(app: &App, box_width: usize, max_lines: usize) -> usize {
    let inner_width = box_width.saturating_sub(4);
    let mode = composer_mode(app);
    let lines = composer_lines(app, inner_width, mode, max_lines);
    lines.len().max(1) + 3
}

#[allow(clippy::too_many_arguments)]
pub fn draw_composer(
    buffer: &mut CellBuffer,
    app: &App,
    x: usize,
    y: usize,
    box_width: usize,
    unicode: bool,
    max_lines: usize,
) -> usize {
    let mode = composer_mode(app);
    let inner_width = box_width.saturating_sub(4);
    let lines = composer_lines(app, inner_width, mode, max_lines);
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
