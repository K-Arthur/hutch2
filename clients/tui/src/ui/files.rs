use crate::app::App;
use crate::cell::{CellBuffer, Line, Style, draw_line, push_span, wrap_spans, wrap_text};
use crate::theme::Role;
use crate::ui::chrome::{reserve_footer, screen_frame};
use crate::ui::components::{PanelStyle, draw_panel, fit_line};
use crate::ui::t5_common::{draw_header, keep_visible};
use crate::work::files::Deliverable;

const HINTS: [(&str, &str); 5] = [
    ("j/k", "move"),
    ("enter", "read"),
    ("x", "export desktop"),
    ("r", "reveal desktop"),
    ("esc", "back"),
];

struct Built {
    lines: Vec<Line>,
    ranges: Vec<(usize, usize)>,
}

pub fn render(buffer: &mut CellBuffer, app: &App, width: usize, height: usize) {
    let frame = screen_frame(buffer, app, width, height);
    if frame.width < 16 || frame.height < 8 {
        return;
    }
    let content_bottom = reserve_footer(buffer, app, &frame, &HINTS, false);
    let inner_x = frame.x + 2;
    let inner_w = frame.width.saturating_sub(4);
    let header_h = draw_header(
        buffer,
        app,
        inner_x,
        frame.y,
        inner_w,
        "Files",
        "deliverables · drafts folder · read-only",
        "S2.10 deliverables from the drafts folder sidecars, with the prompt and sources each sidecar names. Opening reads in place; nothing is written to your folders.",
    );
    let mut y = frame.y + header_h + 1;
    if y >= content_bottom || inner_w < 20 {
        return;
    }
    y = draw_deliverables_error(buffer, app, inner_x, y, inner_w, content_bottom);
    if y >= content_bottom {
        return;
    }
    let panel_h = content_bottom.saturating_sub(y);
    if panel_h < 3 || inner_w < 8 {
        return;
    }
    draw_panel(
        buffer,
        inner_x,
        y,
        inner_w,
        panel_h,
        PanelStyle::new(Role::Panel, Role::Tertiary, app.unicode, false),
    );
    let content_w = inner_w.saturating_sub(2);
    let visible_h = panel_h.saturating_sub(2);
    if app.work.deliverables.is_empty() {
        draw_empty(buffer, app, inner_x + 1, y + 1, content_w, visible_h);
        return;
    }
    draw_deliverables_list(buffer, app, inner_x + 1, y + 1, content_w, visible_h);
}

fn draw_deliverables_error(
    buffer: &mut CellBuffer,
    app: &App,
    x: usize,
    y: usize,
    width: usize,
    bottom: usize,
) -> usize {
    let Some(error) = &app.work.deliverables_error else {
        return y;
    };
    if y >= bottom {
        return y;
    }
    let mut line = Line::new();
    push_span(
        &mut line,
        format!("drafts folder unavailable: {error}"),
        Style::new().fg(Role::Warning),
    );
    draw_line(buffer, x, y, &fit_line(&line, width), width);
    y + 1
}

fn draw_deliverables_list(
    buffer: &mut CellBuffer,
    app: &App,
    x: usize,
    y: usize,
    width: usize,
    visible_h: usize,
) {
    let built = build_lines(app, width);
    let selected = app
        .work
        .files_selected
        .min(app.work.deliverables.len().saturating_sub(1));
    let (start_line, end_line) = built.ranges.get(selected).copied().unwrap_or((0, 0));
    let start = keep_visible(start_line, end_line, visible_h);
    for (offset, line) in built.lines.iter().skip(start).take(visible_h).enumerate() {
        draw_line(buffer, x, y + offset, &fit_line(line, width), width);
    }
}

fn draw_empty(buffer: &mut CellBuffer, app: &App, x: usize, y: usize, width: usize, height: usize) {
    let mut lines = wrap_text(
        "No deliverables in the drafts folder yet.",
        width,
        Style::new().fg(Role::Secondary).bold(),
    );
    lines.extend(wrap_text(
        &format!(
            "Drafts written by the desktop deliverables sync appear here from {}.",
            crate::work::files::drafts_dir(&app.app_data).display()
        ),
        width,
        Style::new().fg(Role::Secondary),
    ));
    for (offset, line) in lines.iter().take(height).enumerate() {
        draw_line(buffer, x, y + offset, &fit_line(line, width), width);
    }
}

