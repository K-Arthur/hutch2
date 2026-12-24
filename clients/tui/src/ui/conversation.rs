use crate::app::App;
use crate::cell::{CellBuffer, Line, Style, draw_line, line_width, push_span};
use crate::glyphs::run_word;
use crate::theme::Role;
use crate::ui::components::{PanelStyle, draw_panel, fit_line};
use crate::work::chats::{Chat, ChatKind};
use crate::work::run::short_id;

pub fn render_compact(
    buffer: &mut CellBuffer,
    app: &App,
    x: usize,
    y: usize,
    width: usize,
) -> usize {
    if width < 16 {
        return 0;
    }
    let width = width.saturating_sub(2);
    let chat = app.current_chat();
    let (title, bot_id) = match &chat {
        Some(chat) => (chat_title(chat), chat.bot_id.clone()),
        None => (
            if app.active_chat_id.starts_with("new:") {
                "New chat".to_string()
            } else {
                "Main chat".to_string()
            },
            app.active_bot_id.clone(),
        ),
    };
    let bot = app.bot_label(&bot_id);
    let mut line = Line::new();
    push_span(&mut line, title, Style::new().fg(Role::Text).bold());
    push_span(&mut line, " · ", Style::new().fg(Role::Tertiary));
    push_span(
        &mut line,
        secondary_text(app, chat.as_ref()),
        Style::new().fg(Role::Secondary),
    );
    push_span(
        &mut line,
        format!("  {bot}"),
        Style::new().fg(Role::Secondary),
    );
    draw_line(buffer, x, y, &fit_line(&line, width), width);
    1
}

pub fn height_for(app: &App, width: usize, compact_layout: bool) -> usize {
    if width < 20 {
        return 0;
    }
    if compact_layout || app.compact_density() {
        return 1;
    }
    header_lines(app, width).len() + 2
}

pub fn render(buffer: &mut CellBuffer, app: &App, x: usize, y: usize, width: usize) -> usize {
    if width < 16 {
        return 0;
    }
    let lines = header_lines(app, width);
    let height = lines.len() + 2;
    draw_panel(
        buffer,
        x,
        y,
        width,
        height,
        PanelStyle::new(Role::Panel, Role::Tertiary, app.unicode, false),
    );
    let inner_w = width.saturating_sub(2);
    for (index, line) in lines.iter().enumerate() {
        draw_line(
            buffer,
            x + 1,
            y + 1 + index,
            &fit_line(line, inner_w),
            inner_w,
        );
    }
    height
}

fn header_lines(app: &App, width: usize) -> Vec<Line> {
    let width = width.saturating_sub(2);
    let chat = app.current_chat();
    let (title, bot_id) = match &chat {
        Some(chat) => (chat_title(chat), chat.bot_id.clone()),
        None => (
            if app.active_chat_id.starts_with("new:") {
                "New chat".to_string()
            } else {
                "Main chat".to_string()
            },
            app.active_bot_id.clone(),
        ),
    };
    let bot = app.bot_label(&bot_id);
    let mut first = Line::new();
    push_span(&mut first, title, Style::new().fg(Role::Text).bold());
    let used = line_width(&first);
    if used + 2 + bot.chars().count() <= width {
        push_span(
            &mut first,
            " ".repeat(width - used - bot.chars().count()),
            Style::new(),
        );
        push_span(&mut first, bot, Style::new().fg(Role::Secondary));
    } else {
        push_span(
            &mut first,
            format!("  {bot}"),
            Style::new().fg(Role::Secondary),
        );
    }
    let mut second = Line::new();
    push_span(
        &mut second,
        secondary_text(app, chat.as_ref()),
        Style::new().fg(Role::Secondary),
    );
    vec![fit_line(&first, width), fit_line(&second, width)]
}

fn chat_title(chat: &Chat) -> String {
    match chat.kind {
        ChatKind::Main => "Main chat".to_string(),
        ChatKind::Job => format!("Job chat · {}", chat.title),
        ChatKind::Private => crate::work::chats::PRIVATE_LABEL.to_string(),
    }
}

fn secondary_text(app: &App, chat: Option<&Chat>) -> String {
    let Some(chat) = chat else {
        return format!(
            "0 runs in this chat · session {} · no runs yet",
            session_word(app)
        );
    };
    let started = match started_phrase(chat) {
        Some(phrase) => format!("Started {phrase} · "),
        None => String::new(),
    };
    let runs = chat.run_ids.len();
    let run_text = run_part(app, chat).unwrap_or_else(|| "no runs yet".to_string());
    format!(
        "{started}{runs} run{} in this chat · session {} · {run_text}",
        if runs == 1 { "" } else { "s" },
        session_word(app)
    )
}

fn started_phrase(chat: &Chat) -> Option<String> {
    if chat.kind == ChatKind::Main {
        return Some("in Main chat".to_string());
    }
    if let Some(handoff) = &chat.handoff {
        let source = if handoff.from_chat.trim().is_empty() || handoff.from_chat == "main" {
            "Main chat".to_string()
        } else {
            handoff.from_chat.clone()
        };
        return Some(format!("from {source}"));
    }
    if let Some(channel) = chat.origin.strip_prefix("channel:") {
        let label = capitalize(channel);
        return Some(format!("from {label}"));
    }
    match chat.origin.as_str() {
        "schedule" => Some("from a schedule".to_string()),
        "trigger" => Some("from a trigger".to_string()),
        "run" => None,
        _ => None,
    }
}

fn capitalize(value: &str) -> String {
    let mut chars = value.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => "channel".to_string(),
    }
}

fn session_word(app: &App) -> &'static str {
    if app.channel_error.is_some() {
        "unreachable"
    } else if app.channel_connected {
        "live"
    } else {
        "unavailable"
    }
}

fn run_part(app: &App, chat: &Chat) -> Option<String> {
    let run = app.current_run.as_ref()?;
    if !chat.run_ids.contains(&run.id) {
        return None;
    }
    let persistent = if run.execution_mode == "persistent" {
        " · persistent"
    } else {
        ""
    };
    Some(format!(
        "run {} {}{persistent}",
        short_id(&run.id),
        run_word(&run.state)
    ))
}
