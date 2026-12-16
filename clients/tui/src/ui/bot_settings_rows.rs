use crate::app::App;
use crate::cell::{Line, Style, line_width, push_span};
use crate::model::BotView;
use crate::theme::Role;
use crate::ui::components::fit_line;
use crate::ui::t5_common::section_header;
use crate::work::BotFieldKind;

pub(super) fn push_budget_section(
    app: &App,
    bot: &BotView,
    w: usize,
    lines: &mut Vec<Line>,
    ranges: &mut [(usize, usize)],
) {
    lines.push(heading_with_right(
        "MODEL, PRIVACY & BUDGET",
        "per-bot isolated key",
        w,
    ));
    let model = bot
        .model
        .as_ref()
        .and_then(|m| m.model.as_deref())
        .unwrap_or("default router");
    let provider = bot
        .model
        .as_ref()
        .and_then(|m| m.provider.as_deref())
        .unwrap_or("auto");
    let mv = format!("{model} · {provider}");
    push_row(
        lines,
        ranges,
        3,
        row_line(app, 3, 0, "Pinned model", &mv, "change →", w),
    );
    let cap_text = match app.caps.as_ref().and_then(|c| c.caps.per_day_usd) {
        Some(day) => format!("${day:.2} / day"),
        None => "no day cap".to_string(),
    };
    let cap_row = row_line(app, 4, 0, "Daily spend cap", &cap_text, "edit cap →", w);
    push_row(lines, ranges, 4, cap_row);
    push_privacy_and_memory(app, bot, w, lines, ranges);
}

fn push_privacy_and_memory(
    app: &App,
    bot: &BotView,
    w: usize,
    lines: &mut Vec<Line>,
    ranges: &mut [(usize, usize)],
) {
    let zdr = bot.model.as_ref().is_some_and(|m| m.zdr);
    let zdr_text = if zdr {
        "on · requiring ZDR endpoints"
    } else {
        "off · space to require ZDR endpoints"
    };
    let zdr_right = if zdr { "● on" } else { "○ off" };
    let zdr_row = row_line(app, 5, 0, "Zero data retention", zdr_text, zdr_right, w);
    push_row(lines, ranges, 5, zdr_row);
    let mem = bot
        .memory
        .as_ref()
        .filter(|m| !m.shared_with.is_empty())
        .map(|m| format!("shared with {}", m.shared_with.join(", ")))
        .unwrap_or_else(|| "isolated + About You".to_string());
    push_row(
        lines,
        ranges,
        6,
        row_line(app, 6, 0, "Memory file", &mem, "open →", w),
    );
}

pub(super) fn push_autonomy_section(
    app: &App,
    bot: &BotView,
    w: usize,
    lines: &mut Vec<Line>,
    ranges: &mut [(usize, usize)],
) {
    lines.push(heading_with_right(
        "AUTONOMY, TOOLS & ROUTINES",
        "pay, sign, delete always ask",
        w,
    ));
    let posture_row = row_line(
        app,
        7,
        0,
        "Approval posture",
        "ask · inherits global barred classes",
        "ask ▾",
        w,
    );
    push_row(lines, ranges, 7, posture_row);
    let tools = bot
        .tools
        .as_ref()
        .map(|t| format!("{} tools · {}", t.len(), t.join(", ")))
        .unwrap_or_else(|| "default policy tools".to_string());
    push_row(
        lines,
        ranges,
        8,
        row_line(app, 8, 0, "Allowed tools", &tools, "manage →", w),
    );
    let ws = bot.workspace.as_deref().unwrap_or("not set");
    let ws_val = edit_or(app, BotFieldKind::Workspace, ws);
    push_row(
        lines,
        ranges,
        9,
        row_line(app, 9, 0, "Workspace scope", &ws_val, "change →", w),
    );
    let sched = bot
        .schedule
        .as_ref()
        .and_then(|s| s.expression.as_deref())
        .unwrap_or("manual only");
    push_row(
        lines,
        ranges,
        10,
        row_line(app, 10, 0, "Assigned routines", sched, "view →", w),
    );
}

pub(super) fn row_line(
    app: &App,
    row: usize,
    left_pad: usize,
    label: &str,
    value: &str,
    right: &str,
    width: usize,
) -> Line {
    let selected = app.work.t6.bot_settings_selected == row;
    let bg = if selected {
        Role::Selection
    } else {
        Role::Panel
    };
    let mut line = Line::new();
    if left_pad > 0 {
        push_span(
            &mut line,
            " ".repeat(left_pad),
            Style::new().bg(Role::Panel),
        );
    }
    let mark = if selected { "▸ " } else { "  " };
    push_span(
        &mut line,
        mark,
        Style::new().fg(Role::Primary).bg(bg).bold(),
    );
    let l_role = if selected {
        Role::Text
    } else {
        Role::Secondary
    };
    push_span(
        &mut line,
        format!("{label:<20}"),
        Style::new().fg(l_role).bg(bg).bold(),
    );
    push_span(&mut line, value, Style::new().fg(Role::Text).bg(bg));
    let used = line_width(&line);
    let right_w = right.chars().count();
    if used + 2 + right_w <= width {
        push_span(
            &mut line,
            " ".repeat(width - used - right_w),
            Style::new().bg(bg),
        );
        let r_role = if selected {
            Role::Focus
        } else {
            Role::Tertiary
        };
        push_span(&mut line, right, Style::new().fg(r_role).bg(bg));
    }
    fit_line(&line, width)
}

pub(super) fn edit_or(app: &App, field: BotFieldKind, fallback: &str) -> String {
    if let Some(edit) = &app.work.t6.bot_settings_edit
        && edit.field == field
    {
        let err = edit
            .error
            .as_deref()
            .map(|e| format!(" ({e})"))
            .unwrap_or_default();
        return format!("{}\u{258c}{err}", edit.value);
    }
    fallback.to_string()
}

pub(super) fn heading_with_right(title: &str, right: &str, width: usize) -> Line {
    let mut line = section_header(title, width);
    let used = line_width(&line);
    let rw = right.chars().count();
    if used + 2 + rw <= width {
        push_span(
            &mut line,
            " ".repeat(width - used - rw),
            Style::new().bg(Role::Panel),
        );
        push_span(
            &mut line,
            right,
            Style::new().fg(Role::Tertiary).bg(Role::Panel),
        );
    }
    line
}

pub(super) fn push_row(
    lines: &mut Vec<Line>,
    ranges: &mut [(usize, usize)],
    row: usize,
    line: Line,
) {
    let idx = lines.len();
    lines.push(line);
    if let Some(slot) = ranges.get_mut(row) {
        *slot = (idx, idx);
    }
}
