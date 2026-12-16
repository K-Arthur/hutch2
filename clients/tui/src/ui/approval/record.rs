use crate::app::App;
use crate::cell::{Line, Style, push_span, wrap_text};
use crate::theme::Role;
use crate::work::inbox::ApprovalCard;
use crate::work::receipts::ReceiptView;
use crate::work::time::now_secs;

pub fn record_lines(app: &App, approval_id: &str, width: usize) -> Vec<Line> {
    let Some(card) = app.card_by_id(approval_id) else {
        return vec![plain(
            &format!("approval {approval_id} is not in the channel snapshot"),
            width,
        )];
    };
    let mut lines = Vec::new();
    heading(
        &mut lines,
        &format!("Full record · approval {}", card.approval.id),
        width,
    );
    identity_lines(&mut lines, &card, width);
    cost_source_lines(&mut lines, &card, width);
    policy_section(&mut lines, &card, width);
    batching_section(&mut lines, app, &card, width);
    if let Some(refusal) = card.refusal_text() {
        kv(&mut lines, "refusal", &refusal, width);
    }
    outcome_section(&mut lines, &card, width);
    receipts_section(
        &mut lines,
        "execution receipts",
        &card.evidence.executions,
        width,
    );
    receipts_section(&mut lines, "denial receipts", &card.evidence.denials, width);
    lines
}

fn identity_lines(lines: &mut Vec<Line>, card: &ApprovalCard, width: usize) {
    let approval = &card.approval;
    kv(lines, "run", &approval.run_id, width);
    kv(
        lines,
        "state",
        &format!(
            "{} (raw {})",
            approval.state_word(now_secs()),
            approval.state
        ),
        width,
    );
    kv(
        lines,
        "action",
        &format!(
            "class {} · tool {}",
            approval.action.class, approval.action.tool
        ),
        width,
    );
    kv(
        lines,
        "target",
        &format!("{} {}", approval.target.kind, approval.target.value),
        width,
    );
    kv(
        lines,
        "command",
        approval.command.as_deref().unwrap_or("null"),
        width,
    );
    let suffix = if approval.summary_truncated {
        " (truncated in source)"
    } else {
        ""
    };
    kv(
        lines,
        "summary",
        &format!("{}{suffix}", approval.summary),
        width,
    );
}

fn cost_source_lines(lines: &mut Vec<Line>, card: &ApprovalCard, width: usize) {
    let approval = &card.approval;
    kv(
        lines,
        "cost so far",
        &format!(
            "{} (known={} basis={})",
            approval.cost_text(),
            approval.cost_so_far.known,
            approval.cost_so_far.basis.as_deref().unwrap_or("unknown")
        ),
        width,
    );
    kv(
        lines,
        "source",
        &format!(
            "backend {} · source_approval_id {} · correlated_tool_call_id {} · correlation {}",
            approval.source.backend,
            approval.source.source_approval_id,
            approval
                .source
                .correlated_tool_call_id
                .as_deref()
                .unwrap_or("null"),
            approval.source.correlation
        ),
        width,
    );
    let options: Vec<String> = approval
        .options
        .iter()
        .map(|option| format!("{} ({})", option.decision, option.label))
        .collect();
    kv(lines, "options", &options.join(" · "), width);
    kv(
        lines,
        "timing",
        &format!(
            "requested {} · expires {} · decided_at {} · decision {} · standing_rule_id {}",
            approval.requested_at,
            approval.expires_at,
            approval.decided_at.as_deref().unwrap_or("null"),
            approval.decision.as_deref().unwrap_or("null"),
            approval.standing_rule_id.as_deref().unwrap_or("null")
        ),
        width,
    );
    kv(
        lines,
        "policy fields",
        &format!(
            "policy_reason {} · decision_id {}",
            approval.policy_reason.as_deref().unwrap_or("null"),
            approval.decision_id.as_deref().unwrap_or("null")
        ),
        width,
    );
}

