use crate::app::App;
use crate::cell::{CellBuffer, Line, Style, draw_line, push_span};
use crate::glyphs::daemon_glyph;
use crate::theme::Role;
use crate::ui::components::fit_line;
use crate::ui::status::presence_glyph_for;

pub fn render_sidebar(
    buffer: &mut CellBuffer,
    app: &App,
    x: usize,
    y: usize,
    width: usize,
    height: usize,
) {
    if width < 6 || height == 0 {
        return;
    }
    let bg = Style::new().bg(Role::Sidebar);
    buffer.fill_rect(x, y, width, height, ' ', bg);
    let sep = if app.unicode { '\u{2502}' } else { '|' };
    for row in y..y + height {
        buffer.set(
            x + width - 1,
            row,
            sep,
            Style::new().fg(Role::Tertiary).bg(Role::Sidebar),
        );
    }
    let inner_x = x + 1;
    let inner_w = width.saturating_sub(2);
    let row = y;
    let bottom = y + height;
    let row = draw_main_rows(buffer, app, inner_x, inner_w, row, bottom);
    let row = draw_bots(buffer, app, inner_x, inner_w, row, bottom);
    if row >= bottom {
        return;
    }
    let row = draw_chats(buffer, app, inner_x, inner_w, row, bottom);
    if row >= bottom {
        return;
    }
    let row = draw_this_chat(buffer, app, inner_x, inner_w, row, bottom);
    if row >= bottom {
        return;
    }
    draw_sidebar_footer(buffer, app, inner_x, inner_w, row, bottom);
}

fn draw_main_rows(
    buffer: &mut CellBuffer,
    app: &App,
    inner_x: usize,
    inner_w: usize,
    mut row: usize,
    bottom: usize,
) -> usize {
    let selected = Line::from(vec![
        push(
            "> ",
            Style::new().fg(Role::Primary).bg(Role::Sidebar).bold(),
        ),
        push(
            "Main chat",
            Style::new().fg(Role::Text).bg(Role::Sidebar).bold(),
        ),
    ]);
    draw_row(buffer, inner_x, &mut row, bottom, inner_w, &selected);

    let private = Line::from(vec![
        push("  ", Style::new().fg(Role::Tertiary).bg(Role::Sidebar)),
        push(
            "Private chat",
            Style::new().fg(Role::Secondary).bg(Role::Sidebar),
        ),
        push(
            " ctrl+shift+p",
            Style::new().fg(Role::Text).bg(Role::Raised).bold(),
        ),
    ]);
    if row < bottom {
        draw_row(buffer, inner_x, &mut row, bottom, inner_w, &private);
    }
    row += 1;
    draw_title(buffer, inner_x, &mut row, bottom, inner_w, "MAIN");
    let state_word = run_state_word(app);
    let run_line = Line::from(vec![
        push(
            "\u{00b7} ",
            Style::new().fg(Role::Tertiary).bg(Role::Sidebar),
        ),
        push(
            state_word,
            Style::new().fg(Role::Secondary).bg(Role::Sidebar),
        ),
    ]);
    draw_row(buffer, inner_x, &mut row, bottom, inner_w, &run_line);
    row
}

fn draw_sidebar_footer(
    buffer: &mut CellBuffer,
    app: &App,
    inner_x: usize,
    inner_w: usize,
    mut row: usize,
    bottom: usize,
) {
    if row < bottom {
        row = bottom - 1;
        let daemon_state = app
            .status
            .as_ref()
            .map(|status| status.state.as_str())
            .unwrap_or("unreachable");
        let glyph = daemon_glyph(daemon_state, app.unicode);
        let mut line = Line::new();
        push_span(
            &mut line,
            format!("{glyph} "),
            Style::new().fg(Role::Secondary).bg(Role::Sidebar),
        );
        push_span(
            &mut line,
            "daemon ",
            Style::new().fg(Role::Secondary).bg(Role::Sidebar),
        );
        push_span(
            &mut line,
            daemon_word(app),
            Style::new().fg(Role::Text).bg(Role::Sidebar),
        );
        draw_line(buffer, inner_x, row, &fit_line(&line, inner_w), inner_w);
    }
}

