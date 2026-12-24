use crate::app::App;
use crate::cell::{CellBuffer, Line, Style, draw_line, push_span};
use crate::theme::Role;
use crate::ui::chrome::{reserve_footer, screen_frame};
use crate::ui::components::{PanelStyle, draw_panel, fit_line};
use crate::ui::settings_common::{label_line, on_off, row_style, tint_selected};
use crate::ui::t5_common::{draw_header, keep_visible, section_header, settings_tabs, wrapped};

const HINTS: [(&str, &str); 5] = [
    ("j/k", "move"),
    ("enter", "edit"),
    ("s", "save"),
    ("1-5", "tabs"),
    ("esc", "back"),
];

pub(crate) struct Entry {
    pub line: Line,
}

struct Built {
    entries: Vec<Entry>,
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
        "Settings · General",
        "explicit save · confirmed on screen",
        "Budgets and caps come from /v1/policy/caps; approvals batching is the desktop approvals-settings.json; notifications and sync have no readable store in this build.",
    );
    let mut y = frame.y + header_h + 1;
    if y >= content_bottom || inner_w < 20 {
        return;
    }
    settings_tabs(buffer, app, inner_x, y, inner_w, 1);
    y += 2;
    if y >= content_bottom {
        return;
    }
    let panel_h = content_bottom.saturating_sub(y);
    if panel_h < 3 {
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
    let built = build_entries(app, inner_w.saturating_sub(2));
    let selected = app
        .work
        .settings_selected
        .min(app.settings_row_count().saturating_sub(1));
    let (start_line, end_line) = built.ranges.get(selected).copied().unwrap_or((0, 0));
    let visible_h = panel_h.saturating_sub(2);
    let start = keep_visible(start_line, end_line, visible_h);
    for (offset, entry) in built.entries.iter().skip(start).take(visible_h).enumerate() {
        draw_line(
            buffer,
            inner_x + 1,
            y + 1 + offset,
            &fit_line(&entry.line, inner_w.saturating_sub(2)),
            inner_w.saturating_sub(2),
        );
    }
}

fn build_entries(app: &App, width: usize) -> Built {
    let mut entries = Vec::new();
    let mut ranges = vec![(0, 0); app.settings_row_count()];
    entries.push(Entry {
        line: section_header("APPROVALS & SPEND · policy guardrails", width),
    });
    push_row(&mut entries, &mut ranges, 0, row_caps(app, width));
    push_row(&mut entries, &mut ranges, 1, row_batch(app, width));
    entries.push(Entry { line: Line::new() });
    entries.push(Entry {
        line: section_header(
            "DELIVERY & SYNC · store-backed · honest where absent",
            width,
        ),
    });
    push_row(&mut entries, &mut ranges, 2, row_unavailable(app, width, 2));
    push_row(&mut entries, &mut ranges, 3, row_unavailable(app, width, 3));
    entries.push(Entry { line: Line::new() });
    entries.push(Entry {
        line: section_header("DATA & SAFETY · local ownership · desktop actions", width),
    });
    push_row(&mut entries, &mut ranges, 4, row_location(app, width));
    push_row(
        &mut entries,
        &mut ranges,
        5,
        row_desktop_action(app, width, 5),
    );
    push_row(
        &mut entries,
        &mut ranges,
        6,
        row_desktop_action(app, width, 6),
    );
    crate::ui::settings_motion::push_motion_rows(&mut entries, &mut ranges, app, width);
    push_profile_section(&mut entries, &mut ranges, app, width);
    Built { entries, ranges }
}

fn push_profile_section(
    entries: &mut Vec<Entry>,
    ranges: &mut [(usize, usize)],
    app: &App,
    width: usize,
) {
    entries.push(Entry { line: Line::new() });
    entries.push(Entry {
        line: section_header("PROFILE, POSTURE & KEYBOARD", width),
    });
    for row in 11..=14 {
        push_row(entries, ranges, row, row_profile_action(app, width, row));
    }
}

pub(crate) fn push_row(
    entries: &mut Vec<Entry>,
    ranges: &mut [(usize, usize)],
    row: usize,
    lines: Vec<Line>,
) {
    let start = entries.len();
    for line in lines {
        entries.push(Entry { line });
    }
    let end = entries.len().saturating_sub(1);
    if let Some(slot) = ranges.get_mut(row) {
        *slot = (start, end);
    }
}

fn row_caps(app: &App, width: usize) -> Vec<Line> {
    let selected = app.work.settings_selected == 0;
    if let Some(edit) = &app.work.settings_caps_edit {
        let mut lines = Vec::new();
        lines.push(label_line(
            "Spend caps",
            "editing · enter saves",
            selected,
            width,
        ));
        lines.push(caps_fields_line(edit, selected, width));
        if let Some(error) = &edit.error {
            for line in wrapped(
                &format!("error: {error}"),
                Style::new().fg(Role::Error),
                width,
            ) {
                lines.push(tint_selected(line, selected));
            }
        }
        return lines;
    }
    let mut lines = vec![label_line("Spend caps", "enter edit", selected, width)];
    let detail = caps_detail(app);
    for line in wrapped(&detail, Style::new().fg(Role::Secondary), width) {
        lines.push(tint_selected(line, selected));
    }
    lines
}

fn caps_detail(app: &App) -> String {
    let Some(caps) = app.caps.as_ref() else {
        return "caps have not been read from the channel yet".to_string();
    };
    if !caps.available {
        return format!(
            "unavailable: {}",
            caps.unavailable_reason
                .as_deref()
                .unwrap_or("the policy store could not be read")
        );
    }
    format!(
        "per-run {} · per-day {} · {}",
        cap_label(caps.caps.per_run_usd),
        cap_label(caps.caps.per_day_usd),
        app.spend_label()
    )
}

