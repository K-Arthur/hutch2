//! Panes 4 to 6 of the Creator screen: the edit plan waiting for approval, the
//! delivery check, and the style with its hard-no rules. Every figure is
//! computed from the plan, report or profile the daemon holds.

use crate::app::App;
use crate::cell::{CellBuffer, Line, Style, draw_line, push_span};
use crate::theme::Role;
use crate::ui::components::{PanelStyle, draw_panel, fit_line};
use crate::work::creator_plan::{Cost, PlanCard, PlanPhase, PlanRow, clock};
use crate::work::creator_qc::{CheckState, QcCard};

mod style;
pub(super) use style::draw_style_pane;

/// One line of a pane: coloured pieces, and whether it is the selected row.
struct Row {
    parts: Vec<(String, Role, bool)>,
    selected: bool,
}

impl Row {
    fn new() -> Self {
        Self {
            parts: Vec::new(),
            selected: false,
        }
    }

    fn put(mut self, text: impl Into<String>, role: Role, bold: bool) -> Self {
        self.parts.push((text.into(), role, bold));
        self
    }

    fn text(self, text: impl Into<String>) -> Self {
        self.put(text, Role::Text, false)
    }

    fn dim(self, text: impl Into<String>) -> Self {
        self.put(text, Role::Secondary, false)
    }

    fn selected(mut self, on: bool) -> Self {
        self.selected = on;
        self
    }
}

fn panel(buffer: &mut CellBuffer, app: &App, area: (usize, usize, usize, usize)) {
    let (x, y, w, h) = area;
    draw_panel(
        buffer,
        x,
        y,
        w,
        h,
        PanelStyle::new(Role::Panel, Role::Tertiary, app.unicode, false),
    );
}

/// Draws the rows that fit, keeping the selected one in view.
fn draw_rows(buffer: &mut CellBuffer, area: (usize, usize, usize, usize), rows: &[Row]) {
    let (x, y, w, h) = area;
    let visible = h.saturating_sub(2);
    let inner = w.saturating_sub(4);
    let at = rows.iter().position(|row| row.selected).unwrap_or(0);
    let start = (at + 1).saturating_sub(visible);
    for (offset, row) in rows.iter().skip(start).take(visible).enumerate() {
        let bg = if row.selected {
            Role::Selection
        } else {
            Role::Panel
        };
        let mut line = Line::new();
        for (text, role, bold) in &row.parts {
            let style = Style::new().fg(*role).bg(bg);
            push_span(
                &mut line,
                text.clone(),
                if *bold { style.bold() } else { style },
            );
        }
        let row_y = y + 1 + offset;
        buffer.fill_rect(x + 2, row_y, inner, 1, ' ', Style::new().bg(bg));
        draw_line(buffer, x + 2, row_y, &fit_line(&line, inner), inner);
    }
}

fn marker(selected: bool) -> &'static str {
    if selected { "▸ " } else { "  " }
}

fn money(cost: &Cost) -> String {
    match cost {
        Cost::None => "none".to_string(),
        Cost::Usd(usd) => format!("est. ${usd:.2}"),
        Cost::Unavailable => "estimate unavailable".to_string(),
    }
}

