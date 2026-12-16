use crate::app::App;
use crate::cell::{CellBuffer, Line, Style, draw_line, push_span};
use crate::theme::Role;
use crate::ui::approval::record_lines;
use crate::ui::coding::diff_lines;
use crate::ui::components::{PanelStyle, centered_x, draw_panel, fit_line};
use crate::ui::run_detail::{receipt_record_lines, run_record_lines};
use crate::ui::text::{chips_line, push_wrapped};
use crate::work::receipts::receipts_in;
use crate::work::state::RuleEdit;

pub(super) fn record(
    buffer: &mut CellBuffer,
    app: &App,
    width: usize,
    height: usize,
    approval_id: &str,
    scroll: usize,
) {
    let box_w = width.saturating_sub(4).clamp(20, 88);
    let lines = record_lines(app, approval_id, box_w.saturating_sub(4));
    draw_scroll_panel(
        buffer,
        app,
        width,
        height,
        box_w,
        &format!("Record · approval {approval_id}"),
        &lines,
        scroll,
        &[("j/k", "scroll"), ("esc", "close")],
    );
}

pub(super) fn run_record(
    buffer: &mut CellBuffer,
    app: &App,
    width: usize,
    height: usize,
    run_id: &str,
    scroll: usize,
) {
    let box_w = width.saturating_sub(4).clamp(20, 92);
    let inner_w = box_w.saturating_sub(4);
    let lines = match app.work.details.get(run_id) {
        Some(detail) => run_record_lines(detail, inner_w),
        None => vec![plain_line("run detail is not loaded for this run")],
    };
    draw_scroll_panel(
        buffer,
        app,
        width,
        height,
        box_w,
        &format!("Full record · run {run_id}"),
        &lines,
        scroll,
        &[("j/k", "scroll"), ("esc", "close")],
    );
}

pub(super) fn receipt(
    buffer: &mut CellBuffer,
    app: &App,
    width: usize,
    height: usize,
    run_id: &str,
    receipt_id: &str,
    scroll: usize,
) {
    let box_w = width.saturating_sub(4).clamp(20, 88);
    let inner_w = box_w.saturating_sub(4);
    let receipt = app.work.details.get(run_id).and_then(|detail| {
        receipts_in(detail)
            .into_iter()
            .find(|receipt| receipt.receipt_id == receipt_id)
    });
    let lines = match receipt {
        Some(receipt) => receipt_record_lines(&receipt, inner_w),
        None => vec![plain_line("this receipt is not in the loaded run detail")],
    };
    draw_scroll_panel(
        buffer,
        app,
        width,
        height,
        box_w,
        &format!("Receipt {receipt_id} · run {run_id}"),
        &lines,
        scroll,
        &[("j/k", "scroll"), ("esc", "close")],
    );
}

pub(super) fn full_diff(
    buffer: &mut CellBuffer,
    app: &App,
    width: usize,
    height: usize,
    run_id: &str,
    scroll: usize,
) {
    let box_w = width.saturating_sub(4).clamp(20, 92);
    let inner_w = box_w.saturating_sub(4);
    let (lines, suffix) = match app.diff_view(run_id) {
        Some(diff) => {
            let suffix = if diff.artifact_available {
                "S1.11 artifact"
            } else {
                "record-derived"
            };
            (diff_lines(app, &diff, inner_w), suffix)
        }
        None => (
            vec![plain_line("run detail is not loaded for this run")],
            "record-derived",
        ),
    };
    draw_scroll_panel(
        buffer,
        app,
        width,
        height,
        box_w,
        &format!("Full diff · run {run_id} · {suffix}"),
        &lines,
        scroll,
        &[("j/k", "scroll"), ("esc", "close")],
    );
}

pub(super) fn rule_edit(
    buffer: &mut CellBuffer,
    app: &App,
    width: usize,
    height: usize,
    edit: &RuleEdit,
) {
    let box_w = width.saturating_sub(4).clamp(20, 78);
    let inner_w = box_w.saturating_sub(4);
    let mut lines = Vec::new();
    push_wrapped(
        &mut lines,
        &format!(
            "rule {} · action class {} (fixed; PATCH scope, expiry and max uses)",
            edit.rule_id, edit.action_class
        ),
        Style::new().fg(Role::Secondary),
        inner_w,
    );
    lines.push(field("scope kind", &edit.scope_kind, edit.field == 0));
    lines.push(field("scope value", &edit.scope_value, edit.field == 1));
    lines.push(field("expires at", &edit.expires_at, edit.field == 2));
    lines.push(field("max uses", &edit.max_uses, edit.field == 3));
    if let Some(error) = &edit.error {
        push_wrapped(
            &mut lines,
            &format!("error: {error}"),
            Style::new().fg(Role::Error),
            inner_w,
        );
    }
    let hints = [
        ("tab", "next field"),
        ("←/→", "scope kind"),
        ("enter", "save"),
        ("esc", "cancel"),
    ];
    lines.push(chips_line(inner_w, &hints, &[false; 4]));
    draw_scroll_panel(
        buffer,
        app,
        width,
        height,
        box_w,
        &format!("Edit standing rule · {}", edit.rule_id),
        &lines,
        0,
        &[],
    );
}

fn field(label: &str, value: &str, focused: bool) -> Line {
    let mut line = Line::new();
    push_span(
        &mut line,
        format!("{label}: "),
        Style::new()
            .fg(if focused {
                Role::Focus
            } else {
                Role::Secondary
            })
            .bold(),
    );
    push_span(
        &mut line,
        format!("[ {value} ]"),
        Style::new().fg(if focused { Role::Text } else { Role::Secondary }),
    );
    if focused {
        push_span(&mut line, "\u{258c}", Style::new().fg(Role::Focus).bold());
    }
    line
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_scroll_panel(
    buffer: &mut CellBuffer,
    app: &App,
    width: usize,
    height: usize,
    box_w: usize,
    title: &str,
    lines: &[Line],
    scroll: usize,
    hints: &[(&str, &str)],
) {
    let hints_h = usize::from(!hints.is_empty());
    let box_h = height.saturating_sub(4).clamp(6, 28);
    let x = centered_x(width, box_w);
    let y = centered_x(height, box_h);
    draw_panel(
        buffer,
        x,
        y,
        box_w,
        box_h,
        PanelStyle::new(Role::Panel, Role::Focus, app.unicode, true),
    );
    let inner_w = box_w.saturating_sub(4);
    let mut header = Line::new();
    push_span(&mut header, title, Style::new().fg(Role::Text).bold());
    draw_line(buffer, x + 2, y + 1, &fit_line(&header, inner_w), inner_w);
    let inner_h = box_h.saturating_sub(3 + hints_h);
    let max_start = lines.len().saturating_sub(inner_h);
    let start = scroll.min(max_start);
    for (index, line) in lines.iter().skip(start).take(inner_h).enumerate() {
        draw_line(
            buffer,
            x + 2,
            y + 2 + index,
            &fit_line(line, inner_w),
            inner_w,
        );
    }
    if !hints.is_empty() {
        let line = chips_line(inner_w, hints, &vec![false; hints.len()]);
        draw_line(
            buffer,
            x + 2,
            y + box_h - 2,
            &fit_line(&line, inner_w),
            inner_w,
        );
    }
}

fn plain_line(text: &str) -> Line {
    let mut line = Line::new();
    push_span(
        &mut line,
        text.to_string(),
        Style::new().fg(Role::Secondary),
    );
    line
}
