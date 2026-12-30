//! The routine editor overlay (Figma TUI section 12, screen 60).

use crate::app::App;
use crate::cell::{CellBuffer, Line, Style, push_span};
use crate::theme::Role;
use crate::ui::text::{chips_line, push_wrapped};
use crate::work::routines::RoutineEdit;

use super::panels::draw_scroll_panel;

const HINTS: [(&str, &str); 5] = [
    ("tab", "next field"),
    ("←/→", "assistant · schedule · toggles"),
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
    lines.extend(editor_more_fields(edit));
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

fn editor_more_fields(edit: &RoutineEdit) -> Vec<Line> {
    let value = |index: usize, text: &str| field(text_title(index), text, edit.field == index);
    vec![
        value(7, &edit.webhook),
        value(8, &edit.watcher),
        value(9, &edit.wait_seconds),
        value(10, &edit.condition_url),
        value(11, &edit.notify_text),
        value(12, &edit.alert_after),
        value(13, &edit.alert_cooldown_hours),
        value(14, &edit.retry_attempts),
        value(15, &edit.retry_backoff),
        value(
            16,
            if edit.overlap_skip {
                "skip"
            } else {
                "queue one"
            },
        ),
        value(
            17,
            if edit.missed_skip {
                "skip"
            } else {
                "run latest once"
            },
        ),
        value(18, if edit.delivery_feed { "on" } else { "off" }),
        value(
            19,
            if edit.delivery_conversation {
                "on"
            } else {
                "off"
            },
        ),
    ]
}

fn text_title(index: usize) -> &'static str {
    [
        "webhook path",
        "watcher source",
        "wait (seconds)",
        "only if page (URL)",
        "notify text",
        "alert after failures",
        "alert cooldown (hours)",
        "tries",
        "backoff seconds",
        "overlap",
        "missed runs",
        "results to Feed",
        "results to conversation",
    ][index - 7]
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
