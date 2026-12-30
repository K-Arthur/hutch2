//! Live session (Figma terminal screen 65): the first open browser's state
//! and controller keys, its run's browser steps, and the browsers open now.
//! The terminal draws words only; no picture is shown here.

use serde_json::Value;

use crate::app::App;
use crate::cell::{CellBuffer, Line, Style, draw_line, push_span};
use crate::theme::Role;
use crate::ui::chrome::{reserve_footer, screen_frame};
use crate::ui::components::fit_line;
use crate::ui::t5_common::{draw_header, section_header};

const HINTS: [(&str, &str); 6] = [
    ("s", "stop"),
    ("t", "take over"),
    ("h", "hand back"),
    ("space", "pause/resume"),
    ("r", "refresh"),
    ("esc", "back"),
];

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or("")
}

fn state_words(state: &str) -> (&'static str, Role) {
    match state {
        "take_over" => ("you have control", Role::Warning),
        "paused" => ("paused", Role::Secondary),
        "closed" => ("closed", Role::Tertiary),
        _ => ("working", Role::Text),
    }
}

fn glyph(state: &str) -> char {
    match state {
        "take_over" => '◐',
        "paused" => '○',
        "closed" => '✓',
        _ => '●',
    }
}

fn bot_name(app: &App, id: &str) -> String {
    app.bots
        .iter()
        .find(|bot| bot.id == id)
        .map(|bot| bot.name.clone())
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| id.to_string())
}

fn live_line(app: &App, width: usize) -> Line {
    let mut line = Line::new();
    let Some(session) = app.computer_live_session() else {
        push_span(
            &mut line,
            "no browser is open · an agent's browser opens when it needs a page",
            Style::new().fg(Role::Secondary),
        );
        return fit_line(&line, width);
    };
    let state = text(&session, "state");
    let (words, role) = state_words(state);
    let who = bot_name(app, text(&session, "bot_id"));
    let url = text(&session, "url");
    push_span(
        &mut line,
        format!("{} ", glyph(state)),
        Style::new().fg(role).bold(),
    );
    push_span(
        &mut line,
        format!("{who}’s browser  "),
        Style::new().fg(Role::Text).bold(),
    );
    push_span(&mut line, format!("{words} · {url}"), Style::new().fg(role));
    let right = "s stop  t take over  h hand back  space pause/resume";
    let used = crate::cell::line_width(&line);
    if used + 2 + right.chars().count() <= width {
        push_span(
            &mut line,
            " ".repeat(width - used - right.chars().count()),
            Style::new(),
        );
        push_span(&mut line, right, Style::new().fg(Role::Tertiary));
    } else if right.chars().count() + 12 < width {
        push_span(
            &mut line,
            format!("  {right}"),
            Style::new().fg(Role::Tertiary),
        );
    }
    fit_line(&line, width)
}

fn time_of(at: &str) -> &str {
    at.split('T')
        .nth(1)
        .and_then(|rest| rest.get(0..8))
        .unwrap_or("")
}

