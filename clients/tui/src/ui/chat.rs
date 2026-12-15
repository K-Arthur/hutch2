use crate::app::App;
use crate::cell::{CellBuffer, Line, Style, draw_line, line_width, push_span};
use crate::glyphs::{daemon_glyph, run_glyph, run_word};
use crate::theme::Role;
use crate::ui::components::{composer_height, draw_composer, draw_hints, draw_notice, fit_line};
use crate::ui::sidebar::render_sidebar;
use crate::ui::transcript::render_transcript;

pub fn render(buffer: &mut CellBuffer, app: &App, width: usize, height: usize) {
    if width < 20 || height < 6 {
        return;
    }
    let compact = width < 100 || height < 30;
    let show_sidebar = !compact && app.sidebar_visible;
    let sidebar_w = if show_sidebar { 30.min(width / 2) } else { 0 };
    render_status(buffer, app, width, compact);
    if sidebar_w > 0 {
        render_sidebar(buffer, app, 0, 1, sidebar_w, height - 1);
    }
    let main_x = sidebar_w;
    let main_w = width.saturating_sub(sidebar_w);
    if main_w < 8 {
        return;
    }
    let composer_w = main_w.saturating_sub(4);
    let composer_h = composer_height(app, composer_w);
    let composer_y = height.saturating_sub(1 + composer_h);
    let notice_h = usize::from(app.notice.is_some());
    let indicator_h = if app.active_run().is_some() || app.sending {
        1
    } else {
        0
    };
    let notice_y = composer_y.saturating_sub(1);
    let avail_bottom = composer_y.saturating_sub(notice_h);
    let indicator_y = avail_bottom.saturating_sub(indicator_h);
    let transcript_h = indicator_y.saturating_sub(1);
    let transcript_x = main_x + 2;
    let transcript_w = main_w.saturating_sub(4);
    if transcript_w > 0 && transcript_h > 0 {
        let items = app.timeline();
        render_transcript(
            buffer,
            app,
            &items,
            transcript_x,
            1,
            transcript_w,
            transcript_h,
        );
    }
    if indicator_h > 0 {
        render_indicator(buffer, app, transcript_x, indicator_y, transcript_w);
    }
    if notice_h > 0 && notice_y < height {
        draw_notice(buffer, app, transcript_x, notice_y, transcript_w);
    }
    let composer_x = main_x + 2;
    if composer_y + composer_h <= height && composer_w > 0 {
        draw_composer(buffer, app, composer_x, composer_y, composer_w, app.unicode);
    }
}

fn render_indicator(buffer: &mut CellBuffer, app: &App, x: usize, y: usize, width: usize) {
    let state = app
        .current_run
        .as_ref()
        .map(|run| run.state.as_str())
        .unwrap_or("starting");
    let glyph = run_glyph(state, app.unicode);
    let role = if state == "waiting_approval" {
        Role::Warning
    } else if crate::transcript::is_terminal_state(state) {
        Role::Secondary
    } else {
        Role::Primary
    };
    let mut line = Line::new();
    push_span(&mut line, format!("{glyph} "), Style::new().fg(role).bold());
    push_span(
        &mut line,
        app.bot_name(),
        Style::new().fg(Role::Text).bold(),
    );
    push_span(&mut line, " is ", Style::new().fg(Role::Secondary));
    push_span(&mut line, run_word(state), Style::new().fg(role));
    if state != "waiting_approval" {
        push_span(
            &mut line,
            " \u{00b7} text arrives as it comes \u{00b7} no fake progress",
            Style::new().fg(Role::Secondary),
        );
    }
    let hint_width = 8usize;
    let left_width = width.saturating_sub(hint_width + 2);
    let fitted = fit_line(&line, left_width);
    draw_line(buffer, x, y, &fitted, left_width);
    if width > hint_width {
        draw_hints(
            buffer,
            x + width - hint_width,
            y,
            hint_width,
            &[("esc", "stop")],
            0,
            false,
        );
    }
}