fn cap_label(value: Option<f64>) -> String {
    value
        .map(|amount| format!("${amount:.2}"))
        .unwrap_or_else(|| "not set".to_string())
}

fn caps_fields_line(edit: &crate::work::state::CapsEdit, selected: bool, width: usize) -> Line {
    let base = row_style(selected, Role::Panel);
    let mut line = Line::new();
    push_span(&mut line, "  ", base);
    push_span(
        &mut line,
        if edit.field == 0 { "▸ " } else { "  " },
        Style::new()
            .fg(if edit.field == 0 {
                Role::Focus
            } else {
                Role::Secondary
            })
            .bg(if selected {
                Role::Selection
            } else {
                Role::Panel
            })
            .bold(),
    );
    push_span(&mut line, "per-run ", base);
    push_span(&mut line, format!("[ {} ]", edit.per_run), base);
    if edit.field == 0 {
        push_span(&mut line, "▌", base);
    }
    push_span(&mut line, "  ", base);
    push_span(
        &mut line,
        if edit.field == 1 { "▸ " } else { "  " },
        Style::new()
            .fg(if edit.field == 1 {
                Role::Focus
            } else {
                Role::Secondary
            })
            .bg(if selected {
                Role::Selection
            } else {
                Role::Panel
            })
            .bold(),
    );
    push_span(&mut line, "per-day ", base);
    push_span(&mut line, format!("[ {} ]", edit.per_day), base);
    if edit.field == 1 {
        push_span(&mut line, "▌", base);
    }
    fit_line(&line, width)
}

fn row_batch(app: &App, width: usize) -> Vec<Line> {
    let selected = app.work.settings_selected == 1;
    let pending = app.work.settings_batch_pending;
    let action = if pending.is_some() {
        "s saves · esc discards"
    } else {
        "enter/space toggle"
    };
    let mut lines = vec![label_line("Approvals batching", action, selected, width)];
    let state = if let Some(value) = pending {
        format!(
            "pending {} · saved {} · desktop/approvals-settings.json",
            on_off(value),
            on_off(app.work.batch_setting)
        )
    } else if let Some(error) = &app.work.batch_setting_error {
        format!("store error: {error}")
    } else {
        format!(
            "low-risk approvals batched: {} · desktop/approvals-settings.json",
            on_off(app.work.batch_setting)
        )
    };
    let style = if app.work.batch_setting_error.is_some() && pending.is_none() {
        Style::new().fg(Role::Warning)
    } else {
        Style::new().fg(Role::Secondary)
    };
    for line in wrapped(&state, style, width) {
        lines.push(tint_selected(line, selected));
    }
    lines
}

fn row_unavailable(app: &App, width: usize, row: usize) -> Vec<Line> {
    let selected = app.work.settings_selected == row;
    let (label, value, detail) = if row == 2 {
        (
            "Notifications",
            "unavailable",
            "not available in this build · no desktop or daemon store holds a notifications setting",
        )
    } else {
        (
            "Sync",
            "not in this build",
            "relay and sync land with S4.2; no store or channel route exists here",
        )
    };
    let mut lines = vec![label_line(label, value, selected, width)];
    for line in wrapped(detail, Style::new().fg(Role::Secondary), width) {
        lines.push(tint_selected(line, selected));
    }
    lines
}

fn row_location(app: &App, width: usize) -> Vec<Line> {
    let selected = app.work.settings_selected == 4;
    let mut lines = vec![label_line("Data location", "read-only", selected, width)];
    let path = if app.app_data.as_os_str().is_empty() {
        "app-data folder is not set".to_string()
    } else {
        app.app_data.display().to_string()
    };
    for line in wrapped(&path, Style::new().fg(Role::Secondary), width) {
        lines.push(tint_selected(line, selected));
    }
    lines
}

fn row_desktop_action(app: &App, width: usize, row: usize) -> Vec<Line> {
    let selected = app.work.settings_selected == row;
    let (label, detail) = if row == 5 {
        (
            "Export everything",
            "runs in the desktop Settings (Tauri export); session transcripts export here from the command palette or /export md|json",
        )
    } else {
        (
            "Delete everything",
            "typed confirmation lives in the desktop Settings; this terminal never deletes app data",
        )
    };
    let mut lines = vec![label_line(label, "desktop action", selected, width)];
    for line in wrapped(detail, Style::new().fg(Role::Secondary), width) {
        lines.push(tint_selected(line, selected));
    }
    lines
}

fn row_profile_action(app: &App, width: usize, row: usize) -> Vec<Line> {
    let selected = app.work.settings_selected == row;
    let bot_name = app.bot_name();
    let rules_count = app.work.rules.len();
    let (label, val, detail) = match row {
        11 => (
            "Main assistant",
            format!("{bot_name} →"),
            "name, resident face, pinned model and workspace in Bot settings",
        ),
        12 => (
            "Approval posture",
            "ask ▾".to_string(),
            "pay, sign, delete & new sends always park for your decision",
        ),
        13 => (
            "Standing rules",
            format!("{rules_count} active →"),
            "scoped & expiring rules in Activity (ctrl+g 2)",
        ),
        _ => (
            "Keybindings",
            "default →".to_string(),
            "full keyboard map available via ctrl+/ or ?",
        ),
    };
    let mut lines = vec![label_line(label, &val, selected, width)];
    for line in wrapped(detail, Style::new().fg(Role::Secondary), width) {
        lines.push(tint_selected(line, selected));
    }
    lines
}
