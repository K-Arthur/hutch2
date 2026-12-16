use crate::app::App;
use crate::cell::{Line, Style, push_span};
use crate::glyphs::{action_for, run_glyph};
use crate::theme::Role;
use crate::work::receipts::ReceiptView;
use crate::work::run::{RunApprovalRecord, RunDetailView, RunStep};
use crate::work::time::short_time;

pub(super) struct RowSet {
    pub lines: Vec<Line>,
    pub starts: Vec<usize>,
}

pub(super) fn step_rows(
    app: &App,
    view: &RunDetailView,
    width: usize,
    selected: usize,
    focused: bool,
) -> RowSet {
    let mut lines = Vec::new();
    let mut starts = Vec::new();
    for record in &view.approvals {
        starts.push(lines.len());
        let index = starts.len() - 1;
        approval_row(app, record, width, focused && index == selected, &mut lines);
    }
    for step in &view.steps {
        starts.push(lines.len());
        let index = starts.len() - 1;
        step_row(app, step, width, focused && index == selected, &mut lines);
    }
    RowSet { lines, starts }
}

fn approval_row(
    app: &App,
    record: &RunApprovalRecord,
    width: usize,
    selected: bool,
    lines: &mut Vec<Line>,
) {
    lines.push(approval_first_line(app, record, width, selected));
    lines.push(approval_second_line(record, width));
}

fn approval_first_line(
    app: &App,
    record: &RunApprovalRecord,
    width: usize,
    selected: bool,
) -> Line {
    let mut first = Line::new();
    marker(&mut first, selected);
    let glyph = match record.state.as_str() {
        "approved" => run_glyph("completed", app.unicode),
        "denied" | "expired" => run_glyph("failed", app.unicode),
        "withdrawn" => run_glyph("cancelled", app.unicode),
        _ => run_glyph("waiting_approval", app.unicode),
    };
    let role = match record.state.as_str() {
        "approved" => Role::Success,
        "denied" | "expired" => Role::Error,
        "pending" => Role::Warning,
        _ => Role::Secondary,
    };
    push_span(
        &mut first,
        format!("{glyph} "),
        Style::new().fg(role).bold(),
    );
    let action = action_for(&record.action_tool);
    let icon = if app.unicode {
        action.unicode.to_string()
    } else {
        action.ascii.to_string()
    };
    push_span(
        &mut first,
        format!("{icon} "),
        Style::new().fg(Role::Secondary),
    );
    let right = approval_state_word(record);
    push_left_right(
        &mut first,
        &format!(
            "{} {} · {} · {}",
            record.action_class, record.action_tool, record.target, right
        ),
        width,
        selected,
        &right,
        role,
    );
    crate::ui::components::fit_line(&first, width)
}

fn approval_second_line(record: &RunApprovalRecord, width: usize) -> Line {
    let mut second = Line::new();
    push_span(&mut second, "  ", Style::new().fg(Role::Tertiary));
    let mut parts = vec![format!("request {}", record.requested_trace.label())];
    if let Some(trace) = &record.decided_trace {
        parts.push(format!("decision {}", trace.label()));
    }
    if let Some(trace) = &record.terminal_trace {
        parts.push(format!("terminal {}", trace.label()));
    }
    if let Some(by) = &record.decided_by {
        parts.push(format!("by {by}"));
    }
    if let Some(decision) = &record.decision {
        parts.push(format!("decision {decision}"));
    }
    if let Some(rule) = &record.standing_rule_id {
        parts.push(format!("rule {rule}"));
    }
    if let Some(reason) = &record.terminal_reason {
        parts.push(format!("reason {reason}"));
    }
    if let Some(reason) = &record.policy_reason {
        parts.push(format!("policy {reason}"));
    }
    push_span(
        &mut second,
        parts.join(" · "),
        Style::new().fg(Role::Tertiary),
    );
    crate::ui::components::fit_line(&second, width)
}

fn approval_state_word(record: &RunApprovalRecord) -> String {
    match record.state.as_str() {
        "pending" => "waiting on you".to_string(),
        "approved" => match record.decision.as_deref() {
            Some("approve_class") => "approved class".to_string(),
            Some("approve_once") => "approved once".to_string(),
            _ => "approved".to_string(),
        },
        "denied" => "denied".to_string(),
        "expired" => "expired".to_string(),
        "withdrawn" => "withdrawn".to_string(),
        other => other.to_string(),
    }
}

fn step_row(app: &App, step: &RunStep, width: usize, selected: bool, lines: &mut Vec<Line>) {
    let mut first = Line::new();
    marker(&mut first, selected);
    let glyph = match step.state.as_str() {
        "done" => run_glyph("completed", app.unicode),
        "failed" | "denied" => run_glyph("failed", app.unicode),
        "parked" => run_glyph("waiting_approval", app.unicode),
        "approved" => run_glyph("completed", app.unicode),
        "proposed" => run_glyph("cancelled", app.unicode),
        _ => run_glyph("running", app.unicode),
    };
    let role = match step.state.as_str() {
        "done" => Role::Success,
        "failed" | "denied" => Role::Error,
        "parked" | "approved" => Role::Warning,
        _ => Role::Primary,
    };
    push_span(
        &mut first,
        format!("{glyph} "),
        Style::new().fg(role).bold(),
    );
    let action = action_for(&step.tool_name);
    let icon = if app.unicode {
        action.unicode.to_string()
    } else {
        action.ascii.to_string()
    };
    push_span(
        &mut first,
        format!("{icon} "),
        Style::new().fg(Role::Secondary),
    );
    let right = step.state_word().to_string();
    push_left_right(
        &mut first,
        &format!("{} · {}", step.tool_name, step.summary),
        width,
        selected,
        &right,
        role,
    );
    lines.push(crate::ui::components::fit_line(&first, width));
    lines.push(step_second_line(step, width));
}

