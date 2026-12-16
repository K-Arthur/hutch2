use crate::app::App;
use crate::cell::{CellBuffer, Line, Style, draw_line, line_width, push_span};
use crate::glyphs::run_word;
use crate::model::{BotView, RunSummary};
use crate::theme::Role;
use crate::ui::botface;
use crate::ui::chrome::{reserve_footer, screen_frame};
use crate::ui::components::{PanelStyle, draw_panel, fit_line};
use crate::ui::status::{presence_label_for, presence_role, run_state_display};
use crate::work::presence::Presence;
use crate::work::run::short_id;

const HINTS: [(&str, &str); 6] = [
    ("j/k", "move"),
    ("1-4", "filter"),
    ("enter", "open run"),
    ("a", "review"),
    ("n", "new run"),
    ("esc", "back"),
];

pub fn render(buffer: &mut CellBuffer, app: &App, width: usize, height: usize) {
    let frame = screen_frame(buffer, app, width, height);
    if frame.width < 16 || frame.height < 8 {
        return;
    }
    let content_bottom = reserve_footer(buffer, app, &frame, &HINTS, false);
    let inner_x = frame.x + 2;
    let inner_w = frame.width.saturating_sub(4);
    let header_h = draw_header(buffer, app, inner_x, frame.y, inner_w);
    let mut y = frame.y + header_h + 1;
    if y >= content_bottom || inner_w < 20 {
        return;
    }
    let pills_h = draw_pills(buffer, app, inner_x, y, inner_w, content_bottom);
    y += pills_h;
    if y >= content_bottom {
        return;
    }
    let runs = app.all_bots_runs();
    draw_activity(buffer, app, &runs, inner_x, y, inner_w, content_bottom - y);
}

fn draw_header(buffer: &mut CellBuffer, app: &App, x: usize, y: usize, width: usize) -> usize {
    let counts = PresenceCounts::from(app);
    let usable = width.saturating_sub(2);
    let lines = [
        colony_title(app, &counts, usable),
        colony_summary(app, &counts, usable),
    ];
    let height = lines.len() + 2;
    draw_panel(
        buffer,
        x,
        y,
        width,
        height,
        PanelStyle::new(Role::Panel, Role::Tertiary, app.unicode, false),
    );
    for (index, line) in lines.iter().enumerate() {
        draw_line(
            buffer,
            x + 1,
            y + 1 + index,
            &fit_line(line, width.saturating_sub(2)),
            width.saturating_sub(2),
        );
    }
    height
}

fn colony_title(app: &App, counts: &PresenceCounts, usable: usize) -> Line {
    let mut first = Line::new();
    push_span(
        &mut first,
        "Colony · live monitor",
        Style::new().fg(Role::Text).bold(),
    );
    let right = format!(
        "{} bots · {} running · {} parked · {} errors",
        app.bots.len(),
        counts.working,
        counts.waiting,
        counts.failed
    );
    let used = line_width(&first);
    if used + 2 + right.chars().count() <= usable {
        push_span(
            &mut first,
            " ".repeat(usable - used - right.chars().count()),
            Style::new(),
        );
        push_span(&mut first, right, Style::new().fg(Role::Secondary));
    } else {
        push_span(
            &mut first,
            format!("  {right}"),
            Style::new().fg(Role::Secondary),
        );
    }
    fit_line(&first, usable)
}

fn colony_summary(app: &App, counts: &PresenceCounts, usable: usize) -> Line {
    use crate::work::AllBotsFilter;
    let tabs = [
        (AllBotsFilter::All, format!("1 All {}", app.bots.len())),
        (
            AllBotsFilter::Active,
            format!("2 Active {}", counts.working),
        ),
        (
            AllBotsFilter::NeedsYou,
            format!("3 Needs you {}", counts.waiting),
        ),
        (AllBotsFilter::Errors, format!("4 Errors {}", counts.failed)),
    ];
    let mut second = Line::new();
    for (idx, (filter, label)) in tabs.iter().enumerate() {
        if idx > 0 {
            push_span(&mut second, " · ", Style::new().fg(Role::Tertiary));
        }
        let active = app.work.t6.allbots_filter == *filter;
        let style = if active {
            Style::new().fg(Role::Text).bg(Role::Raised).bold()
        } else {
            Style::new().fg(Role::Secondary)
        };
        push_span(&mut second, label.clone(), style);
    }
    fit_line(&second, usable)
}

struct PresenceCounts {
    working: usize,
    waiting: usize,
    failed: usize,
}

impl PresenceCounts {
    fn from(app: &App) -> Self {
        let mut counts = Self {
            working: 0,
            waiting: 0,
            failed: 0,
        };
        for bot in &app.bots {
            match app.presence_for_bot(&bot.id) {
                Presence::Working => counts.working += 1,
                Presence::Waiting => counts.waiting += 1,
                Presence::Failed => counts.failed += 1,
                _ => {}
            }
        }
        counts
    }
}

fn draw_pills(
    buffer: &mut CellBuffer,
    app: &App,
    x: usize,
    y: usize,
    width: usize,
    bottom: usize,
) -> usize {
    if app.bots.is_empty() {
        let mut line = Line::new();
        push_span(
            &mut line,
            "No bots returned by /v1/bots.",
            Style::new().fg(Role::Secondary),
        );
        draw_line(buffer, x, y, &fit_line(&line, width), width);
        return 1;
    }
    let cols = if width >= 72 { 2 } else { 1 };
    let gap = if cols == 2 { 2 } else { 0 };
    let pill_w = (width.saturating_sub(gap * (cols - 1))) / cols;
    let mut cursor = y;
    for row_start in (0..app.bots.len()).step_by(cols) {
        if cursor + 3 > bottom {
            break;
        }
        for col in 0..cols {
            let index = row_start + col;
            if let Some(bot) = app.bots.get(index) {
                let px = x + col * (pill_w + gap);
                draw_pill(buffer, app, bot, px, cursor, pill_w);
            }
        }
        cursor += 4;
    }
    cursor.saturating_sub(y)
}