fn build_lines(app: &App, width: usize) -> Built {
    let mut built = Built {
        lines: Vec::new(),
        ranges: Vec::new(),
    };
    for (index, item) in app.work.deliverables.iter().enumerate() {
        let selected = index == app.work.files_selected;
        let start = built.lines.len();
        push_deliverable(&mut built.lines, app, item, selected, width);
        built.lines.push(Line::new());
        let end = built.lines.len().saturating_sub(1);
        built.ranges.push((start, end));
    }
    built
}

fn push_deliverable(
    lines: &mut Vec<Line>,
    app: &App,
    item: &Deliverable,
    selected: bool,
    width: usize,
) {
    let base = if selected {
        Style::new().fg(Role::Text).bg(Role::Selection)
    } else {
        Style::new().fg(Role::Secondary).bg(Role::Panel)
    };
    let mut title = Line::new();
    push_span(&mut title, if selected { "> " } else { "  " }, base.bold());
    push_span(
        &mut title,
        format!("{} ", item.state_glyph(app.unicode)),
        if selected {
            base.bold()
        } else {
            Style::new().fg(Role::Primary).bold()
        },
    );
    push_span(&mut title, item.name.clone(), base.bold());
    push_span(
        &mut title,
        format!(
            " · {} · {} · {}",
            empty_or(&item.kind, "kind not recorded"),
            empty_or(&item.size, "size not recorded"),
            item.state_word()
        ),
        base,
    );
    push_line(lines, &title, width, selected);
    let meta = format!(
        "    made by {} · {} · run {} · chat {}",
        item.author(),
        empty_or(&item.when, "when not recorded"),
        empty_or(&item.run_id, "not recorded"),
        empty_or(&item.from_chat_id, "not recorded")
    );
    push_text_line(lines, &meta, base, width);
    if !item.prompt.trim().is_empty() {
        push_text_line(
            lines,
            &format!("    prompt: {}", item.prompt.trim()),
            base,
            width,
        );
    }
    let sources = source_summary(item);
    push_text_line(lines, &format!("    sources: {sources}"), base, width);
}

fn source_summary(item: &Deliverable) -> String {
    if item.source_items.is_empty() {
        if item.sources.trim().is_empty() {
            return "none recorded on the sidecar".to_string();
        }
        return item.sources.trim().to_string();
    }
    let mut parts = Vec::new();
    for source in &item.source_items {
        let seq = source
            .seq
            .map(|value| format!("seq {value}"))
            .unwrap_or_else(|| "seq not recorded".to_string());
        let detail = if source.detail.trim().is_empty() {
            String::new()
        } else {
            format!(" {}", source.detail.trim())
        };
        parts.push(format!(
            "{} {}{} ({seq})",
            source.kind, source.label, detail
        ));
    }
    parts.join(" · ")
}

fn empty_or<'a>(value: &'a str, fallback: &'a str) -> &'a str {
    if value.trim().is_empty() {
        fallback
    } else {
        value.trim()
    }
}

fn push_line(lines: &mut Vec<Line>, line: &Line, width: usize, selected: bool) {
    for wrapped in wrap_spans(line, width.max(1)) {
        if selected {
            let mut recolored = Line::new();
            for span in &wrapped {
                let style = if span.style.bold {
                    Style::new().fg(Role::Text).bg(Role::Selection).bold()
                } else {
                    Style::new().fg(Role::Text).bg(Role::Selection)
                };
                push_span(&mut recolored, span.text.clone(), style);
            }
            lines.push(recolored);
        } else {
            lines.push(wrapped);
        }
    }
}

fn push_text_line(lines: &mut Vec<Line>, text: &str, base: Style, width: usize) {
    for wrapped in wrap_text(text, width.max(1), base) {
        lines.push(wrapped);
    }
}