fn run_title(app: &App) -> String {
    let run = app
        .computer_live_session()
        .and_then(|item| {
            item.get("run_id")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .unwrap_or_default();
    if run.is_empty() {
        return "SCREEN · no run".to_string();
    }
    let short = run.strip_prefix("run-").unwrap_or(&run);
    let tail: String = short
        .chars()
        .rev()
        .take(4)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    format!("SCREEN · RUN …{tail}")
}

fn note_line(text: String, role: Role, width: usize) -> Line {
    let mut line = Line::new();
    push_span(&mut line, text, Style::new().fg(role));
    fit_line(&line, width)
}

fn timeline_row(row: &Value, width: usize) -> Line {
    let kind = text(row, "kind");
    let sentence = text(row, "sentence");
    let detail = if kind == "step" {
        let outcome = text(row, "outcome");
        let class = text(row, "class");
        [class, outcome]
            .iter()
            .filter(|value| !value.is_empty())
            .cloned()
            .collect::<Vec<_>>()
            .join(" · ")
    } else {
        kind.to_string()
    };
    let mut line = Line::new();
    push_span(
        &mut line,
        format!("{:<8} ", time_of(text(row, "at"))),
        Style::new().fg(Role::Tertiary),
    );
    push_span(
        &mut line,
        format!("{sentence:<34}"),
        Style::new().fg(Role::Text),
    );
    push_span(&mut line, detail, Style::new().fg(Role::Secondary));
    fit_line(&line, width)
}

fn timeline_lines(app: &App, width: usize) -> Vec<Line> {
    let title = run_title(app);
    let mut lines = vec![section_header(&title, width)];
    if let Some(error) = &app.work.computer.live_error {
        lines.push(note_line(
            format!("can't read the run's browser steps: {error}"),
            Role::Error,
            width,
        ));
        return lines;
    }
    let rows = app
        .work
        .computer
        .live_screen
        .as_ref()
        .and_then(|screen| screen.get("rows"))
        .and_then(Value::as_array);
    match rows {
        Some(items) if !items.is_empty() => {
            lines.extend(items.iter().map(|row| timeline_row(row, width)));
        }
        Some(_) => lines.push(note_line(
            "no browser steps recorded for this run yet".to_string(),
            Role::Secondary,
            width,
        )),
        None if title.ends_with("no run") => {}
        None => lines.push(note_line(
            "reading the run's browser steps".to_string(),
            Role::Secondary,
            width,
        )),
    }
    lines
}

fn sessions_lines(app: &App, width: usize) -> Vec<Line> {
    let mut lines = vec![section_header("COMPUTER SESSIONS", width)];
    let sessions = app
        .work
        .computer
        .sessions
        .as_ref()
        .and_then(Value::as_array);
    match sessions {
        Some(items) if !items.is_empty() => lines.extend(items.iter().map(|item| {
            let who = bot_name(app, text(item, "bot_id"));
            let (words, role) = state_words(text(item, "state"));
            let mut line = Line::new();
            push_span(
                &mut line,
                format!("{who} · {words} · {}", text(item, "url")),
                Style::new().fg(role),
            );
            fit_line(&line, width)
        })),
        Some(_) => {
            let mut line = Line::new();
            push_span(
                &mut line,
                "no browser is open; nothing to stop, pause or hand back",
                Style::new().fg(Role::Secondary),
            );
            lines.push(fit_line(&line, width));
        }
        None => {
            let mut line = Line::new();
            push_span(
                &mut line,
                "reading sessions",
                Style::new().fg(Role::Secondary),
            );
            lines.push(fit_line(&line, width));
        }
    }
    if let Some(error) = &app.work.computer.error {
        let mut line = Line::new();
        push_span(
            &mut line,
            format!("can't read computer use: {error}"),
            Style::new().fg(Role::Error),
        );
        lines.push(fit_line(&line, width));
    }
    lines
}

fn body_lines(app: &App, width: usize) -> Vec<Line> {
    let mut lines = vec![live_line(app, width), Line::new()];
    lines.extend(timeline_lines(app, width));
    lines.push(Line::new());
    lines.extend(sessions_lines(app, width));
    lines
}

pub fn render(buffer: &mut CellBuffer, app: &App, width: usize, height: usize) {
    let frame = screen_frame(buffer, app, width, height);
    if frame.width < 16 || frame.height < 8 {
        return;
    }
    let content_bottom = reserve_footer(buffer, app, &frame, &HINTS, false);
    let inner_x = frame.x + 2;
    let inner_w = frame.width.saturating_sub(4);
    let header_h = draw_header(
        buffer,
        app,
        inner_x,
        frame.y,
        inner_w,
        "Live session",
        "s stop · t take over",
        "who has control and the run's browser steps · no image is drawn in the terminal",
    );
    let top = frame.y + header_h + 1;
    if top >= content_bottom || inner_w < 20 {
        return;
    }
    for (offset, line) in body_lines(app, inner_w).into_iter().enumerate() {
        let y = top + offset;
        if y >= content_bottom {
            break;
        }
        draw_line(buffer, inner_x, y, &line, inner_w);
    }
}
