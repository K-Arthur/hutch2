use crate::app::App;
use crate::cell::{CellBuffer, Line, Style, push_span, wrap_spans};
use crate::glyphs::{run_glyph, run_word};
use crate::model::RunSummary;
use crate::theme::Role;
use crate::work::feed::{FeedCard, FeedCardKind};

pub struct CardLines {
    pub lines: Vec<Line>,
    pub ranges: Vec<(usize, usize)>,
}

pub fn build(app: &App, cards: &[FeedCard], width: usize) -> CardLines {
    let mut out = CardLines {
        lines: Vec::new(),
        ranges: Vec::new(),
    };
    let mut current_kind: Option<FeedCardKind> = None;
    for (index, card) in cards.iter().enumerate() {
        if current_kind != Some(card.kind) {
            current_kind = Some(card.kind);
            let count = cards.iter().filter(|item| item.kind == card.kind).count();
            out.lines.push(section_line(
                &format!("{} · {count}", card.kind.label()),
                width,
            ));
        }
        let selected = index == app.work.feed_selected;
        let start = out.lines.len();
        push_card(app, &mut out.lines, card, selected, width);
        out.lines.push(Line::new());
        let end = out.lines.len().saturating_sub(1);
        out.ranges.push((start, end));
    }
    out
}

fn section_line(text: &str, width: usize) -> Line {
    let mut line = Line::new();
    push_span(
        &mut line,
        text.to_string(),
        Style::new().fg(Role::Tertiary).bg(Role::Panel).bold(),
    );
    crate::ui::components::fit_line(&line, width)
}

fn push_card(app: &App, lines: &mut Vec<Line>, card: &FeedCard, selected: bool, width: usize) {
    let base = card_base(selected);
    let header = card_header(app, card, selected, base);
    push_styled(lines, &header, width, selected);
    let title_text = card
        .line
        .text
        .strip_prefix("Priority: ")
        .unwrap_or(&card.line.text);
    let mut title = Line::new();
    push_span(&mut title, title_text.to_string(), base.bold());
    push_styled(lines, &title, width, selected);
    match card.kind {
        FeedCardKind::NeedsYou => push_needs_you(app, lines, card, width, selected),
        FeedCardKind::FoundForYou => push_found_for_you(app, lines, card, width, selected),
        FeedCardKind::OvernightRun => push_overnight_run(app, lines, card, width, selected),
    }
}

fn card_base(selected: bool) -> Style {
    if selected {
        Style::new().fg(Role::Text).bg(Role::Selection)
    } else {
        Style::new().fg(Role::Secondary).bg(Role::Panel)
    }
}

fn card_header(app: &App, card: &FeedCard, selected: bool, base: Style) -> Line {
    let (glyph, role, label) = match card.kind {
        FeedCardKind::NeedsYou => (
            if app.unicode { '\u{25d0}' } else { '~' },
            Role::Warning,
            "NEEDS YOU",
        ),
        FeedCardKind::FoundForYou => (
            if app.unicode { '\u{2261}' } else { '=' },
            Role::Primary,
            "NEW FOR YOU",
        ),
        FeedCardKind::OvernightRun => {
            let (glyph, role) = run_state(app, card);
            (glyph, role, "OVERNIGHT RUN")
        }
    };
    let subject = card_subject(app, card);
    let mut line = Line::new();
    push_span(&mut line, if selected { "> " } else { "  " }, base.bold());
    push_span(
        &mut line,
        format!("{glyph} "),
        if selected {
            base.bold()
        } else {
            Style::new().fg(role).bg(Role::Panel).bold()
        },
    );
    push_span(&mut line, format!("{label} · {subject}"), base.bold());
    if card.priority {
        push_span(&mut line, " · priority", base);
    }
    line
}

