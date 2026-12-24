//! The text of your message and the bot's reply: header, prompt and wrapped
//! body. How those lines are boxed or railed is decided in `parts.rs`.
use super::TranscriptView;
use super::bounded::{flatten_preview, wrap_text_bounded};
use crate::app::App;
use crate::cell::{Line, Span, Style, push_span, wrap_text};
use crate::glyphs::run_glyph;
use crate::theme::Role;
use crate::transcript::{Outgoing, SendState};

pub(super) fn user_lines(
    app: &App,
    text: &str,
    time: Option<&str>,
    label: Option<(&str, Role)>,
    inner_width: usize,
    compact: bool,
    max_body_lines: Option<usize>,
) -> Vec<Line> {
    if compact {
        let mut line = compact_message_line("You", None, time, label, text, inner_width);
        line.insert(0, prompt_span(app));
        return vec![line];
    }
    let mut header = name_line("You", None, time);
    header.insert(0, prompt_span(app));
    if let Some((word, role)) = label {
        push_span(
            &mut header,
            format!("  {word}"),
            Style::new().fg(role).bold(),
        );
    }
    let mut lines = vec![header];
    lines.extend(wrap_body(
        text,
        inner_width,
        Style::new().fg(Role::Text),
        max_body_lines,
    ));
    lines
}

/// A message of yours that has no run yet: the same heavy rail and prompt as a sent
/// one, with the word that says where it is (never colour alone), the reason when
/// it was refused, and the keys that act on it. Secondary and Warning are used
/// because Tertiary and Error fall under 3:1 on the Raised fill in some themes.
pub(super) fn outgoing_lines(
    app: &App,
    out: &Outgoing,
    inner_width: usize,
    max_body_lines: Option<usize>,
) -> Vec<Line> {
    let label = match out.state {
        SendState::Queued => ("queued", Role::Secondary),
        SendState::Failed(_) => ("send failed", Role::Warning),
    };
    let mut lines = user_lines(
        app,
        &out.text,
        None,
        Some(label),
        inner_width,
        false,
        max_body_lines,
    );
    if let SendState::Failed(reason) = &out.state {
        let mark = if app.unicode { "\u{2717}" } else { "!" };
        lines.extend(wrap_text(
            &format!("{mark} {reason}"),
            inner_width,
            Style::new().fg(Role::Warning),
        ));
    }
    let sep = if app.unicode { " \u{b7} " } else { " | " };
    let hint = match out.state {
        SendState::Queued => ["e edit", "del cancel"].join(sep),
        SendState::Failed(_) => ["enter retry", "e edit", "del discard"].join(sep),
    };
    lines.extend(wrap_text(
        &hint,
        inner_width,
        Style::new().fg(Role::Secondary),
    ));
    lines
}

/// `› ` before "You": the second cue that this is your message.
fn prompt_span(app: &App) -> Span {
    Span::new(
        format!("{} ", crate::glyphs::prompt(app.unicode)),
        Style::new().fg(Role::Primary).bold(),
    )
}

fn wrap_body(text: &str, width: usize, style: Style, max_lines: Option<usize>) -> Vec<Line> {
    match max_lines {
        Some(limit) => wrap_text_bounded(text, width, style, limit).0,
        None => wrap_text(text, width, style),
    }
}

pub(super) fn assistant_block(
    app: &App,
    view: &TranscriptView<'_>,
    text: &str,
    time: Option<&str>,
    inner_width: usize,
    compact: bool,
    max_body_lines: Option<usize>,
) -> (Vec<Line>, Role, Role) {
    let terminal = crate::transcript::is_terminal_state(view.run_state);
    let glyph = if terminal {
        run_glyph(view.run_state, app.unicode).to_string()
    } else {
        run_glyph("running", app.unicode).to_string()
    };
    let role = if terminal {
        Role::Secondary
    } else {
        Role::Primary
    };
    if compact {
        let mut line = compact_message_line(
            &app.bot_name(),
            Some((&glyph, role)),
            time,
            None,
            text,
            inner_width,
        );
        if !terminal && crate::work::motion::cursor_visible(app.motion_active(), app.motion_time_ms)
        {
            push_span(&mut line, "\u{258c}", Style::new().fg(Role::Primary).bold());
        }
        return (vec![line], Role::Panel, Role::Tertiary);
    }
    let mut lines = vec![assistant_header(app, view, time, terminal)];
    let mut body = wrap_body(
        text,
        inner_width,
        Style::new().fg(Role::Text),
        max_body_lines,
    );
    if !terminal
        && crate::work::motion::cursor_visible(app.motion_active(), app.motion_time_ms)
        && let Some(last) = body.last_mut()
    {
        push_span(last, "\u{258c}", Style::new().fg(Role::Primary).bold());
    }
    if body.is_empty() {
        body.push(Line::new());
    }
    lines.extend(body);
    (lines, Role::Panel, Role::Tertiary)
}

fn assistant_header(
    app: &App,
    view: &TranscriptView<'_>,
    time: Option<&str>,
    terminal: bool,
) -> Line {
    let bot_id = view
        .run
        .map(|run| run.bot_id.as_str())
        .unwrap_or(&app.active_bot_id);
    let bot = app.bot_by_id(bot_id);
    let face = bot.map(|b| b.face.as_str()).unwrap_or("hutch");
    let name = bot.map(|b| b.name.as_str()).unwrap_or("Hutch");
    let presence = if !terminal {
        crate::work::presence::Presence::Working
    } else {
        app.presence_for_bot(bot_id)
    };
    let stilled = app.reduced_motion || app.performance_mode || app.screen_reader_mode;
    let mut header =
        crate::ui::botface::inline_badge_with_motion(face, presence, name, app.unicode, stilled);
    push_span(&mut header, "  bot", Style::new().fg(Role::Tertiary));
    if let Some(time) = time {
        push_span(
            &mut header,
            format!(" · {time}"),
            Style::new().fg(Role::Tertiary),
        );
    }
    header
}

/// The glyph, name and time that head a message, in compact or full density.
fn name_line(name: &str, glyph: Option<(&str, Role)>, time: Option<&str>) -> Line {
    let mut line = Line::new();
    if let Some((glyph, role)) = glyph {
        push_span(&mut line, format!("{glyph} "), Style::new().fg(role).bold());
    }
    push_span(&mut line, name, Style::new().fg(Role::Text).bold());
    if let Some(time) = time {
        push_span(
            &mut line,
            format!("  {time}"),
            Style::new().fg(Role::Tertiary),
        );
    }
    line
}

fn compact_message_line(
    name: &str,
    glyph: Option<(&str, Role)>,
    time: Option<&str>,
    label: Option<(&str, Role)>,
    text: &str,
    inner_width: usize,
) -> Line {
    let mut line = name_line(name, glyph, time);
    if let Some((word, role)) = label {
        push_span(&mut line, format!("  {word}"), Style::new().fg(role).bold());
    }
    let flat = flatten_preview(text, inner_width.saturating_add(32));
    if !flat.is_empty() {
        push_span(&mut line, "  ", Style::new());
        push_span(&mut line, flat, Style::new().fg(Role::Text));
    }
    line
}