fn render_status(buffer: &mut CellBuffer, app: &App, width: usize, compact: bool) {
    let style = Style::new().bg(Role::Panel);
    buffer.fill_rect(0, 0, width, 1, ' ', style);
    if compact {
        render_compact_status(buffer, app, width);
    } else {
        render_full_status(buffer, app, width);
    }
}

fn render_full_status(buffer: &mut CellBuffer, app: &App, width: usize) {
    let left = full_left_line(app);
    let center = full_center_line(app);
    let right = full_right_line(app);
    let right_w = line_width(&right).min(width / 2);
    let right_line = fit_line(&right, right_w);
    let center_w = line_width(&center);
    let left_max = width.saturating_sub(right_w + center_w + 6).max(8);
    let left_line = fit_line(&left, left_max);
    draw_line(buffer, 1, 0, &left_line, left_max);
    let center_x = 1 + left_max + 2;
    if center_x + center_w < width.saturating_sub(right_w + 1) {
        draw_line(buffer, center_x, 0, &fit_line(&center, center_w), center_w);
    }
    let right_x = width.saturating_sub(right_w + 1);
    draw_line(buffer, right_x, 0, &right_line, right_w);
}

fn full_left_line(app: &App) -> Line {
    let mut left = Line::new();
    push_span(
        &mut left,
        app.bot_name(),
        Style::new().fg(Role::Text).bg(Role::Panel).bold(),
    );
    push_span(
        &mut left,
        " \u{00b7} main",
        Style::new().fg(Role::Secondary).bg(Role::Panel),
    );
    push_span(
        &mut left,
        " \u{2502} ",
        Style::new().fg(Role::Tertiary).bg(Role::Panel),
    );
    push_span(
        &mut left,
        format!("{} \u{00b7} {}", app.model_label(), app.provider_label()),
        Style::new().fg(Role::Secondary).bg(Role::Panel),
    );
    left
}

fn full_center_line(app: &App) -> Line {
    let (state_glyph, state_role, state_word) = status_state(app);
    let mut center = Line::new();
    push_span(
        &mut center,
        format!("{state_glyph} {state_word}"),
        Style::new().fg(state_role).bg(Role::Panel).bold(),
    );
    if let Some(run) = &app.current_run {
        push_span(
            &mut center,
            format!(" \u{00b7} run {}", short_run_id(&run.id)),
            Style::new().fg(Role::Secondary).bg(Role::Panel),
        );
    }
    center
}

fn full_right_line(app: &App) -> Line {
    let mut right = Line::new();
    push_span(
        &mut right,
        run_cost_label(app),
        Style::new().fg(Role::Secondary).bg(Role::Panel),
    );
    push_span(
        &mut right,
        format!(" {}", status_spend_label(app)),
        Style::new().fg(Role::Secondary).bg(Role::Panel),
    );
    push_span(
        &mut right,
        " posture ask",
        Style::new().fg(Role::Secondary).bg(Role::Panel),
    );
    let daemon_state = app
        .status
        .as_ref()
        .map(|status| status.state.as_str())
        .unwrap_or("unreachable");
    let daemon = daemon_glyph(daemon_state, app.unicode);
    push_span(
        &mut right,
        format!(" daemon {daemon}"),
        Style::new().fg(Role::Secondary).bg(Role::Panel),
    );
    right
}

