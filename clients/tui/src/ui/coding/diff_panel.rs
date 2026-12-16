use crate::app::App;
use crate::cell::{CellBuffer, Line, Style, draw_line, push_span};
use crate::glyphs::action_for;
use crate::theme::Role;
use crate::ui::components::{PanelStyle, draw_panel, fit_line};
use crate::ui::text::{push_wrapped, wrap_line};
use crate::work::diff::{DiffLine, DiffView};

pub(crate) fn diff_lines(app: &App, diff: &DiffView, width: usize) -> Vec<Line> {
    let mut lines = Vec::new();
    let note_role = if diff.artifact_available {
        Role::Success
    } else {
        Role::Warning
    };
    push_wrapped(&mut lines, &diff.note, Style::new().fg(note_role), width);
    if diff.entries.is_empty() {
        let text = if diff.artifact_available {
            "The artifact carries no file changes."
        } else {
            "No file-change records in this run; no diff artifact exists on this build."
        };
        push_wrapped(&mut lines, text, Style::new().fg(Role::Secondary), width);
        return lines;
    }
    for entry in &diff.entries {
        push_entry(app, entry, &mut lines, width);
    }
    lines
}

fn push_entry(
    app: &App,
    entry: &crate::work::diff::ChangeEntry,
    lines: &mut Vec<Line>,
    width: usize,
) {
    let mut header = Line::new();
    push_span(
        &mut header,
        format!("{} · {} · {}", entry.path, entry.state, entry.approval),
        Style::new().fg(Role::Text).bold(),
    );
    let action = action_for(&entry.tool);
    let icon = if app.unicode {
        action.unicode.to_string()
    } else {
        action.ascii.to_string()
    };
    push_span(
        &mut header,
        format!(" {icon} {} · {}", entry.tool, entry.change_counts()),
        Style::new().fg(Role::Secondary),
    );
    if let Some(trace) = &entry.trace {
        push_span(
            &mut header,
            format!(" · {}", trace.label()),
            Style::new().fg(Role::Tertiary),
        );
    }
    lines.extend(wrap_line(&header, width));
    for line in &entry.lines {
        let style = match line {
            DiffLine::Add(_) => Style::new().fg(Role::Success),
            DiffLine::Del(_) => Style::new().fg(Role::Error),
            DiffLine::Context(_) => Style::new().fg(Role::Secondary),
            DiffLine::Note(_) => Style::new().fg(Role::Tertiary),
        };
        let text = format!("{}{}", line.prefix(), line.text());
        push_wrapped(lines, &text, style, width);
    }
}

fn diff_title(artifact: bool, role: Role) -> Line {
    let mut title = Line::new();
    push_span(
        &mut title,
        if artifact {
            "Diff · S1.11 artifact"
        } else {
            "Diff · record-derived (no S1.11 artifact)"
        },
        Style::new().fg(role).bold(),
    );
    push_span(
        &mut title,
        "  enter full diff",
        Style::new().fg(Role::Tertiary),
    );
    title
}

fn title_is_artifact(lines: &[Line]) -> bool {
    lines
        .first()
        .is_some_and(|line| crate::cell::line_text(line).starts_with("S1.11 diff artifact"))
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_diff_panel(
    buffer: &mut CellBuffer,
    app: &App,
    lines: &[Line],
    scroll: usize,
    x: usize,
    y: usize,
    width: usize,
    height: usize,
) {
    if height < 3 {
        return;
    }
    let artifact = title_is_artifact(lines);
    let role = if artifact {
        Role::Success
    } else {
        Role::Warning
    };
    draw_panel(
        buffer,
        x,
        y,
        width,
        height,
        PanelStyle::new(Role::Panel, role, app.unicode, true),
    );
    let title = diff_title(artifact, role);
    let content_w = width.saturating_sub(4);
    draw_line(
        buffer,
        x + 2,
        y + 1,
        &fit_line(&title, content_w),
        content_w,
    );
    let inner_h = height.saturating_sub(3);
    let max_start = lines.len().saturating_sub(inner_h);
    let start = scroll.min(max_start);
    for (index, line) in lines.iter().skip(start).take(inner_h).enumerate() {
        draw_line(
            buffer,
            x + 2,
            y + 2 + index,
            &fit_line(line, width.saturating_sub(4)),
            width.saturating_sub(4),
        );
    }
}
