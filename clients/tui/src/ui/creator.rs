//! Creator Studio screen (Figma TUI / Screen 39): live SSE render jobs,
//! filterable content schedule queue with approve/cancel actions, and
//! built-in workflow launcher. Adapts cleanly to 80x24 and 120x40.

use crate::app::App;
use crate::cell::{CellBuffer, Line, Style, draw_line, push_span};
use crate::theme::Role;
use crate::ui::chrome::{reserve_footer, screen_frame};
use crate::ui::components::{PanelStyle, draw_panel, fit_line};
use crate::ui::creator_plan::{draw_check_pane, draw_plan_pane, draw_style_pane};
use crate::ui::creator_rows::{draw_job_rows, draw_queue_pane};
use crate::work::creator::CreatorPane;

const JOB_HINTS: [(&str, &str); 5] = [
    ("1-6", "tab"),
    ("j/k", "move"),
    ("c", "cancel"),
    ("r", "refresh"),
    ("esc", "back"),
];
const QUEUE_HINTS: [(&str, &str); 7] = [
    ("1-6", "tab"),
    ("a", "approve"),
    ("v", "check"),
    ("x", "cancel"),
    ("e", "export"),
    ("f/p", "filter"),
    ("esc", "back"),
];
const PLAN_HINTS: [(&str, &str); 7] = [
    ("1-6", "tab"),
    ("d", "draft 480p"),
    ("a", "approve"),
    ("x", "reject"),
    ("t", "change"),
    ("n", "NLE"),
    ("esc", "back"),
];
const CHECK_HINTS: [(&str, &str); 7] = [
    ("1-6", "tab"),
    ("v", "check"),
    ("i", "intentional"),
    ("m", "defect"),
    ("q", "drafts"),
    ("n", "NLE"),
    ("esc", "back"),
];
const STYLE_HINTS: [(&str, &str); 5] = [
    ("1-6", "tab"),
    ("j/k", "move"),
    ("s", "severity"),
    ("x", "remove"),
    ("esc", "back"),
];
const WF_HINTS: [(&str, &str); 5] = [
    ("1-6", "tab"),
    ("j/k", "move"),
    ("enter", "run"),
    ("r", "refresh"),
    ("esc", "back"),
];

pub fn render(buffer: &mut CellBuffer, app: &App, width: usize, height: usize) {
    let frame = screen_frame(buffer, app, width, height);
    if frame.width < 16 || frame.height < 8 {
        return;
    }
    let hints: &[(&str, &str)] = match app.work.creator.pane {
        CreatorPane::Jobs => &JOB_HINTS,
        CreatorPane::Queue => &QUEUE_HINTS,
        CreatorPane::Workflows => &WF_HINTS,
        CreatorPane::Plan => &PLAN_HINTS,
        CreatorPane::Check => &CHECK_HINTS,
        CreatorPane::Style => &STYLE_HINTS,
    };
    let bottom = reserve_footer(buffer, app, &frame, hints, false);
    let x = frame.x + 2;
    let w = frame.width.saturating_sub(4).max(16);
    let mut y = frame.y;

    if y < bottom {
        draw_header(buffer, app, x, y, w);
        y += 1;
    }
    if y < bottom {
        draw_tabs(buffer, app, x, y, w);
        y += 2;
    }
    if let Some(err) = &app.work.creator.error
        && y < bottom
    {
        let mut line = Line::new();
        push_span(
            &mut line,
            format!("error: {err}"),
            Style::new().fg(Role::Error),
        );
        draw_line(buffer, x, y, &fit_line(&line, w), w);
        y += 1;
    }
    let body_h = bottom.saturating_sub(y);
    match app.work.creator.pane {
        CreatorPane::Jobs => draw_jobs_pane(buffer, app, x, y, w, body_h),
        CreatorPane::Queue => draw_queue_pane(buffer, app, x, y, w, body_h),
        CreatorPane::Workflows => draw_workflows_pane(buffer, app, x, y, w, body_h),
        CreatorPane::Plan => draw_plan_pane(buffer, app, (x, y, w, body_h)),
        CreatorPane::Check => draw_check_pane(buffer, app, (x, y, w, body_h)),
        CreatorPane::Style => draw_style_pane(buffer, app, (x, y, w, body_h)),
    }
}

fn draw_header(buffer: &mut CellBuffer, app: &App, x: usize, y: usize, w: usize) {
    let sse = if app.work.creator.stream_active {
        "SSE live"
    } else {
        "0 req/s idle"
    };
    let mut line = Line::new();
    push_span(
        &mut line,
        "CREATOR STUDIO",
        Style::new().fg(Role::Text).bold(),
    );
    push_span(
        &mut line,
        format!("  ·  /studio  ·  {sse}"),
        Style::new().fg(if app.work.creator.stream_active {
            Role::Primary
        } else {
            Role::Success
        }),
    );
    draw_line(buffer, x, y, &fit_line(&line, w), w);
}

