use crate::app::App;
use crate::cell::{CellBuffer, Line, Style, draw_line, push_span, wrap_spans, wrap_text};
use crate::theme::Role;
use crate::ui::chrome::{reserve_footer, screen_frame};
use crate::ui::components::{PanelStyle, draw_panel, fit_line};
use crate::ui::t5_common::{draw_header, keep_visible};
use crate::work::routines::{RoutineKind, RoutineOutcome, RoutineView};

const HINTS: [(&str, &str); 8] = [
    ("j/k", "move"),
    ("enter", "open run or bot"),
    ("p", "pause / resume"),
    ("r", "run routine once"),
    ("h", "history"),
    ("n/e", "new / edit"),
    ("w/x", "webhook token"),
    ("esc", "back"),
];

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
        "Routines",
        "pauses stop schedules and triggers on that assistant",
        "Routine files from /v1/routines, schedules and event triggers from /v1/bots, scheduler records and /v1/digest. A routine is a standing instruction, not a standing approval; barred classes still park every time.",
    );
    let mut y = frame.y + header_h + 1;
    if y >= content_bottom || inner_w < 20 {
        return;
    }
    y = draw_digest_line(buffer, app, inner_x, y, inner_w, content_bottom);
    if y >= content_bottom {
        return;
    }
    y = draw_error_lines(buffer, app, inner_x, y, inner_w, content_bottom);
    if y >= content_bottom {
        return;
    }
    let panel_h = content_bottom.saturating_sub(y);
    if panel_h < 3 {
        return;
    }
    draw_routine_panel(buffer, app, inner_x, y, inner_w, panel_h);
}

fn draw_routine_panel(
    buffer: &mut CellBuffer,
    app: &App,
    x: usize,
    y: usize,
    width: usize,
    panel_h: usize,
) {
    draw_panel(
        buffer,
        x,
        y,
        width,
        panel_h,
        PanelStyle::new(Role::Panel, Role::Tertiary, app.unicode, false),
    );
    let content_w = width.saturating_sub(2);
    let visible_h = panel_h.saturating_sub(2);
    let built = build_lines(app, content_w);
    if built.lines.is_empty() {
        draw_routine_empty(buffer, x + 1, y + 1, content_w);
        return;
    }
    let selected = app
        .work
        .routines_selected
        .min(app.work.routines.len().saturating_sub(1));
    let (start_line, end_line) = built.ranges.get(selected).copied().unwrap_or((0, 0));
    let start = keep_visible(start_line, end_line, visible_h);
    for (offset, line) in built.lines.iter().skip(start).take(visible_h).enumerate() {
        draw_line(
            buffer,
            x + 1,
            y + 1 + offset,
            &fit_line(line, content_w),
            content_w,
        );
    }
}

fn draw_routine_empty(buffer: &mut CellBuffer, x: usize, y: usize, width: usize) {
    let mut line = Line::new();
    push_span(
        &mut line,
        "No routines configured: no bot has a cron schedule or event trigger, and no watcher source names a bot.",
        Style::new().fg(Role::Secondary),
    );
    draw_line(buffer, x, y, &fit_line(&line, width), width);
}

fn draw_digest_line(
    buffer: &mut CellBuffer,
    app: &App,
    x: usize,
    y: usize,
    width: usize,
    bottom: usize,
) -> usize {
    let lines = if let Some(digest) = &app.work.digest {
        let mut qualifying = digest.summary.clone();
        if !digest.scheduled_for_local.trim().is_empty() {
            qualifying = format!(
                "DIGEST · {} {} · {qualifying}",
                digest.scheduled_for_local, digest.timezone
            );
        }
        wrapped_styled(&qualifying, Style::new().fg(Role::Secondary), width)
    } else if let Some(message) = &app.work.digest_not_ready {
        wrapped_styled(
            &format!("DIGEST · not ready · {message}"),
            Style::new().fg(Role::Secondary),
            width,
        )
    } else if let Some(error) = &app.work.digest_error {
        wrapped_styled(
            &format!("DIGEST unavailable · {error}"),
            Style::new().fg(Role::Warning),
            width,
        )
    } else {
        wrapped_styled(
            "DIGEST · not loaded yet",
            Style::new().fg(Role::Secondary),
            width,
        )
    };
    draw_wrapped_rows(buffer, x, y, width, bottom - y, &lines)
}