fn policy_section(lines: &mut Vec<Line>, card: &ApprovalCard, width: usize) {
    heading(lines, "policy record", width);
    match &card.policy {
        Some(policy) => {
            kv(
                lines,
                "decision",
                &format!("{} ({})", policy.decision, policy.reason_code),
                width,
            );
            kv(lines, "explanation", &policy.explanation, width);
            kv(lines, "matched rule", &policy.matched_rule, width);
            kv(lines, "decision id", &policy.decision_id, width);
        }
        None => kv(
            lines,
            "policy",
            "no policy.decision record in the fetched run detail",
            width,
        ),
    }
    if let Some(trace) = &card.policy_trace {
        kv(lines, "policy trace", &trace.label(), width);
    }
    kv(lines, "why", &card.why(), width);
}

fn batching_section(lines: &mut Vec<Line>, app: &App, card: &ApprovalCard, width: usize) {
    kv(
        lines,
        "batching",
        &format!(
            "{} (low_risk={} batched={} setting={}) — {}",
            if card.batching.batched {
                "batched"
            } else {
                "interrupts"
            },
            card.batching.low_risk,
            card.batching.batched,
            app.work.batch_setting,
            card.batching.reason
        ),
        width,
    );
    let regret = app.regret();
    let text = if regret.available {
        format!(
            "{} · source: approval.decided + standing rules revoked; never prompt count",
            regret.label
        )
    } else {
        format!(
            "unavailable: {}",
            regret.reason.as_deref().unwrap_or("standing rules unread")
        )
    };
    kv(lines, "regret (30d)", &text, width);
}

fn outcome_section(lines: &mut Vec<Line>, card: &ApprovalCard, width: usize) {
    heading(lines, "outcome from the store", width);
    kv(lines, "outcome", &card.outcome_text(now_secs()), width);
    if let Some(trace) = &card.evidence.decided {
        kv(lines, "decision trace", &trace.label(), width);
    }
    if let Some(by) = &card.evidence.decided_by {
        kv(lines, "decided by", by, width);
    }
    if let Some(rule) = &card.evidence.standing_rule_id {
        kv(lines, "standing rule", rule, width);
    }
    if let Some(trace) = &card.evidence.terminal {
        kv(lines, "terminal trace", &trace.label(), width);
    }
    if let Some(reason) = &card.evidence.terminal_reason {
        kv(lines, "terminal reason", reason, width);
    }
    kv(lines, "traces", &card.decision_trace_label(), width);
}

fn receipts_section(lines: &mut Vec<Line>, title: &str, receipts: &[ReceiptView], width: usize) {
    if receipts.is_empty() {
        return;
    }
    heading(lines, title, width);
    for receipt in receipts {
        let text = format!(
            "{} · kind {} · outcome {} · source {} · approval {} · tool_call {} · command {} · target {} · output {} · recorded {} · {}",
            receipt.receipt_id,
            receipt.kind,
            receipt.outcome,
            receipt.source_form,
            receipt.approval_id.as_deref().unwrap_or("null"),
            receipt.tool_call_id,
            receipt.command.as_deref().unwrap_or("null"),
            receipt.target.as_deref().unwrap_or("null"),
            receipt.output.as_deref().unwrap_or("null"),
            receipt.recorded_at,
            receipt.trace.label()
        );
        kv(lines, "receipt", &text, width);
    }
}

fn heading(lines: &mut Vec<Line>, text: &str, width: usize) {
    let mut line = Line::new();
    push_span(
        &mut line,
        text.to_string(),
        Style::new().fg(Role::Text).bold(),
    );
    lines.extend(wrap_text(
        &render_text(&line),
        width,
        Style::new().fg(Role::Text).bold(),
    ));
}

fn kv(lines: &mut Vec<Line>, key: &str, value: &str, width: usize) {
    let mut line = Line::new();
    push_span(
        &mut line,
        format!("{key}: "),
        Style::new().fg(Role::Secondary).bold(),
    );
    push_span(&mut line, value.to_string(), Style::new().fg(Role::Text));
    lines.extend(wrap_text(
        &render_text(&line),
        width,
        Style::new().fg(Role::Text),
    ));
}

fn plain(text: &str, width: usize) -> Line {
    wrap_text(text, width, Style::new().fg(Role::Secondary))
        .into_iter()
        .next()
        .unwrap_or_default()
}

fn render_text(line: &Line) -> String {
    line.iter().map(|span| span.text.as_str()).collect()
}