fn draw_pill(buffer: &mut CellBuffer, app: &App, bot: &BotView, x: usize, y: usize, width: usize) {
    let presence = app.presence_for_bot(&bot.id);
    let face = botface::face_lines(&bot.face, presence, app.unicode);
    for (index, line) in face.iter().take(3).enumerate() {
        draw_line(buffer, x, y + index, &fit_line(line, 9), 9);
    }
    let content_w = width.saturating_sub(11);
    if content_w < 5 {
        return;
    }
    let lines = pill_lines(app, bot, presence, content_w);
    for (index, line) in lines.iter().enumerate() {
        draw_line(
            buffer,
            x + 11,
            y + index,
            &fit_line(line, content_w),
            content_w,
        );
    }
}

fn pill_lines(app: &App, bot: &BotView, presence: Presence, width: usize) -> Vec<Line> {
    let mut first = Line::new();
    push_span(
        &mut first,
        bot.name.clone(),
        Style::new().fg(Role::Text).bold(),
    );
    let state = presence_label_for(app, presence);
    let used = line_width(&first);
    if used + 1 + state.chars().count() <= width {
        push_span(
            &mut first,
            " ".repeat(width - used - state.chars().count()),
            Style::new(),
        );
    } else {
        push_span(&mut first, " ", Style::new());
    }
    push_span(
        &mut first,
        state,
        Style::new().fg(presence_role(presence)).bold(),
    );
    let mut second = Line::new();
    push_span(
        &mut second,
        format!(
            "{} · {}",
            bot.model
                .as_ref()
                .and_then(|model| model.model.clone())
                .unwrap_or_else(|| "not configured".into()),
            bot.model
                .as_ref()
                .and_then(|model| model.provider.clone())
                .unwrap_or_else(|| "no provider".into())
        ),
        Style::new().fg(Role::Secondary),
    );
    let mut third = Line::new();
    push_span(
        &mut third,
        latest_run_text(app, bot),
        Style::new().fg(Role::Secondary),
    );
    vec![first, second, third]
}

fn latest_run_text(app: &App, bot: &BotView) -> String {
    let Some(run) = app.runs.iter().find(|run| run.bot_id == bot.id) else {
        return "no runs yet".to_string();
    };
    format!(
        "run {} · {} · {}",
        short_id(&run.id),
        run_word(&run.state),
        cost_label(run)
    )
}

fn draw_activity(
    buffer: &mut CellBuffer,
    app: &App,
    runs: &[RunSummary],
    x: usize,
    y: usize,
    width: usize,
    height: usize,
) {
    if height < 3 {
        return;
    }
    let mut title = Line::new();
    push_span(
        &mut title,
        format!("ACTIVITY · {} run(s) across bots", runs.len()),
        Style::new().fg(Role::Tertiary).bold(),
    );
    push_span(
        &mut title,
        "  state and cost from the store, never guessed",
        Style::new().fg(Role::Tertiary),
    );
    draw_line(buffer, x, y, &fit_line(&title, width), width);
    let list_y = y + 1;
    let list_h = height.saturating_sub(1);
    if runs.is_empty() {
        let mut line = Line::new();
        push_span(
            &mut line,
            "No active or recent public runs in the store.",
            Style::new().fg(Role::Secondary),
        );
        draw_line(buffer, x, list_y, &fit_line(&line, width), width);
        return;
    }
    let selected = app.work.allbots_selected.min(runs.len() - 1);
    let start = (selected + 1).saturating_sub(list_h);
    for (offset, run) in runs.iter().skip(start).take(list_h).enumerate() {
        let index = start + offset;
        draw_run_line(
            buffer,
            app,
            run,
            index == selected,
            x,
            list_y + offset,
            width,
        );
    }
}

fn draw_run_line(
    buffer: &mut CellBuffer,
    app: &App,
    run: &RunSummary,
    selected: bool,
    x: usize,
    y: usize,
    width: usize,
) {
    let (glyph, word, role) = run_state_display(app, run);
    let pending = app
        .work
        .approvals
        .iter()
        .find(|approval| approval.state == "pending" && approval.run_id == run.id);
    let suffix = pending
        .map(|approval| format!(" · approval {}", short_id(&approval.id)))
        .unwrap_or_default();
    let base = if selected {
        Style::new().fg(Role::Text).bg(Role::Selection).bold()
    } else {
        Style::new().fg(Role::Secondary).bg(Role::Panel)
    };
    let mut line = Line::new();
    push_span(
        &mut line,
        if selected { "> " } else { "  " },
        Style::new().fg(Role::Primary).bold(),
    );
    push_span(
        &mut line,
        format!("{glyph} "),
        if selected {
            base
        } else {
            Style::new().fg(role).bold()
        },
    );
    push_span(&mut line, format!("{word}{suffix} · "), base);
    push_span(&mut line, app.bot_label(&run.bot_id), base);
    push_span(
        &mut line,
        format!(
            " · run {} · {} · {}",
            short_id(&run.id),
            crate::work::chats::truncate(&run.prompt, 34),
            cost_label(run)
        ),
        base,
    );
    draw_line(buffer, x, y, &fit_line(&line, width), width);
}

pub fn cost_label(run: &RunSummary) -> String {
    if run.cost.known
        && let Some(amount) = run.cost.amount_usd
    {
        return format!("${amount:.4}");
    }
    "cost unknown".to_string()
}