fn draw_error_lines(
    buffer: &mut CellBuffer,
    app: &App,
    x: usize,
    y: usize,
    width: usize,
    bottom: usize,
) -> usize {
    let mut lines = Vec::new();
    if let Some(error) = &app.work.store_records_error {
        lines.extend(wrapped_styled(
            &format!("scheduler records unavailable: {error}"),
            Style::new().fg(Role::Warning),
            width,
        ));
    }
    if let Some(error) = &app.work.routines_watchers.error {
        lines.extend(wrapped_styled(
            &format!("watcher config error: {error}"),
            Style::new().fg(Role::Warning),
            width,
        ));
    }
    if lines.is_empty() {
        return y;
    }
    draw_wrapped_rows(buffer, x, y, width, bottom - y, &lines)
}

fn draw_wrapped_rows(
    buffer: &mut CellBuffer,
    x: usize,
    y: usize,
    width: usize,
    height: usize,
    lines: &[Line],
) -> usize {
    for (offset, line) in lines.iter().take(height).enumerate() {
        draw_line(buffer, x, y + offset, &fit_line(line, width), width);
    }
    y + lines.len().min(height)
}

fn wrapped_styled(text: &str, style: Style, width: usize) -> Vec<Line> {
    wrap_text(text, width.max(1), style)
}

struct Built {
    lines: Vec<Line>,
    ranges: Vec<(usize, usize)>,
}

fn build_lines(app: &App, width: usize) -> Built {
    let mut built = Built {
        lines: Vec::new(),
        ranges: Vec::new(),
    };
    for (index, routine) in app.work.routines.iter().enumerate() {
        let selected = index == app.work.routines_selected;
        let start = built.lines.len();
        push_routine(&mut built.lines, routine, selected, app.unicode, width);
        if let Some(path) = &routine.hook_path {
            let label = token_label(app, &routine.bot_id, path);
            push_field(&mut built.lines, "token", &label, width, selected);
        }
        built.lines.push(Line::new());
        let end = built.lines.len().saturating_sub(1);
        built.ranges.push((start, end));
    }
    built
}

fn push_routine(
    lines: &mut Vec<Line>,
    routine: &RoutineView,
    selected: bool,
    unicode: bool,
    width: usize,
) {
    let (glyph, status_word, role) = outcome_summary(routine.outcome.as_ref(), unicode);
    let base = if selected {
        Style::new().fg(Role::Text).bg(Role::Selection).bold()
    } else {
        Style::new().fg(Role::Secondary).bg(Role::Panel)
    };
    let mut title = Line::new();
    push_span(&mut title, if selected { "> " } else { "  " }, base);
    push_span(
        &mut title,
        format!("{glyph} "),
        if selected {
            base
        } else {
            Style::new().fg(role).bold()
        },
    );
    push_span(&mut title, routine.title.clone(), base.bold());
    push_span(
        &mut title,
        format!(
            " · {} · {} · {}",
            routine.bot_name,
            routine.kind.label(),
            if routine.paused {
                paused_word(routine)
            } else {
                status_word
            }
        ),
        base,
    );
    push_wrapped(lines, &title, width, selected);
    push_field(lines, "cadence", &routine.cadence, width, selected);
    let next = if routine.paused {
        paused_word(routine).to_string()
    } else if let Some(error) = &routine.next_error {
        format!("unknown ({error})")
    } else if routine.next_label.trim().is_empty() {
        "not recorded".to_string()
    } else {
        routine.next_label.clone()
    };
    push_field(lines, "next", &next, width, selected);
    let last = match &routine.outcome {
        Some(outcome) => format_outcome(outcome),
        None => "no scheduler record yet".to_string(),
    };
    push_field(lines, "last", &last, width, selected);
    push_routine_state(lines, routine, width, selected);
}

