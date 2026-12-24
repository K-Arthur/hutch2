use crate::app::App;
use crate::cell::{CellBuffer, Line, draw_line};
use crate::theme::Role;
use crate::ui::components::{PanelStyle, draw_panel, fit_line};
use crate::ui::feed_cards::run_cost_label;
use crate::ui::t5_common::{panel_heading, panel_wrapped};
use crate::work::feed::{FeedCard, resolve_source_lines};

#[allow(clippy::too_many_arguments)]
pub fn draw_why(
    buffer: &mut CellBuffer,
    app: &App,
    x: usize,
    y: usize,
    width: usize,
    height: usize,
    card: &FeedCard,
    scroll: usize,
) {
    draw_panel(
        buffer,
        x,
        y,
        width,
        height,
        PanelStyle::new(Role::Panel, Role::Tertiary, app.unicode, false),
    );
    let inner_w = width.saturating_sub(2);
    let inner_h = height.saturating_sub(2);
    let lines = why_lines(app, card, inner_w);
    let max_start = lines.len().saturating_sub(inner_h);
    let start = scroll.min(max_start);
    for (offset, line) in lines.iter().skip(start).take(inner_h).enumerate() {
        draw_line(
            buffer,
            x + 1,
            y + 1 + offset,
            &fit_line(line, inner_w),
            inner_w,
        );
    }
}

fn why_lines(app: &App, card: &FeedCard, width: usize) -> Vec<Line> {
    let mut lines = Vec::new();
    panel_heading(&mut lines, "WHY THIS IS IN YOUR FEED");
    panel_wrapped(
        &mut lines,
        card.line
            .text
            .strip_prefix("Priority: ")
            .unwrap_or(&card.line.text),
        Role::Text,
        width,
    );
    why_expectation(app, &mut lines, width);
    why_found(app, card, &mut lines, width);
    why_matched(card, &mut lines, width);
    why_cost(app, card, &mut lines, width);
    panel_wrapped(
        &mut lines,
        "Less like this and stop showing need a daemon store that is not in this build.",
        Role::Tertiary,
        width,
    );
    lines
}

fn why_expectation(app: &App, lines: &mut Vec<Line>, width: usize) {
    panel_heading(lines, "YOU ASKED FOR");
    let text = match &app.work.feed_instructions {
        Some(view) if view.exists => format!("instructions · {}", view.excerpt(80)),
        Some(_) => "no instructions saved yet · press e to write them".to_string(),
        None => match &app.work.feed_instructions_error {
            Some(error) => format!("instructions unavailable: {error}"),
            None => "instructions loading from the daemon".to_string(),
        },
    };
    let role = if app.work.feed_instructions_error.is_some() {
        Role::Warning
    } else {
        Role::Secondary
    };
    panel_wrapped(lines, &text, role, width);
}

fn why_found(app: &App, card: &FeedCard, lines: &mut Vec<Line>, width: usize) {
    panel_heading(lines, "WHERE HUTCH FOUND IT");
    for line in source_found_lines(card) {
        panel_wrapped(lines, &line, Role::Secondary, width);
    }
    let Some(seq) = card.line.source.store_seq else {
        return;
    };
    let resolved = resolve_source_lines(&app.work.store_records, &card.line.source);
    let missing = resolved
        .iter()
        .any(|line| line.contains("not present") || line.contains("no transcript"));
    let status = if missing {
        "not found in the transcript store"
    } else {
        "resolved in the transcript store"
    };
    panel_wrapped(
        lines,
        &format!("store record #{seq}: {status}"),
        Role::Secondary,
        width,
    );
}

fn why_matched(card: &FeedCard, lines: &mut Vec<Line>, width: usize) {
    panel_heading(lines, "WHY IT MATCHED");
    let matched = if card.priority {
        format!("priority line in the morning brief · {}", card.kind.label())
    } else {
        format!("morning brief line · {}", card.kind.label())
    };
    panel_wrapped(lines, &matched, Role::Secondary, width);
}

fn why_cost(app: &App, card: &FeedCard, lines: &mut Vec<Line>, width: usize) {
    panel_heading(lines, "RECORDED COST");
    let cost = match card.kind {
        crate::work::feed::FeedCardKind::OvernightRun => {
            let run_id = card
                .line
                .source
                .source_run_id()
                .unwrap_or(&card.line.source.id);
            run_cost_label(app, run_id)
        }
        _ => "not recorded on this card (unknown)".to_string(),
    };
    panel_wrapped(lines, &cost, Role::Secondary, width);
}

fn source_found_lines(card: &FeedCard) -> Vec<String> {
    let source = &card.line.source;
    let mut lines = Vec::new();
    match card.kind {
        crate::work::feed::FeedCardKind::NeedsYou => {
            lines.push(format!(
                "approval {} · run {}",
                source.id,
                source.run_id.as_deref().unwrap_or("not recorded")
            ));
            if let Some(summary) = &source.summary {
                lines.push(format!("summary: {summary}"));
            }
            if let Some(expires) = &source.expires_at {
                lines.push(format!("expires {expires}"));
            }
        }
        crate::work::feed::FeedCardKind::FoundForYou => {
            lines.push(format!(
                "watcher {} · {} {}",
                source.watcher_id.as_deref().unwrap_or("not recorded"),
                source.change.as_deref().unwrap_or("change not recorded"),
                source.path.as_deref().unwrap_or("")
            ));
            if let Some(observed) = &source.observed_at {
                lines.push(format!("observed {observed}"));
            }
            if let Some(diff) = &source.diff_id {
                lines.push(format!("diff {diff}"));
            }
        }
        crate::work::feed::FeedCardKind::OvernightRun => {
            let run_id = source.source_run_id().unwrap_or(&source.id);
            lines.push(format!("run {run_id}"));
            if let Some(digest) = &source.digest_id {
                lines.push(format!("digest {digest}"));
            }
        }
    }
    lines
}
