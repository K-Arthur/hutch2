use crate::app::App;
use crate::cell::{Line, Style, line_width, push_span};
use crate::glyphs::{action_for, daemon_glyph};
use crate::theme::Role;
use crate::ui::approval::state_glyph;
use crate::ui::text::{chips_line, push_wrapped};
use crate::work::inbox::ApprovalCard;
use crate::work::time::now_secs;

pub fn batch_lines(app: &App, ids: &[String], width: usize) -> Vec<Line> {
    let mut lines = Vec::new();
    let now = now_secs();
    batch_header(&mut lines, app, ids.len(), width);
    let selected = app.work.batch_selected.min(ids.len().saturating_sub(1));
    for (index, id) in ids.iter().enumerate() {
        if let Some(card) = app.card_by_id(id) {
            lines.push(batch_item_line(app, &card, index == selected, now, width));
        }
    }
    if let Some(card) = ids.get(selected).and_then(|id| app.card_by_id(id)) {
        selected_detail(&mut lines, &card, now, width);
        batch_hints(&mut lines, app, ids, selected, now, width);
    }
    batch_regret(&mut lines, app, width);
    lines
}

fn batch_header(lines: &mut Vec<Line>, app: &App, count: usize, width: usize) {
    let glyph = daemon_glyph("waiting_approval", app.unicode);
    let mut header = Line::new();
    push_span(
        &mut header,
        format!("{glyph} BATCHED FOR YOUR BRIEF"),
        Style::new().fg(Role::Warning).bold(),
    );
    push_span(
        &mut header,
        format!("  {count} low-risk items · full card one key away"),
        Style::new().fg(Role::Secondary),
    );
    lines.extend(crate::cell::wrap_spans(&header, width));
}

fn selected_detail(lines: &mut Vec<Line>, card: &ApprovalCard, now: i64, width: usize) {
    let detail = format!(
        "{} · {} · {} · {} · {}",
        card.approval.action_title(),
        card.approval.action.class,
        card.approval.cost_text(),
        card.approval.expiry_date(),
        card.outcome_short(now)
    );
    push_wrapped(
        lines,
        &format!("selected: {detail}"),
        Style::new().fg(Role::Secondary),
        width,
    );
    push_wrapped(
        lines,
        &format!("Why: {}", card.why()),
        Style::new().fg(Role::Tertiary),
        width,
    );
}

fn batch_hints(
    lines: &mut Vec<Line>,
    app: &App,
    ids: &[String],
    selected: usize,
    now: i64,
    width: usize,
) {
    let mut hints: Vec<(&str, &str)> = vec![("A", "approve all"), ("tab", "next item")];
    if let Some(card) = ids.get(selected).and_then(|id| app.card_by_id(id))
        && card.approval.is_decidable(now)
    {
        hints.push(("a", "approve once"));
        if card.approval.approve_class_offered() {
            hints.push(("c", "approve class"));
        }
        hints.push(("d", "deny"));
    }
    hints.extend([("v", "view each"), ("r", "receipts"), ("esc", "leave")]);
    let mut flags = vec![false; hints.len()];
    if let Some(last) = flags.last_mut() {
        *last = true;
    }
    lines.push(chips_line(width, &hints, &flags));
}

fn batch_regret(lines: &mut Vec<Line>, app: &App, width: usize) {
    let regret = app.regret();
    let text = if regret.available {
        format!(
            "Regret (30d): {} · approvals later undone, never prompt count",
            regret.label
        )
    } else {
        format!(
            "Regret unavailable: {}",
            regret.reason.as_deref().unwrap_or("standing rules unread")
        )
    };
    push_wrapped(lines, &text, Style::new().fg(Role::Tertiary), width);
}

fn batch_item_line(app: &App, card: &ApprovalCard, selected: bool, now: i64, width: usize) -> Line {
    let mut line = Line::new();
    let marker = if selected { "> " } else { "  " };
    push_span(&mut line, marker, Style::new().fg(Role::Primary).bold());
    let glyph = state_glyph(app, card, now);
    let role = if card.approval.state == "pending" {
        Role::Warning
    } else {
        Role::Secondary
    };
    push_span(&mut line, format!("{glyph} "), Style::new().fg(role));
    let action = action_for(&card.approval.action.tool);
    let icon = if app.unicode {
        action.unicode.to_string()
    } else {
        action.ascii.to_string()
    };
    push_span(
        &mut line,
        format!("{icon} "),
        Style::new().fg(Role::Secondary),
    );
    push_span(
        &mut line,
        format!(
            "{} · {}",
            card.approval.action.tool,
            card.approval.action_title()
        ),
        Style::new().fg(if selected {
            Role::Text
        } else {
            Role::Secondary
        }),
    );
    let outcome = card.outcome_short(now);
    let left = line_width(&line);
    let right = outcome.chars().count();
    if left + 2 + right <= width {
        push_span(
            &mut line,
            " ".repeat(width - left - right),
            Style::default(),
        );
        push_span(&mut line, outcome, Style::new().fg(role));
    }
    crate::ui::components::fit_line(&line, width)
}