fn token_label(app: &App, bot_id: &str, path: &str) -> String {
    let Some(list) = app.work.hooks.as_deref() else {
        return "not loaded yet".to_string();
    };
    match crate::work::routines::hooks::find(list, bot_id, path) {
        Some(hook) if hook.token_set => format!(
            "set · send it in X-Hutch-Hook-Token to POST {} · w replaces · x removes",
            hook.inbound_path
        ),
        Some(_) => "none · callers use the old bearer route · w makes one".to_string(),
        None => "the daemon does not list this trigger".to_string(),
    }
}

fn paused_word(routine: &RoutineView) -> &'static str {
    if routine.kind == RoutineKind::Routine {
        "off"
    } else {
        "paused"
    }
}

fn push_routine_state(lines: &mut Vec<Line>, routine: &RoutineView, width: usize, selected: bool) {
    let mode = if routine.kind == RoutineKind::Routine {
        if routine.paused {
            "off · space turns this routine on · r runs it once now".to_string()
        } else {
            "on · space turns this routine off · r runs it once now".to_string()
        }
    } else if routine.paused {
        format!(
            "paused · {} · p resumes this assistant",
            routine
                .paused_since
                .as_deref()
                .unwrap_or("time not recorded")
        )
    } else {
        "active · p pauses this assistant".to_string()
    };
    push_field(lines, "state", &mode, width, selected);
}

fn outcome_summary(outcome: Option<&RoutineOutcome>, unicode: bool) -> (char, &'static str, Role) {
    match (outcome.map(|item| item.status.as_str()), unicode) {
        (Some("fired"), true) => ('\u{2713}', "fired", Role::Success),
        (Some("fired"), false) => ('v', "fired", Role::Success),
        (Some("skipped"), true) => ('\u{25d0}', "skipped", Role::Warning),
        (Some("skipped"), false) => ('~', "skipped", Role::Warning),
        (Some("failed"), true) => ('\u{2715}', "failed", Role::Error),
        (Some("failed"), false) => ('x', "failed", Role::Error),
        (Some("interrupted"), true) => ('\u{2715}', "interrupted", Role::Error),
        (Some("interrupted"), false) => ('x', "interrupted", Role::Error),
        (Some("armed"), true) => ('\u{25cb}', "armed", Role::Secondary),
        (Some("armed"), false) => ('.', "armed", Role::Secondary),
        (Some("attempt"), true) => ('\u{25d0}', "attempting", Role::Primary),
        (Some("attempt"), false) => ('~', "attempting", Role::Primary),
        (Some("starting" | "queued" | "retrying"), true) => ('\u{25d0}', "pending", Role::Primary),
        (Some("starting" | "queued" | "retrying"), false) => ('~', "pending", Role::Primary),
        (_, true) => ('\u{25cb}', "not run yet", Role::Secondary),
        (_, false) => ('.', "not run yet", Role::Secondary),
    }
}

fn format_outcome(outcome: &RoutineOutcome) -> String {
    let when = if outcome.when.trim().is_empty() {
        String::new()
    } else {
        format!(" · {}", outcome.when)
    };
    let status = outcome.status.clone();
    let detail = outcome.detail.clone();
    format!("{status} · {detail}{when}")
}

fn push_field(lines: &mut Vec<Line>, label: &str, value: &str, width: usize, selected: bool) {
    let base = if selected {
        Style::new().fg(Role::Text).bg(Role::Selection)
    } else {
        Style::new().fg(Role::Secondary).bg(Role::Panel)
    };
    let mut line = Line::new();
    push_span(&mut line, format!("    {label}: "), base.bold());
    push_span(&mut line, value.to_string(), base);
    push_wrapped(lines, &line, width, selected);
}

fn push_wrapped(lines: &mut Vec<Line>, line: &Line, width: usize, selected: bool) {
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
