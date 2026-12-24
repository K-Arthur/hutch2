use crate::app::App;
use crate::cell::{CellBuffer, Line, draw_line};
use crate::theme::Role;
use crate::ui::components::{PanelStyle, draw_panel, fit_line};
use crate::ui::t5_common::{panel_heading, panel_wrapped};

pub fn draw_rail(
    buffer: &mut CellBuffer,
    app: &App,
    x: usize,
    y: usize,
    width: usize,
    height: usize,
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
    let lines = rail_lines(app, inner_w);
    for (offset, line) in lines.iter().take(inner_h).enumerate() {
        draw_line(
            buffer,
            x + 1,
            y + 1 + offset,
            &fit_line(line, inner_w),
            inner_w,
        );
    }
}

fn rail_lines(app: &App, width: usize) -> Vec<Line> {
    let mut lines = Vec::new();
    watched_section(app, &mut lines, width);
    schedule_section(app, &mut lines, width);
    rules_section(app, &mut lines, width);
    panel_heading(&mut lines, "STOPPED SHOWING");
    panel_wrapped(
        &mut lines,
        "No stopped sources yet. Stopped-showing management needs a daemon store that is not in this build.",
        Role::Secondary,
        width,
    );
    lines
}

fn watched_section(app: &App, lines: &mut Vec<Line>, width: usize) {
    panel_heading(lines, "WHAT HUTCH LOOKS FOR");
    instruction_lines(app, lines, width);
    watcher_lines(app, lines, width);
}

fn instruction_lines(app: &App, lines: &mut Vec<Line>, width: usize) {
    match &app.work.feed_instructions {
        Some(view) if view.exists => panel_wrapped(
            lines,
            &format!("instructions · {}", view.excerpt(60)),
            Role::Text,
            width,
        ),
        Some(_) => panel_wrapped(
            lines,
            "instructions · none saved yet · press e to write them",
            Role::Secondary,
            width,
        ),
        None => {
            let (text, role) = match &app.work.feed_instructions_error {
                Some(error) => (format!("instructions unavailable: {error}"), Role::Warning),
                None => (
                    "instructions loading from the daemon".to_string(),
                    Role::Secondary,
                ),
            };
            panel_wrapped(lines, &text, role, width);
        }
    }
}

fn watcher_lines(app: &App, lines: &mut Vec<Line>, width: usize) {
    let watchers = &app.work.feed_watchers;
    if let Some(error) = &watchers.error {
        panel_wrapped(
            lines,
            &format!("watcher config error: {error}"),
            Role::Warning,
            width,
        );
        return;
    }
    if watchers.sources.is_empty() {
        panel_wrapped(
            lines,
            if watchers.present {
                "no watched sources configured"
            } else {
                "no watchers/config.json in app-data yet"
            },
            Role::Secondary,
            width,
        );
    }
    for source in &watchers.sources {
        panel_wrapped(
            lines,
            &format!(
                "• {} {} · {} · bot {} · polls every {}s",
                source.kind, source.id, source.path, source.bot_id, source.poll_seconds
            ),
            Role::Secondary,
            width,
        );
    }
}

fn schedule_section(app: &App, lines: &mut Vec<Line>, width: usize) {
    panel_heading(lines, "SCHEDULE AND SPEND");
    if let Some(brief) = &app.work.brief {
        panel_wrapped(
            lines,
            &format!(
                "brief {} {} · prepared {}",
                brief.scheduled_for_local, brief.timezone, brief.prepared_at
            ),
            Role::Secondary,
            width,
        );
    }
    if let Some(look) = &app.work.feed_next_look {
        let next = if let Some(error) = &look.error {
            format!("unknown ({error})")
        } else {
            look.next_label.clone()
        };
        panel_wrapped(
            lines,
            &format!(
                "next look {next} · schedule {} {}",
                look.expression, look.timezone
            ),
            Role::Secondary,
            width,
        );
    }
    panel_wrapped(
        lines,
        &format!(
            "spends at most {} · recorded today {}",
            day_cap_label(app),
            recorded_today_label(app)
        ),
        Role::Secondary,
        width,
    );
}

fn rules_section(app: &App, lines: &mut Vec<Line>, width: usize) {
    panel_heading(lines, "STANDING RULES");
    if let Some(brief) = &app.work.brief
        && let Some(audit) = &brief.standing_rules
    {
        panel_wrapped(lines, &audit.text, Role::Secondary, width);
        if !audit.source.records.is_empty() {
            let records: Vec<String> = audit.source.records.iter().map(u64::to_string).collect();
            panel_wrapped(
                lines,
                &format!("records {}", records.join(", ")),
                Role::Tertiary,
                width,
            );
        }
        return;
    }
    panel_wrapped(
        lines,
        "no standing-rules audit line in this brief",
        Role::Secondary,
        width,
    );
}

fn day_cap_label(app: &App) -> String {
    app.caps
        .as_ref()
        .filter(|caps| caps.available)
        .and_then(|caps| caps.caps.per_day_usd)
        .map(|cap| format!("${cap:.2} a day"))
        .unwrap_or_else(|| "not set".to_string())
}

fn recorded_today_label(app: &App) -> String {
    match &app.spend {
        Some(spend) if !spend.today_unknown => spend
            .today_usd
            .map(|amount| format!("${amount:.4}"))
            .unwrap_or_else(|| "unknown".to_string()),
        _ => "unknown".to_string(),
    }
}
