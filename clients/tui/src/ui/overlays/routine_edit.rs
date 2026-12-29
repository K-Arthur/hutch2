//! The routine editor overlay (Figma TUI section 12, screen 60).

use crate::app::App;
use crate::cell::{CellBuffer, Line, Style, push_span};
use crate::theme::Role;
use crate::ui::text::{chips_line, push_wrapped};
use crate::work::routines::RoutineEdit;

use super::panels::draw_scroll_panel;

const HINTS: [(&str, &str); 5] = [
    ("tab", "next field"),
    ("←/→", "assistant · schedule"),
    ("ctrl+o", "preview"),
    ("ctrl+s", "save"),
    ("esc", "cancel"),
];

pub(super) fn render(
    buffer: &mut CellBuffer,
    app: &App,
    width: usize,
    height: usize,
    edit: &RoutineEdit,
) {
    let box_w = width.saturating_sub(4).clamp(20, 84);
    let inner_w = box_w.saturating_sub(4);
    let mut lines = Vec::new();
    let intro = if edit.existing {
        "Changes keep the routine's retry, overlap and missed-time settings and whether it is on."
    } else {
        "A new routine is saved off; turn it on with space on its row. A routine is a standing instruction, not a standing approval."
    };
    push_wrapped(&mut lines, intro, Style::new().fg(Role::Secondary), inner_w);
    let id_note = if edit.existing { " (fixed)" } else { "" };
    lines.push(field(&format!("id{id_note}"), &edit.id, edit.field == 0));
    lines.push(field("name", &edit.name, edit.field == 1));
    lines.push(field("assistant", &edit.agent, edit.field == 2));
    lines.push(field("schedule", edit.kind_name(), edit.field == 3));
    let (first, second) = edit.labels();
    if let Some(label) = first {
        lines.push(field(label, &edit.first, edit.field == 4));
    }
    if let Some(label) = second {
        lines.push(field(label, &edit.second, edit.field == 5));
    }
    lines.push(field("instruction", &edit.instruction, edit.field == 6));
    if let Some(preview) = &edit.preview {
        push_wrapped(
            &mut lines,
            &format!("next: {preview}"),
            Style::new().fg(Role::Success),
            inner_w,
        );
    }
    if let Some(error) = &edit.error {
        push_wrapped(
            &mut lines,
            &format!("error: {error}"),
            Style::new().fg(Role::Error),
            inner_w,
        );
    }
    lines.push(chips_line(inner_w, &HINTS, &[false; 5]));
    let title = if edit.existing {
        format!("Edit routine · {}", edit.id)
    } else {
        "New routine".to_string()
    };
    draw_scroll_panel(buffer, app, width, height, box_w, &title, &lines, 0, &[]);
}

fn field(label: &str, value: &str, focused: bool) -> Line {
    let mut line = Line::new();
    let label_role = if focused {
        Role::Focus
    } else {
        Role::Secondary
    };
    push_span(
        &mut line,
        format!("{label}: "),
        Style::new().fg(label_role).bold(),
    );
    let value_role = if focused { Role::Text } else { Role::Secondary };
    push_span(
        &mut line,
        format!("[ {value} ]"),
        Style::new().fg(value_role),
    );
    if focused {
        push_span(&mut line, "\u{258c}", Style::new().fg(Role::Focus).bold());
    }
    line
}