fn card_subject(app: &App, card: &FeedCard) -> String {
    match card.kind {
        FeedCardKind::NeedsYou => {
            if let Some(run_id) = card.line.source.source_run_id()
                && let Some(run) = run_summary(app, run_id)
            {
                return app.bot_label(&run.bot_id);
            }
            card.line
                .source
                .action_class
                .clone()
                .unwrap_or_else(|| "approval".to_string())
        }
        FeedCardKind::FoundForYou => {
            let watcher = card
                .line
                .source
                .watcher_id
                .clone()
                .unwrap_or_else(|| "watcher".to_string());
            format!("{} {watcher}", card.line.source.kind)
        }
        FeedCardKind::OvernightRun => {
            let run_id = card
                .line
                .source
                .source_run_id()
                .unwrap_or(&card.line.source.id);
            run_summary(app, run_id)
                .map(|run| app.bot_label(&run.bot_id))
                .unwrap_or_else(|| "run".to_string())
        }
    }
}

fn run_state(app: &App, card: &FeedCard) -> (char, Role) {
    let run_id = card
        .line
        .source
        .source_run_id()
        .unwrap_or(&card.line.source.id);
    if let Some(run) = run_summary(app, run_id) {
        let role = match run.state.as_str() {
            "completed" => Role::Success,
            "failed" | "interrupted" => Role::Error,
            "waiting_approval" => Role::Warning,
            _ => Role::Primary,
        };
        return (run_glyph(&run.state, app.unicode), role);
    }
    if card.line.text.contains("failed") || card.line.text.contains("interrupted") {
        return (if app.unicode { '\u{2715}' } else { 'x' }, Role::Error);
    }
    if card.line.text.contains("completed") {
        return (if app.unicode { '\u{2713}' } else { '+' }, Role::Success);
    }
    (if app.unicode { '\u{25d0}' } else { '~' }, Role::Secondary)
}

fn run_summary<'a>(app: &'a App, run_id: &str) -> Option<&'a RunSummary> {
    app.runs
        .iter()
        .find(|run| run.id == run_id)
        .or_else(|| app.work.details.get(run_id).map(|detail| &detail.run))
}

pub fn run_cost_label(app: &App, run_id: &str) -> String {
    match run_summary(app, run_id) {
        Some(run) if run.cost.known => run
            .cost
            .amount_usd
            .map(|amount| format!("${amount:.4}"))
            .unwrap_or_else(|| "unknown".to_string()),
        Some(_) => "unknown".to_string(),
        None => "unknown (run not loaded)".to_string(),
    }
}

pub fn run_state_word(app: &App, run_id: &str) -> String {
    match run_summary(app, run_id) {
        Some(run) => run_word(&run.state).to_string(),
        None => "state not loaded".to_string(),
    }
}

fn push_needs_you(app: &App, lines: &mut Vec<Line>, card: &FeedCard, width: usize, selected: bool) {
    let source = &card.line.source;
    let action = format!(
        "action {} · {} · target {} {}",
        source.action_class.as_deref().unwrap_or("not recorded"),
        source.action_tool.as_deref().unwrap_or("not recorded"),
        source.target_kind.as_deref().unwrap_or("not recorded"),
        source.target_value.as_deref().unwrap_or("")
    );
    push_text(lines, &action, width, selected);
    if let Some(summary) = &source.summary {
        push_text(lines, &format!("summary: {summary}"), width, selected);
    }
    let state = app
        .work
        .approvals
        .iter()
        .find(|approval| approval.id == source.id)
        .map(|approval| format!("approvals moment · {}", approval.state))
        .unwrap_or_else(|| "not in the live approvals snapshot".to_string());
    let mut timing = state.to_string();
    if let Some(expires) = &source.expires_at {
        timing.push_str(&format!(" · expires {expires}"));
    }
    push_text(lines, &timing, width, selected);
    push_source_seq(lines, card, width, selected);
}

fn push_found_for_you(
    _app: &App,
    lines: &mut Vec<Line>,
    card: &FeedCard,
    width: usize,
    selected: bool,
) {
    let source = &card.line.source;
    let detail = format!(
        "watcher {} · {} {} · observed {}",
        source.watcher_id.as_deref().unwrap_or("not recorded"),
        source.change.as_deref().unwrap_or("change not recorded"),
        source.path.as_deref().unwrap_or(""),
        source.observed_at.as_deref().unwrap_or("not recorded")
    );
    push_text(lines, &detail, width, selected);
    if let Some(diff) = &source.diff_id {
        push_text(lines, &format!("diff {diff}"), width, selected);
    }
    push_source_seq(lines, card, width, selected);
}

