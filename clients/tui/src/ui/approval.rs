use crate::app::App;
use crate::cell::{Line, Style, push_span, wrap_spans};
use crate::glyphs::{daemon_glyph, run_glyph};
use crate::theme::Role;
use crate::ui::text::{chips_line, push_wrapped};
use crate::work::approval::ApprovalView;
use crate::work::inbox::ApprovalCard;
use crate::work::run::short_id;
use crate::work::time::{now_secs, short_time};

mod batch;
pub mod computer;
mod record;

pub use batch::batch_lines;
pub use computer::computer_lines;
pub use record::record_lines;

pub fn approval_lines(app: &App, approval_id: &str, width: usize) -> (Vec<Line>, Role) {
    let Some(card) = app.card_by_id(approval_id) else {
        let mut lines = Vec::new();
        push_wrapped(
            &mut lines,
            &format!("approval {approval_id} is not in the channel snapshot"),
            Style::new().fg(Role::Secondary),
            width,
        );
        return (lines, Role::Tertiary);
    };
    let now = now_secs();
    let border = border_role(&card);
    if card.approval.is_computer() {
        return (computer_lines(app, &card, width, now), border);
    }
    let pulse = card.approval.state == "pending" && app.approval_pulse(&card.approval.id);
    let mut lines = Vec::new();
    approval_header(&mut lines, app, &card, width, now, pulse);
    if card.refusal.is_some() || card.barred().is_some() {
        barred_body(&mut lines, &card, width, now);
    } else {
        body_lines(&mut lines, app, &card, width, now);
    }
    (lines, border)
}

pub(super) fn border_role(card: &ApprovalCard) -> Role {
    if card.approval.state == "pending" {
        Role::Warning
    } else if card.approval.state == "approved" && card.evidence.executions.len() == 1 {
        Role::Success
    } else if matches!(card.approval.state.as_str(), "denied" | "expired") {
        Role::Error
    } else {
        Role::Tertiary
    }
}

pub(super) fn state_header(card: &ApprovalCard, now: i64) -> String {
    let approval = &card.approval;
    if approval.state == "pending" && crate::work::is_expired(&approval.expires_at, now) {
        return "EXPIRED".to_string();
    }
    match approval.state.as_str() {
        "pending" => "WAITING ON YOU".to_string(),
        "approved" if card.evidence.executions.len() == 1 => "EXECUTED ONCE".to_string(),
        "approved" => "APPROVED".to_string(),
        "denied" => "DENIED".to_string(),
        "expired" => "EXPIRED".to_string(),
        "withdrawn" => "WITHDRAWN".to_string(),
        other => other.to_ascii_uppercase(),
    }
}

pub(super) fn state_glyph(app: &App, card: &ApprovalCard, now: i64) -> char {
    let approval = &card.approval;
    if approval.state == "pending" && crate::work::is_expired(&approval.expires_at, now) {
        return run_glyph("failed", app.unicode);
    }
    match approval.state.as_str() {
        "pending" => daemon_glyph("parked", app.unicode),
        "approved" => run_glyph("completed", app.unicode),
        "denied" | "expired" => run_glyph("failed", app.unicode),
        "withdrawn" => run_glyph("cancelled", app.unicode),
        _ => daemon_glyph("idle", app.unicode),
    }
}

pub(super) fn approval_header(
    lines: &mut Vec<Line>,
    app: &App,
    card: &ApprovalCard,
    width: usize,
    now: i64,
    pulse: bool,
) {
    let approval = &card.approval;
    let role = match approval.state.as_str() {
        "pending" => Role::Warning,
        "approved" => Role::Success,
        "denied" => Role::Error,
        _ => Role::Secondary,
    };
    let mut header = Line::new();
    if card.refusal.is_some() || card.barred().is_some() {
        push_span(
            &mut header,
            "✕ APPROVE CLASS REFUSED".to_string(),
            Style::new().fg(Role::Warning).bold(),
        );
    } else {
        let glyph = state_glyph(app, card, now);
        let pending = card.approval.state == "pending";
        let style = if pending && !pulse {
            Style::new().fg(role)
        } else {
            Style::new().fg(role).bold()
        };
        push_span(
            &mut header,
            format!("{glyph} {}", state_header(card, now)),
            style,
        );
    }
    push_span(
        &mut header,
        format!(
            "  approval {} · {}",
            short_id(&approval.id),
            header_tail(approval, now)
        ),
        Style::new().fg(Role::Secondary),
    );
    lines.extend(wrap_spans(&header, width));
}