fn draw_tabs(buffer: &mut CellBuffer, app: &App, x: usize, y: usize, w: usize) {
    let c = &app.work.creator;
    let plans = if c.plan.waiting() { " •" } else { "" };
    let long = w >= 96;
    let label = |long_text: String, short_text: &str| {
        if long {
            long_text
        } else {
            short_text.to_string()
        }
    };
    let tabs = [
        (
            CreatorPane::Jobs,
            label(format!("[1] Render Jobs ({})", c.jobs.len()), "[1] Jobs"),
        ),
        (
            CreatorPane::Queue,
            label(
                format!("[2] Content Queue ({})", c.queue.len()),
                "[2] Queue",
            ),
        ),
        (
            CreatorPane::Workflows,
            label(
                format!("[3] Workflows ({})", c.workflows.len()),
                "[3] Flows",
            ),
        ),
        (
            CreatorPane::Plan,
            label(format!("[4] Edit Plan{plans}"), &format!("[4] Plan{plans}")),
        ),
        (
            CreatorPane::Check,
            label("[5] Delivery Check".to_string(), "[5] Check"),
        ),
        (
            CreatorPane::Style,
            label("[6] Style".to_string(), "[6] Style"),
        ),
    ];
    let mut line = Line::new();
    for (idx, (pane, text)) in tabs.iter().enumerate() {
        if idx > 0 {
            push_span(&mut line, if long { "   " } else { " " }, Style::new());
        }
        let active = c.pane == *pane;
        let style = if active {
            Style::new().fg(Role::Primary).bg(Role::Selection).bold()
        } else {
            Style::new().fg(Role::Secondary)
        };
        push_span(&mut line, format!(" {text} "), style);
    }
    draw_line(buffer, x, y, &fit_line(&line, w), w);
}

fn draw_jobs_pane(buffer: &mut CellBuffer, app: &App, x: usize, y: usize, w: usize, h: usize) {
    if h < 3 {
        return;
    }
    draw_panel(
        buffer,
        x,
        y,
        w,
        h,
        PanelStyle::new(Role::Panel, Role::Tertiary, app.unicode, false),
    );
    let inner_w = w.saturating_sub(4);
    let mut row = y + 1;
    let max_row = y + h.saturating_sub(1);
    let jobs = &app.work.creator.jobs;
    if jobs.is_empty() {
        let mut line = Line::new();
        push_span(
            &mut line,
            "No render jobs yet. Start a render in Desktop or via an agent.",
            Style::new().fg(Role::Secondary),
        );
        draw_line(buffer, x + 2, row, &fit_line(&line, inner_w), inner_w);
        return;
    }
    let bar_w = inner_w.clamp(12, 24);
    for (idx, job) in jobs.iter().enumerate() {
        if row + 1 >= max_row {
            break;
        }
        let selected = idx == app.work.creator.job_selected;
        draw_job_rows(buffer, app, job, selected, x + 2, row, inner_w, bar_w);
        row += 3;
    }
}

fn draw_workflows_pane(buffer: &mut CellBuffer, app: &App, x: usize, y: usize, w: usize, h: usize) {
    if h < 3 {
        return;
    }
    draw_panel(
        buffer,
        x,
        y,
        w,
        h,
        PanelStyle::new(Role::Panel, Role::Tertiary, app.unicode, false),
    );
    let inner_w = w.saturating_sub(4);
    let wfs = &app.work.creator.workflows;
    for (idx, wf) in wfs.iter().enumerate() {
        let row = y + 1 + idx * 2;
        if row >= y + h.saturating_sub(1) {
            break;
        }
        let selected = idx == app.work.creator.workflow_selected;
        let bg = if selected {
            Role::Selection
        } else {
            Role::Panel
        };
        let mut line = Line::new();
        push_span(
            &mut line,
            if selected { "▸ " } else { "  " },
            Style::new().fg(Role::Primary).bg(bg).bold(),
        );
        push_span(
            &mut line,
            format!("{} ({})", wf.name, wf.id),
            Style::new().fg(Role::Text).bg(bg).bold(),
        );
        buffer.fill_rect(x + 2, row, inner_w, 1, ' ', Style::new().bg(bg));
        draw_line(buffer, x + 2, row, &fit_line(&line, inner_w), inner_w);
        if row + 1 < y + h.saturating_sub(1) {
            let mut sub = Line::new();
            push_span(
                &mut sub,
                format!("    {}", wf.stages.join(" -> ")),
                Style::new().fg(Role::Secondary),
            );
            draw_line(buffer, x + 2, row + 1, &fit_line(&sub, inner_w), inner_w);
        }
    }
}