fn render_compact_status(buffer: &mut CellBuffer, app: &App, width: usize) {
    let (state_glyph, state_role, state_word) = status_state(app);
    let mut left = Line::new();
    push_span(
        &mut left,
        app.bot_name(),
        Style::new().fg(Role::Text).bg(Role::Panel).bold(),
    );
    push_span(
        &mut left,
        " \u{00b7} main \u{2502} ",
        Style::new().fg(Role::Secondary).bg(Role::Panel),
    );
    push_span(
        &mut left,
        format!("{state_glyph} {state_word}"),
        Style::new().fg(state_role).bg(Role::Panel).bold(),
    );

    let mut right = Line::new();
    push_span(
        &mut right,
        run_cost_label(app),
        Style::new().fg(Role::Secondary).bg(Role::Panel),
    );
    push_span(
        &mut right,
        "  ask  ",
        Style::new().fg(Role::Secondary).bg(Role::Panel),
    );
    push_span(
        &mut right,
        "ctrl+b",
        Style::new().fg(Role::Text).bg(Role::Raised).bold(),
    );
    push_span(
        &mut right,
        " sidebar",
        Style::new().fg(Role::Secondary).bg(Role::Panel),
    );
    let right_w = line_width(&right).min(width / 2);
    let right_line = fit_line(&right, right_w);
    let right_x = width.saturating_sub(right_w + 1);
    let left_max = right_x.saturating_sub(2).max(8);
    draw_line(buffer, 1, 0, &fit_line(&left, left_max), left_max);
    draw_line(buffer, right_x, 0, &right_line, right_w);
}

fn status_state(app: &App) -> (char, Role, &'static str) {
    if app.cancel_requested {
        return (
            run_glyph("cancelling", app.unicode),
            Role::Warning,
            "cancelling",
        );
    }
    match &app.current_run {
        Some(run) => {
            let word = run_word(&run.state);
            let role = match run.state.as_str() {
                "completed" => Role::Success,
                "failed" | "interrupted" => Role::Error,
                "waiting_approval" => Role::Warning,
                "cancelled" | "cancelling" => Role::Secondary,
                _ => Role::Primary,
            };
            (run_glyph(&run.state, app.unicode), role, word)
        }
        None if app.sending => (
            run_glyph("starting", app.unicode),
            Role::Primary,
            "starting",
        ),
        None => (
            daemon_glyph("stopped", app.unicode),
            Role::Secondary,
            "idle",
        ),
    }
}

fn run_cost_label(app: &App) -> String {
    if let Some(run) = &app.current_run {
        if run.cost.known
            && let Some(amount) = run.cost.amount_usd
        {
            return format!("run ${amount:.4}");
        }
        if let Some(amount) = transcribed_run_cost(app) {
            return format!("run ${amount:.4}");
        }
        return "run cost unknown".to_string();
    }
    "run -".to_string()
}

fn transcribed_run_cost(app: &App) -> Option<f64> {
    let mut total = 0.0;
    let mut saw = false;
    for record in &app.records {
        if record.get("type").and_then(|value| value.as_str()) != Some("budget.tick") {
            continue;
        }
        let Some(cost) = record.pointer("/payload/cost") else {
            continue;
        };
        saw = true;
        let priced = cost
            .get("pricing_available")
            .and_then(|value| value.as_bool())
            .unwrap_or(false);
        let unpriced = cost
            .get("unpriced_tokens")
            .and_then(|value| value.as_u64())
            .unwrap_or(0);
        if !priced || unpriced > 0 {
            return None;
        }
        let amount = cost.get("computed_usd").and_then(|value| value.as_f64())?;
        total += amount;
    }
    if saw { Some(total) } else { None }
}

fn status_spend_label(app: &App) -> String {
    let text = match &app.spend {
        Some(spend) => match spend.today_usd {
            Some(value) if spend.today_unknown => format!("today ${value:.2} + unpriced"),
            Some(value) => format!("today ${value:.2}"),
            None => "today unknown".to_string(),
        },
        None => "today unknown".to_string(),
    };
    match app.cap_day() {
        Some(cap) => format!("{text} / ${cap:.2}"),
        None => text,
    }
}

fn short_run_id(id: &str) -> String {
    id.rsplit_once('-')
        .map(|(_, tail)| tail.to_string())
        .filter(|tail| !tail.is_empty())
        .unwrap_or_else(|| id.chars().take(12).collect())
}

impl App {
    fn cap_day(&self) -> Option<f64> {
        self.caps
            .as_ref()
            .filter(|caps| caps.available)
            .and_then(|caps| caps.caps.per_day_usd)
    }
}