fn draw_bots(
    buffer: &mut CellBuffer,
    app: &App,
    inner_x: usize,
    inner_w: usize,
    mut row: usize,
    bottom: usize,
) -> usize {
    let bg = Style::new().bg(Role::Sidebar);
    if !draw_title(buffer, inner_x, &mut row, bottom, inner_w, "BOTS") {
        return row;
    }
    for bot in app.bots.iter().take(8) {
        let presence = app.presence_for_bot(&bot.id);
        let glyph = presence_glyph_for(app, presence);
        let word = presence.word();
        let mut line = Line::new();
        push_span(
            &mut line,
            format!("{glyph} "),
            Style::new().fg(Role::Secondary).bg(Role::Sidebar),
        );
        push_span(
            &mut line,
            bot.name.clone(),
            Style::new().fg(Role::Text).bg(Role::Sidebar),
        );
        let word_width = word.chars().count();
        let name_width = 2 + bot.name.chars().count();
        if name_width + 1 + word_width <= inner_w {
            let spaces = inner_w - name_width - word_width;
            push_span(&mut line, " ".repeat(spaces), bg);
            push_span(
                &mut line,
                word,
                Style::new().fg(Role::Secondary).bg(Role::Sidebar),
            );
        }
        draw_row(buffer, inner_x, &mut row, bottom, inner_w, &line);
        if row >= bottom {
            return row;
        }
    }
    row
}

fn draw_chats(
    buffer: &mut CellBuffer,
    app: &App,
    inner_x: usize,
    inner_w: usize,
    mut row: usize,
    bottom: usize,
) -> usize {
    if !draw_title(buffer, inner_x, &mut row, bottom, inner_w, "CHATS") {
        return row;
    }
    for chat in app.public_chats().iter().take(4) {
        let active = chat.id == app.active_chat_id;
        let label = if chat.kind == crate::work::chats::ChatKind::Main {
            "Main chat".to_string()
        } else {
            format!("Job · {}", chat.title)
        };
        let style = if active {
            Style::new().fg(Role::Text).bg(Role::Sidebar).bold()
        } else {
            Style::new().fg(Role::Secondary).bg(Role::Sidebar)
        };
        let line = Line::from(vec![
            push(
                if active { "· " } else { "  " },
                Style::new().fg(Role::Primary).bg(Role::Sidebar),
            ),
            push(&label, style),
        ]);
        draw_row(buffer, inner_x, &mut row, bottom, inner_w, &line);
        if row >= bottom {
            return row;
        }
    }
    row
}

fn draw_this_chat(
    buffer: &mut CellBuffer,
    app: &App,
    inner_x: usize,
    inner_w: usize,
    mut row: usize,
    bottom: usize,
) -> usize {
    if !draw_title(buffer, inner_x, &mut row, bottom, inner_w, "THIS CHAT") {
        return row;
    }
    let model = format!("model {}", app.model_label());
    let provider = format!("provider {}", app.provider_label());
    let spend = app.spend_label();
    let workspace = format!("workspace {}", app.workspace_label());
    for text in [model, provider, spend, workspace] {
        let line = wrap_line(&text, Style::new().fg(Role::Secondary));
        for part in line {
            draw_row(buffer, inner_x, &mut row, bottom, inner_w, &part);
            if row >= bottom {
                return row;
            }
        }
    }
    row
}

fn push(text: &str, style: Style) -> crate::cell::Span {
    crate::cell::Span::new(text, style)
}

fn wrap_line(text: &str, style: Style) -> Vec<Line> {
    let mut line = Line::new();
    push_span(&mut line, text.to_string(), style);
    crate::cell::wrap_spans(&line, 28)
}

fn draw_title(
    buffer: &mut CellBuffer,
    x: usize,
    row: &mut usize,
    bottom: usize,
    width: usize,
    title: &str,
) -> bool {
    if *row >= bottom {
        return false;
    }
    let line = Line::from(vec![push(
        title,
        Style::new().fg(Role::Tertiary).bg(Role::Sidebar).bold(),
    )]);
    draw_line(buffer, x, *row, &fit_line(&line, width), width);
    *row += 1;
    *row < bottom
}

fn draw_row(
    buffer: &mut CellBuffer,
    x: usize,
    row: &mut usize,
    bottom: usize,
    width: usize,
    line: &Line,
) {
    if *row >= bottom {
        return;
    }
    draw_line(buffer, x, *row, &fit_line(line, width), width);
    *row += 1;
}

fn run_state_word(app: &App) -> &'static str {
    if app.cancel_requested {
        return "stopping";
    }
    match &app.current_run {
        Some(run) => crate::glyphs::run_word(&run.state),
        None if app.sending => "starting",
        None => "idle",
    }
}

fn daemon_word(app: &App) -> String {
    match &app.status {
        Some(status) => status.state.clone(),
        None => "unreachable".to_string(),
    }
}
