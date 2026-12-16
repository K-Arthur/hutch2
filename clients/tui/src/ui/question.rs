use crate::app::App;
use crate::cell::{Line, Style, line_width, push_span, wrap_text};
use crate::theme::Role;
use crate::ui::botface;
use crate::ui::text::chips_line;
use crate::work::presence::Presence;
use crate::work::question::{AnsweredQuestion, QuestionCard, QuestionOption};

pub fn answered_lines(ans: &AnsweredQuestion, width: usize, unicode: bool) -> Vec<Line> {
    let glyph = if unicode { "✓" } else { "+" };
    let mut line = Line::new();
    push_span(
        &mut line,
        format!("{glyph} Answered · {} ", ans.bot),
        Style::new().fg(Role::Success).bold(),
    );
    push_span(
        &mut line,
        format!("{} → ", ans.prompt),
        Style::new().fg(Role::Secondary),
    );
    push_span(
        &mut line,
        ans.answer.clone(),
        Style::new().fg(Role::Text).bold(),
    );
    let used = line_width(&line);
    if used + 8 <= width {
        push_span(&mut line, " ".repeat(width - used - 6), Style::new());
        push_span(
            &mut line,
            "e",
            Style::new().fg(Role::Text).bg(Role::Raised).bold(),
        );
        push_span(&mut line, " edit", Style::new().fg(Role::Secondary));
    }
    vec![line]
}

pub fn question_lines(app: &App, q: &QuestionCard, width: usize) -> Vec<Line> {
    let mut lines = Vec::new();
    lines.push(question_header(app, q, width));
    lines.extend(wrap_text(
        &q.prompt,
        width,
        Style::new().fg(Role::Text).bold(),
    ));
    let opt_count = q.options.len() + 1;
    let selected = app.work.t6.question_selected.min(opt_count - 1);
    for (idx, opt) in q.options.iter().enumerate() {
        push_option_lines(&mut lines, idx, opt, idx == selected, width);
    }
    lines.push(custom_option_line(app, q.options.len(), selected, width));
    let hints = [
        ("enter", "submit answer"),
        ("tab", "next question"),
        ("esc", "skip"),
    ];
    lines.push(chips_line(width, &hints, &[false, false, false]));
    lines
}

fn question_header(app: &App, q: &QuestionCard, width: usize) -> Line {
    let bot = app
        .bots
        .iter()
        .find(|b| b.name.eq_ignore_ascii_case(&q.bot) || b.id == q.bot);
    let face = bot.map(|b| b.face.as_str()).unwrap_or("hutch");
    let mut head = botface::inline_badge(face, Presence::Waiting, &q.bot, app.unicode);
    push_span(
        &mut head,
        "  CLARIFYING QUESTION",
        Style::new().fg(Role::Text).bold(),
    );
    let req = if q.required { "required" } else { "optional" };
    let pending = crate::work::question::pending_questions(&app.records);
    let total = pending.len().max(1);
    let pos = pending
        .iter()
        .position(|p| p.id == q.id)
        .map(|idx| idx + 1)
        .unwrap_or(1)
        .min(total);
    let right = format!("{pos} of {total} · {req}");
    let used = line_width(&head);
    if used + 2 + right.len() <= width {
        push_span(
            &mut head,
            " ".repeat(width - used - right.len()),
            Style::new(),
        );
        push_span(&mut head, right, Style::new().fg(Role::Tertiary));
    }
    head
}

fn push_option_lines(
    lines: &mut Vec<Line>,
    idx: usize,
    opt: &QuestionOption,
    active: bool,
    width: usize,
) {
    let bg = if active { Role::Selection } else { Role::Panel };
    let mut row = Line::new();
    push_span(
        &mut row,
        if active { "▸ " } else { "  " },
        Style::new().fg(Role::Focus).bg(bg).bold(),
    );
    push_span(
        &mut row,
        format!("{}", idx + 1),
        Style::new().fg(Role::Text).bg(Role::Raised).bold(),
    );
    let suffix = if opt.recommended {
        " (Recommended)"
    } else {
        ""
    };
    push_span(
        &mut row,
        format!(" {}{}", opt.label, suffix),
        Style::new().fg(Role::Text).bg(bg).bold(),
    );
    if active {
        let used = line_width(&row);
        if used + 10 <= width {
            push_span(&mut row, " ".repeat(width - used - 8), Style::new().bg(bg));
            push_span(
                &mut row,
                "selected",
                Style::new().fg(Role::Focus).bg(bg).bold(),
            );
        }
    }
    lines.push(row);
    if !opt.detail.is_empty() {
        let mut d = Line::new();
        push_span(
            &mut d,
            format!("    {}", opt.detail),
            Style::new().fg(Role::Secondary).bg(bg),
        );
        lines.push(d);
    }
}

fn custom_option_line(app: &App, custom_idx: usize, selected: usize, _width: usize) -> Line {
    let active = selected == custom_idx;
    let bg = if active { Role::Selection } else { Role::Panel };
    let mut crow = Line::new();
    push_span(
        &mut crow,
        if active { "▸ " } else { "  " },
        Style::new().fg(Role::Focus).bg(bg).bold(),
    );
    push_span(
        &mut crow,
        format!("{}", custom_idx + 1),
        Style::new().fg(Role::Text).bg(Role::Raised).bold(),
    );
    let custom_label = if app.work.t6.question_typing_custom {
        format!(" {}\u{258c}", app.work.t6.question_custom)
    } else if !app.work.t6.question_custom.is_empty() {
        format!(" {}", app.work.t6.question_custom)
    } else {
        " Other — type custom answer…".to_string()
    };
    push_span(
        &mut crow,
        custom_label,
        Style::new().fg(Role::Secondary).bg(bg),
    );
    crow
}