pub(super) fn header_tail(approval: &ApprovalView, now: i64) -> String {
    if approval.state == "pending" && !crate::work::is_expired(&approval.expires_at, now) {
        return approval.expiry_text(now);
    }
    if let Some(decided) = &approval.decided_at {
        return format!("decided {}", short_time(decided));
    }
    format!("expires {}", approval.expiry_date())
}

fn barred_body(lines: &mut Vec<Line>, card: &ApprovalCard, width: usize, now: i64) {
    push_wrapped(
        lines,
        &card.approval.action_title(),
        Style::new().fg(Role::Text).bold(),
        width,
    );
    if let Some(refusal) = card.refusal_text() {
        push_wrapped(lines, &refusal, Style::new().fg(Role::Warning), width);
    }
    push_wrapped(
        lines,
        &format!(
            "barred class · {} · scope {} {} · expiry {}",
            card.approval.action.class,
            card.approval.target.kind,
            card.approval.target.value,
            card.approval.expiry_date()
        ),
        Style::new().fg(Role::Secondary),
        width,
    );
    push_wrapped(
        lines,
        &format!("Why: {}", card.why()),
        Style::new().fg(Role::Secondary),
        width,
    );
    cost_and_trace(lines, card, width);
    outcome_line(lines, card, width, now);
    let hints = [
        ("a", "approve once"),
        ("d", "deny"),
        ("v", "view record"),
        ("r", "receipts"),
        ("esc", "leave"),
    ];
    lines.push(chips_line(width, &hints, &[false; 5]));
}

fn body_lines(lines: &mut Vec<Line>, app: &App, card: &ApprovalCard, width: usize, now: i64) {
    let approval = &card.approval;
    push_wrapped(
        lines,
        &approval.action_title(),
        Style::new().fg(Role::Text).bold(),
        width,
    );
    push_wrapped(
        lines,
        &format!(
            "class {} · scope {} {} · tool {} · expiry {}",
            approval.action.class,
            approval.target.kind,
            approval.target.value,
            approval.action.tool,
            approval.expiry_date()
        ),
        Style::new().fg(Role::Secondary),
        width,
    );
    detail_fields(lines, approval, width);
    push_wrapped(
        lines,
        &format!("Why: {}", card.why()),
        Style::new().fg(Role::Secondary),
        width,
    );
    cost_and_trace(lines, card, width);
    pending_notes(lines, app, card, width, now);
    outcome_line(lines, card, width, now);
    let hints = approval_hints(app, card, now);
    let mut flags = vec![false; hints.len()];
    if let Some(last) = flags.last_mut() {
        *last = approval.is_decidable(now);
    }
    if !hints.is_empty() {
        lines.push(chips_line(width, &hints, &flags));
    }
}

fn pending_notes(lines: &mut Vec<Line>, app: &App, card: &ApprovalCard, width: usize, now: i64) {
    let approval = &card.approval;
    if approval.state != "pending" || crate::work::is_expired(&approval.expires_at, now) {
        return;
    }
    push_wrapped(
        lines,
        &format!("Recommendation: {}", recommendation(card)),
        Style::new().fg(Role::Success),
        width,
    );
    if let Some(decision) = app.work.inflight.get(&approval.id) {
        push_wrapped(
            lines,
            &format!("deciding: {decision} is in flight; the outcome comes from the store"),
            Style::new().fg(Role::Warning),
            width,
        );
    }
}