fn push_overnight_run(
    app: &App,
    lines: &mut Vec<Line>,
    card: &FeedCard,
    width: usize,
    selected: bool,
) {
    let source = &card.line.source;
    let run_id = source.source_run_id().unwrap_or(&source.id);
    let state = run_state_word(app, run_id);
    let cost = run_cost_label(app, run_id);
    push_text(
        lines,
        &format!("run {run_id} · {state} · cost {cost}"),
        width,
        selected,
    );
    if let Some(digest) = &source.digest_id {
        push_text(lines, &format!("digest {digest}"), width, selected);
    }
    if !source.run_records.is_empty() {
        let records: Vec<String> = source.run_records.iter().map(u64::to_string).collect();
        push_text(
            lines,
            &format!("run records {}", records.join(", ")),
            width,
            selected,
        );
    }
    push_source_seq(lines, card, width, selected);
}

fn push_source_seq(lines: &mut Vec<Line>, card: &FeedCard, width: usize, selected: bool) {
    if let Some(seq) = card.line.source.store_seq {
        push_text(
            lines,
            &format!("source · transcript record #{seq}"),
            width,
            selected,
        );
    }
}

fn push_text(lines: &mut Vec<Line>, text: &str, width: usize, selected: bool) {
    let base = if selected {
        Style::new().fg(Role::Text).bg(Role::Selection)
    } else {
        Style::new().fg(Role::Secondary).bg(Role::Panel)
    };
    let mut line = Line::new();
    push_span(&mut line, format!("    {text}"), base);
    push_styled(lines, &line, width, selected);
}

fn push_styled(lines: &mut Vec<Line>, line: &Line, width: usize, selected: bool) {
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

pub fn draw_cards(
    buffer: &mut CellBuffer,
    app: &App,
    x: usize,
    y: usize,
    width: usize,
    height: usize,
) {
    crate::ui::components::draw_panel(
        buffer,
        x,
        y,
        width,
        height,
        crate::ui::components::PanelStyle::new(Role::Panel, Role::Tertiary, app.unicode, false),
    );
    let inner_w = width.saturating_sub(2);
    let visible = height.saturating_sub(2);
    let cards = app.feed_cards();
    if cards.is_empty() {
        draw_empty_cards(buffer, app, x + 1, y + 1, inner_w, visible);
        return;
    }
    let built = build(app, &cards, inner_w);
    let selected = app.work.feed_selected.min(cards.len() - 1);
    let (start_line, end_line) = built.ranges.get(selected).copied().unwrap_or((0, 0));
    let start = crate::ui::t5_common::keep_visible(start_line, end_line, visible);
    for (offset, line) in built.lines.iter().skip(start).take(visible).enumerate() {
        crate::cell::draw_line(
            buffer,
            x + 1,
            y + 1 + offset,
            &crate::ui::components::fit_line(line, inner_w),
            inner_w,
        );
    }
}

fn draw_empty_cards(
    buffer: &mut CellBuffer,
    app: &App,
    x: usize,
    y: usize,
    width: usize,
    height: usize,
) {
    let message = app
        .work
        .brief
        .as_ref()
        .map(|brief| {
            if brief.no_changes && brief.summary.starts_with("No changes") {
                brief.summary.clone()
            } else if brief.no_changes {
                format!("No changes overnight. {}", brief.summary)
            } else {
                format!("No cards from this brief. {}", brief.summary)
            }
        })
        .unwrap_or_else(|| "no morning brief loaded yet".to_string());
    let mut lines = crate::cell::wrap_text(
        message.trim(),
        width.max(1),
        Style::new().fg(Role::Secondary).bg(Role::Panel),
    );
    if lines.is_empty() {
        lines.push(Line::new());
    }
    for (offset, line) in lines.iter().take(height).enumerate() {
        crate::cell::draw_line(
            buffer,
            x,
            y + offset,
            &crate::ui::components::fit_line(line, width),
            width,
        );
    }
}