fn phase_row(plan: &PlanCard) -> Row {
    let (label, role) = match plan.phase {
        PlanPhase::NeedsYou => ("NEEDS YOU", Role::Warning),
        PlanPhase::Approved => ("APPROVED", Role::Success),
        PlanPhase::Rejected => ("REJECTED", Role::Error),
    };
    Row::new()
        .put("Edit plan ", Role::Text, true)
        .dim(format!("{} · revision {} · ", plan.plan_id, plan.revision))
        .put(format!("[{label}]"), role, true)
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

fn summary_rows(plan: &PlanCard) -> [Row; 2] {
    [
        Row::new().text(format!(
            "{} of {} takes kept · {} runtime · {} · {}",
            plan.takes_kept(),
            plan.takes_total(),
            clock(plan.runtime_us()),
            plural(plan.shorts_on(), "Short", "Shorts"),
            plural(plan.chapters.len(), "chapter", "chapters"),
        )),
        Row::new().text(format!(
            "{} · generated B-roll {}",
            plural(plan.broll_slots, "B-roll slot", "B-roll slots"),
            money(&plan.cost)
        )),
    ]
}

/// What each key does for the plan as it stands, in words.
fn keys_row(plan: &PlanCard) -> Row {
    match plan.phase {
        PlanPhase::NeedsYou => Row::new().put(
            "d draft at 480p · a approve and render · x reject · t switch the selected row",
            Role::Primary,
            false,
        ),
        PlanPhase::Approved => Row::new().put(
            "Approved. d renders a 480p draft · a renders the final · n exports the timeline",
            Role::Primary,
            false,
        ),
        PlanPhase::Rejected => Row::new().put(
            "Rejected. Nothing was cut. Ask Studio for a new plan.",
            Role::Warning,
            false,
        ),
    }
}

fn audit_row(plan: &PlanCard) -> Row {
    if plan.audit_blocked {
        let why = plan.violations.join("; ");
        Row::new().put(
            format!("Hard-no check blocked: {why}. Change the plan first."),
            Role::Error,
            true,
        )
    } else {
        Row::new().put("Hard-no check passed", Role::Success, false)
    }
}

fn plan_rows(plan: &PlanCard, selected: usize) -> Vec<Row> {
    let [takes, broll] = summary_rows(plan);
    let mut rows = vec![
        phase_row(plan),
        takes,
        broll,
        audit_row(plan),
        keys_row(plan),
        Row::new(),
    ];
    let marked = plan.rows();
    for (index, row) in marked.iter().enumerate() {
        let on = index == selected;
        rows.push(match *row {
            PlanRow::Cut(i) => cut_row(plan, i, on),
            PlanRow::Short(i) => short_row(plan, i, on),
        });
    }
    let chapters: Vec<String> = plan
        .chapters
        .iter()
        .map(|(at, label)| format!("{} {label}", clock(*at)))
        .collect();
    if !chapters.is_empty() {
        rows.push(Row::new());
        rows.push(Row::new().dim("Chapters  ").text(chapters.join(" · ")));
    }
    rows.push(Row::new().dim("Nothing posts without you. Enter never approves."));
    rows
}

fn cut_row(plan: &PlanCard, i: usize, on: bool) -> Row {
    let cut = &plan.cuts[i];
    let (word, role) = if cut.kept {
        ("keep", Role::Success)
    } else {
        ("drop", Role::Warning)
    };
    Row::new()
        .put(marker(on), Role::Primary, true)
        .put(format!("{word:<5}"), role, true)
        .text(format!(
            "{}  {}–{}  ",
            cut.segment_id,
            clock(cut.in_us),
            clock(cut.out_us)
        ))
        .dim(cut.reason.replace('_', " "))
        .selected(on)
}

fn short_row(plan: &PlanCard, i: usize, on: bool) -> Row {
    let short = &plan.shorts[i];
    let (word, role) = if short.enabled {
        ("on", Role::Success)
    } else {
        ("off", Role::Warning)
    };
    Row::new()
        .put(marker(on), Role::Primary, true)
        .put(format!("{word:<5}"), role, true)
        .text(format!(
            "Short {}  {}–{}  {}  ",
            short.short_id,
            clock(short.start_us),
            clock(short.end_us),
            short.aspect
        ))
        .dim(format!("{} · {}", short.hook, short.platforms.join(", ")))
        .selected(on)
}

pub(super) fn draw_plan_pane(
    buffer: &mut CellBuffer,
    app: &App,
    area: (usize, usize, usize, usize),
) {
    let (_, _, _, h) = area;
    if h < 3 {
        return;
    }
    panel(buffer, app, area);
    let view = &app.work.creator.plan;
    let rows = match view.current() {
        Some(plan) => plan_rows(plan, view.row_selected),
        None => empty_rows(
            app,
            "No edit plan yet. Ask Studio in chat to plan a video, then press r.",
        ),
    };
    draw_rows(buffer, area, &rows);
}

fn empty_rows(app: &App, message: &str) -> Vec<Row> {
    let view = &app.work.creator.plan;
    let mut rows = Vec::new();
    for error in &view.errors {
        rows.push(Row::new().put(format!("Could not read {error}"), Role::Error, true));
    }
    let text = if view.loaded {
        message
    } else {
        "Reading your plans…"
    };
    rows.push(Row::new().dim(text));
    rows
}

fn check_rows(qc: &QcCard, selected: usize) -> Vec<Row> {
    let verdict = if qc.ready {
        Row::new().put("[READY FOR DELIVERY]", Role::Success, true)
    } else {
        Row::new().put(
            format!(
                "[NOT READY] {} blocking · {} warnings · {} dismissed",
                qc.blocking(),
                qc.warnings(),
                qc.dismissed()
            ),
            Role::Warning,
            true,
        )
    };
    let mut rows = vec![
        Row::new()
            .put("Delivery check ", Role::Text, true)
            .dim(qc.path.clone()),
        verdict,
    ];
    for check in &qc.checks {
        let (tag, role) = match check.state {
            CheckState::Pass => ("pass", Role::Success),
            CheckState::Fail => ("FAIL", Role::Error),
            CheckState::Unchecked => ("--  ", Role::Tertiary),
        };
        rows.push(
            Row::new()
                .put(format!("[{tag}] "), role, true)
                .text(format!("{:<10}{:<18}", check.label, check.value))
                .dim(check.limit),
        );
    }
    rows.push(synthetic_row(qc.synthetic));
    rows.push(Row::new());
    rows.extend(finding_rows(qc, selected));
    rows
}

fn synthetic_row(synthetic: Option<bool>) -> Row {
    match synthetic {
        Some(true) => Row::new().put(
            "Synthetic media: yes. Disclose it when you post.",
            Role::Warning,
            true,
        ),
        Some(false) => Row::new().dim("Synthetic media: none in this render"),
        None => Row::new().dim("Synthetic media: not reported by the render"),
    }
}

fn finding_rows(qc: &QcCard, selected: usize) -> Vec<Row> {
    if qc.findings.is_empty() {
        return vec![Row::new().put("Nothing to look at.", Role::Success, false)];
    }
    qc.findings
        .iter()
        .enumerate()
        .map(|(i, f)| {
            let on = i == selected;
            let role = if f.dismissed() {
                Role::Tertiary
            } else if f.severity == "block" {
                Role::Error
            } else {
                Role::Warning
            };
            Row::new()
                .put(marker(on), Role::Primary, true)
                .put(
                    format!(
                        "{:<6}",
                        if f.severity == "block" {
                            "block"
                        } else {
                            "warn"
                        }
                    ),
                    role,
                    true,
                )
                .text(format!("{} at {}  ", f.label, f.at))
                .dim(format!(
                    "{} · {} frames",
                    f.resolution.replace('_', " "),
                    f.frames
                ))
                .selected(on)
        })
        .collect()
}

pub(super) fn draw_check_pane(
    buffer: &mut CellBuffer,
    app: &App,
    area: (usize, usize, usize, usize),
) {
    let (_, _, _, h) = area;
    if h < 3 {
        return;
    }
    panel(buffer, app, area);
    let view = &app.work.creator.plan;
    let rows = match &view.qc {
        Some(qc) => check_rows(qc, view.finding_selected),
        None => empty_rows(
            app,
            "No delivery check yet. It runs by itself when a render you approved finishes, or press v.",
        ),
    };
    draw_rows(buffer, area, &rows);
}