fn detail_fields(lines: &mut Vec<Line>, approval: &ApprovalView, width: usize) {
    if let Some(command) = &approval.command
        && !command.trim().is_empty()
    {
        push_wrapped(
            lines,
            &format!("command: {command}"),
            Style::new().fg(Role::Secondary),
            width,
        );
    }
    if approval.summary.is_empty() {
        return;
    }
    if !approval.summary_truncated
        && (approval.summary == approval.target.value
            || approval.summary == approval.command.clone().unwrap_or_default())
    {
        return;
    }
    let suffix = if approval.summary_truncated {
        " (summary truncated in source)"
    } else {
        ""
    };
    push_wrapped(
        lines,
        &format!("record: {}{suffix}", approval.summary),
        Style::new().fg(Role::Secondary),
        width,
    );
}

fn approval_hints(app: &App, card: &ApprovalCard, now: i64) -> Vec<(&'static str, &'static str)> {
    let approval = &card.approval;
    let mut hints: Vec<(&'static str, &'static str)> = Vec::new();
    if approval.is_decidable(now) {
        hints.push(("a", "approve once"));
        if approval.approve_class_offered() && !app.work.inflight.contains_key(&approval.id) {
            hints.push(("c", "approve class"));
        }
        hints.push(("d", "deny"));
    }
    hints.push(("v", "view record"));
    hints.push(("r", "receipts"));
    hints.push(("esc", "leave"));
    hints
}

pub(super) fn cost_and_trace(lines: &mut Vec<Line>, card: &ApprovalCard, width: usize) {
    let approval = &card.approval;
    let mut line = Line::new();
    push_span(
        &mut line,
        format!(
            "Cost so far {} · requested {} · expiry {}",
            approval.cost_text(),
            approval.requested_short(),
            approval.expiry_date()
        ),
        Style::new().fg(Role::Secondary),
    );
    lines.extend(wrap_spans(&line, width));
    if let Some(trace) = &card.policy_trace {
        let mut policy_line = Line::new();
        push_span(
            &mut policy_line,
            format!("policy record: {}", trace.label()),
            Style::new().fg(Role::Tertiary),
        );
        lines.extend(wrap_spans(&policy_line, width));
    }
    if let Some(trace) = &card.evidence.requested {
        let mut request = Line::new();
        push_span(
            &mut request,
            format!("request record: {}", trace.label()),
            Style::new().fg(Role::Tertiary),
        );
        lines.extend(wrap_spans(&request, width));
    }
}

pub(super) fn outcome_line(lines: &mut Vec<Line>, card: &ApprovalCard, width: usize, now: i64) {
    let approval = &card.approval;
    if approval.state == "pending" && !crate::work::is_expired(&approval.expires_at, now) {
        return;
    }
    let role = match approval.state.as_str() {
        "approved" if card.evidence.executions.len() == 1 => Role::Success,
        "denied" | "expired" => Role::Error,
        "approved" => Role::Warning,
        _ => Role::Secondary,
    };
    push_wrapped(
        lines,
        &format!("Outcome: {}", card.outcome_text(now)),
        Style::new().fg(role),
        width,
    );
}

fn recommendation(card: &ApprovalCard) -> String {
    let Some(policy) = &card.policy else {
        return "none — the store records no policy decision for this approval.".to_string();
    };
    let approval = &card.approval;
    let class = &approval.action.class;
    let code = policy.reason_code.as_str();
    if matches!(
        code,
        "park_cost_unknown" | "park_policy_unavailable" | "park_intent_mismatch"
    ) {
        return format!(
            "Hutch recommends deny (fail closed): {code}; cost so far is {}.",
            approval.cost_text()
        );
    }
    if matches!(class.as_str(), "pay" | "sign" | "delete") {
        return format!("Hutch recommends approve once: no standing rule may authorise {class}.");
    }
    if class == "send" {
        return "Hutch recommends approve once: no standing rule may authorise a new send."
            .to_string();
    }
    let low_risk = matches!(class.as_str(), "read" | "write" | "network");
    if low_risk
        && approval.approve_class_offered()
        && approval.cost_so_far.known
        && card.batching.low_risk
    {
        return format!(
            "Hutch recommends approve class: low-risk {class}, cost so far {} is known, and a class rule is permitted.",
            approval.cost_text()
        );
    }
    format!(
        "Hutch recommends approve once: a class rule is not recommended for this {class} action (cost {}).",
        approval.cost_text()
    )
}