fn step_second_line(step: &RunStep, width: usize) -> Line {
    let mut second = Line::new();
    push_span(&mut second, "  ", Style::new().fg(Role::Tertiary));
    let mut parts = Vec::new();
    if !step.trace_label.is_empty() {
        parts.push(format!("trace {}", step.trace_label));
    }
    parts.push(
        step.approval_word
            .clone()
            .unwrap_or_else(|| "no approval".to_string()),
    );
    if let Some(receipt) = &step.receipt_id {
        parts.push(format!(
            "receipt {receipt} ({})",
            step.receipt_outcome.as_deref().unwrap_or("unknown")
        ));
    }
    push_span(
        &mut second,
        parts.join(" · "),
        Style::new().fg(Role::Tertiary),
    );
    crate::ui::components::fit_line(&second, width)
}

fn marker(line: &mut Line, selected: bool) {
    push_span(
        line,
        if selected { "> " } else { "  " },
        Style::new().fg(Role::Primary).bold(),
    );
}

fn push_left_right(
    line: &mut Line,
    body: &str,
    width: usize,
    selected: bool,
    right: &str,
    right_role: Role,
) {
    let text_style = if selected {
        Style::new().fg(Role::Text).bg(Role::Selection).bold()
    } else {
        Style::new().fg(Role::Text)
    };
    let right_len = right.chars().count();
    let used = line
        .iter()
        .map(|span| span.text.chars().count())
        .sum::<usize>();
    let body_limit = width.saturating_sub(used + right_len + 2);
    if body.chars().count() <= body_limit {
        push_span(line, body.to_string(), text_style);
        let spaces = width.saturating_sub(used + body.chars().count() + right_len);
        push_span(line, " ".repeat(spaces), Style::default());
        push_span(line, right.to_string(), Style::new().fg(right_role));
    } else {
        push_span(line, body.to_string(), text_style);
    }
}

pub(super) fn receipt_rows(
    app: &App,
    view: &RunDetailView,
    width: usize,
    selected: usize,
    focused: bool,
) -> RowSet {
    let mut lines = Vec::new();
    let mut starts = Vec::new();
    for (index, receipt) in view.receipts.iter().enumerate() {
        starts.push(lines.len());
        receipt_row(
            app,
            view,
            receipt,
            width,
            focused && index == selected,
            &mut lines,
        );
    }
    RowSet { lines, starts }
}

fn receipt_row(
    app: &App,
    view: &RunDetailView,
    receipt: &ReceiptView,
    width: usize,
    selected: bool,
    lines: &mut Vec<Line>,
) {
    let step = view
        .steps
        .iter()
        .find(|step| step.tool_call_id == receipt.tool_call_id);
    let tool_name = step.map(|step| step.tool_name.as_str()).unwrap_or("tool");
    let action = action_for(tool_name);
    let icon = if app.unicode {
        action.unicode.to_string()
    } else {
        action.ascii.to_string()
    };
    let mut first = Line::new();
    marker(&mut first, selected);
    push_span(
        &mut first,
        format!("{icon} "),
        Style::new().fg(Role::Secondary),
    );
    let outcome = format!("{} · {}", receipt.kind, receipt.outcome_word());
    let summary = receipt.action_summary();
    push_left_right(
        &mut first,
        &format!("{} · {} · {}", receipt.receipt_id, outcome, summary),
        width,
        selected,
        &short_time(&receipt.recorded_at),
        Role::Tertiary,
    );
    lines.push(crate::ui::components::fit_line(&first, width));
    lines.push(receipt_second_line(receipt, width));
}

fn receipt_second_line(receipt: &ReceiptView, width: usize) -> Line {
    let mut second = Line::new();
    push_span(&mut second, "  ", Style::new().fg(Role::Tertiary));
    let mut parts = vec![format!(
        "approval {}",
        receipt.approval_id.as_deref().unwrap_or("none")
    )];
    parts.push(format!("tool_call {}", receipt.tool_call_id));
    parts.push(format!("source_form {}", receipt.source_form));
    parts.push(format!("trace {}", receipt.trace.label()));
    let output = receipt.output_text();
    if !output.is_empty() {
        parts.push(format!("output {output}"));
    }
    push_span(
        &mut second,
        parts.join(" · "),
        Style::new().fg(Role::Tertiary),
    );
    crate::ui::components::fit_line(&second, width)
}

pub(super) fn state_lines(app: &App, view: &RunDetailView, width: usize) -> Vec<Line> {
    let mut lines = Vec::new();
    for state in &view.states {
        let mut line = Line::new();
        push_span(
            &mut line,
            format!("{} ", if app.unicode { "·" } else { "." }),
            Style::new().fg(Role::Tertiary),
        );
        push_span(
            &mut line,
            format!("{} · {} · {}", state.kind, state.text, state.trace.label()),
            Style::new().fg(Role::Secondary),
        );
        lines.push(crate::ui::components::fit_line(&line, width));
    }
    if view.unmapped_count > 0 {
        let mut line = Line::new();
        push_span(
            &mut line,
            format!(
                "unmapped records: {} (kept in the store, not dropped)",
                view.unmapped_count
            ),
            Style::new().fg(Role::Warning),
        );
        lines.push(crate::ui::components::fit_line(&line, width));
    }
    lines
}
