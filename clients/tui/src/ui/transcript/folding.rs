use serde_json::Value;

use crate::app::App;
use crate::cell::{Line, Style, push_span};
use crate::glyphs::{action_for, run_glyph};
use crate::theme::Role;
use crate::transcript::{Item, ItemKind, ToolState};
use crate::ui::components::fit_line;
use crate::work::time::duration_text;

use super::TranscriptView;

pub(super) enum DisplayItem {
    Single(usize),
    Group { key: usize, members: Vec<usize> },
}

pub(super) fn display_items(items: &[Item], compact: bool, terminal: bool) -> Vec<DisplayItem> {
    if !compact {
        return items
            .iter()
            .enumerate()
            .map(|(index, _)| DisplayItem::Single(index))
            .collect();
    }
    let last_tool = items
        .iter()
        .rposition(|item| matches!(item.kind, ItemKind::Tool(_)));
    let mut out = Vec::new();
    let mut group: Vec<usize> = Vec::new();
    for (index, item) in items.iter().enumerate() {
        if foldable_tool(item, index, last_tool, terminal) {
            group.push(index);
            continue;
        }
        flush_group(&mut out, &mut group);
        out.push(DisplayItem::Single(index));
    }
    flush_group(&mut out, &mut group);
    out
}

fn flush_group(out: &mut Vec<DisplayItem>, group: &mut Vec<usize>) {
    if group.is_empty() {
        return;
    }
    let key = group[0];
    out.push(DisplayItem::Group {
        key,
        members: std::mem::take(group),
    });
}

fn foldable_tool(item: &Item, index: usize, last_tool: Option<usize>, terminal: bool) -> bool {
    matches!(&item.kind, ItemKind::Tool(tool) if tool.status == ToolState::Done)
        && (terminal || last_tool.is_some_and(|last| index < last))
}

pub fn navigation_starts(items: &[Item], compact: bool, terminal: bool) -> Vec<usize> {
    display_items(items, compact, terminal)
        .into_iter()
        .map(|item| match item {
            DisplayItem::Single(index) => index,
            DisplayItem::Group { key, .. } => key,
        })
        .collect()
}

pub fn group_for_index(
    items: &[Item],
    index: usize,
    compact: bool,
    terminal: bool,
) -> Option<(usize, Vec<usize>)> {
    for item in display_items(items, compact, terminal) {
        if let DisplayItem::Group { key, members } = item
            && members.contains(&index)
        {
            return Some((key, members));
        }
    }
    None
}

pub(super) fn group_line(
    app: &App,
    view: &TranscriptView<'_>,
    members: &[usize],
    expanded: bool,
    width: usize,
) -> Line {
    let line = build_group_line(app, view, members, expanded, true);
    if crate::cell::line_width(&line) <= width {
        return line;
    }
    let compact = build_group_line(app, view, members, expanded, false);
    fit_line(&compact, width)
}

fn build_group_line(
    app: &App,
    view: &TranscriptView<'_>,
    members: &[usize],
    expanded: bool,
    with_words: bool,
) -> Line {
    let glyph = run_glyph(view.run_state, app.unicode);
    let role = state_role(view.run_state);
    let mut line = Line::new();
    push_span(&mut line, format!("{glyph} "), Style::new().fg(role).bold());
    let count_label = if members.len() == 1 {
        "1 tool".to_string()
    } else {
        format!("{} tools", members.len())
    };
    push_span(&mut line, count_label, Style::new().fg(Role::Text).bold());
    push_classes(&mut line, app, view, members, with_words);
    push_span(
        &mut line,
        format!(" · {}", run_cost_label(view.run, view.records)),
        Style::new().fg(Role::Secondary),
    );
    push_span(
        &mut line,
        format!(" · {}", duration_label(view.run)),
        Style::new().fg(Role::Secondary),
    );
    push_span(&mut line, " · ", Style::new().fg(Role::Tertiary));
    push_span(
        &mut line,
        "enter",
        Style::new().fg(Role::Text).bg(Role::Raised).bold(),
    );
    push_span(
        &mut line,
        if expanded { " fold" } else { " show" },
        Style::new().fg(Role::Secondary),
    );
    line
}

fn push_classes(
    line: &mut Line,
    app: &App,
    view: &TranscriptView<'_>,
    members: &[usize],
    with_words: bool,
) {
    let mut counts: Vec<(crate::glyphs::ActionGlyph, usize)> = Vec::new();
    for &index in members {
        let Some(Item {
            kind: ItemKind::Tool(tool),
            ..
        }) = view.items.get(index)
        else {
            continue;
        };
        let class = action_for(&tool.name);
        if let Some(entry) = counts
            .iter_mut()
            .find(|(glyph, _)| glyph.word == class.word)
        {
            entry.1 += 1;
        } else {
            counts.push((class, 1));
        }
    }
    push_span(line, " · ", Style::new().fg(Role::Tertiary));
    for (position, (glyph, count)) in counts.iter().enumerate() {
        if position > 0 {
            push_span(line, " ", Style::new().fg(Role::Secondary));
        }
        let icon = if app.unicode {
            glyph.unicode.to_string()
        } else {
            glyph.ascii.to_string()
        };
        let text = if with_words {
            format!("{icon}{count} {}", glyph.word)
        } else {
            format!("{icon}{count}")
        };
        push_span(line, text, Style::new().fg(Role::Secondary));
    }
}

pub(super) fn run_cost_label(run: Option<&crate::model::RunSummary>, records: &[Value]) -> String {
    if let Some(run) = run
        && run.cost.known
        && let Some(amount) = run.cost.amount_usd
    {
        return format!("run ${amount:.4}");
    }
    let mut total = 0.0;
    let mut saw = false;
    for record in records {
        if record.get("type").and_then(Value::as_str) != Some("budget.tick") {
            continue;
        }
        let Some(cost) = record.pointer("/payload/cost") else {
            continue;
        };
        saw = true;
        let priced = cost
            .get("pricing_available")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let unpriced = cost
            .get("unpriced_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        if !priced || unpriced > 0 {
            return "run cost unknown".to_string();
        }
        let Some(amount) = cost.get("computed_usd").and_then(Value::as_f64) else {
            return "run cost unknown".to_string();
        };
        total += amount;
    }
    if saw {
        format!("run ${total:.4}")
    } else {
        "run cost unknown".to_string()
    }
}

fn duration_label(run: Option<&crate::model::RunSummary>) -> String {
    let Some(run) = run else {
        return "duration unknown".to_string();
    };
    let started = run.started_at.as_deref().or(Some(run.created_at.as_str()));
    let text = duration_text(started, run.ended_at.as_deref());
    if text.starts_with("duration") {
        text
    } else {
        format!("duration {text}")
    }
}

pub(super) fn state_role(state: &str) -> Role {
    match state {
        "completed" => Role::Success,
        "failed" | "interrupted" => Role::Error,
        "waiting_approval" => Role::Warning,
        "cancelled" | "cancelling" => Role::Secondary,
        _ => Role::Primary,
    }
}
