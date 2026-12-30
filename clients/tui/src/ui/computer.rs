//! Settings · Computer use (Figma screen 63, and the open browsers from 65):
//! this computer's checks in words, one agent's browser access, and the
//! browsers open now. Nothing is drawn as a picture.

use serde_json::Value;

use crate::app::App;
use crate::cell::{CellBuffer, Line, Style, draw_line, push_span};
use crate::theme::Role;
use crate::ui::chrome::{reserve_footer, screen_frame};
use crate::ui::components::{PanelStyle, centered_x, draw_panel, fit_line};
use crate::ui::t5_common::{draw_header, section_header, settings_tabs};

const HINTS: [(&str, &str); 7] = [
    ("k", "check again"),
    ("a", "next agent"),
    ("space", "browser on/off"),
    ("n", "add site"),
    ("s", "stop browser"),
    ("1-6", "tabs"),
    ("esc", "back"),
];

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or("")
}

fn state_words(state: &str) -> (&'static str, Role) {
    match state {
        "ok" => ("ready", Role::Success),
        "needs" => ("needs you", Role::Warning),
        "checking" => ("checking", Role::Secondary),
        "unavailable" => ("not in this version", Role::Tertiary),
        _ => ("unknown", Role::Tertiary),
    }
}

fn row(label: &str, value: &str, value_role: Role, note: &str, width: usize) -> Line {
    let mut line = Line::new();
    push_span(
        &mut line,
        format!("{label:<22}"),
        Style::new().fg(Role::Secondary),
    );
    push_span(
        &mut line,
        format!("{value:<22}"),
        Style::new().fg(value_role),
    );
    push_span(&mut line, note.to_string(), Style::new().fg(Role::Tertiary));
    fit_line(&line, width)
}

fn check_lines(app: &App, width: usize) -> Vec<Line> {
    let mut lines = vec![section_header("THIS COMPUTER", width)];
    match app
        .work
        .computer
        .diagnostics
        .as_ref()
        .and_then(|d| d.get("rows"))
        .and_then(Value::as_array)
    {
        Some(rows) => lines.extend(rows.iter().map(|item| {
            let (words, role) = state_words(text(item, "state"));
            row(
                text(item, "title"),
                words,
                role,
                text(item, "detail"),
                width,
            )
        })),
        None => lines.push(row("checks", "reading", Role::Secondary, "", width)),
    }
    lines
}

fn sites_words(access: &Value) -> (String, Role) {
    if let Some(reason) = access.get("policy_unavailable").and_then(Value::as_str) {
        return (
            format!("policy can't be read · every site is refused · {reason}"),
            Role::Error,
        );
    }
    let sites: Vec<String> = access
        .get("allowed_sites")
        .and_then(Value::as_array)
        .map(|sites| {
            sites
                .iter()
                .map(|site| {
                    let more =
                        if site.get("include_subdomains").and_then(Value::as_bool) == Some(true) {
                            " and subdomains"
                        } else {
                            ""
                        };
                    let blocked =
                        if site.get("allowed_by_policy").and_then(Value::as_bool) == Some(false) {
                            " (not in your policy)"
                        } else {
                            ""
                        };
                    format!("{}{more}{blocked}", text(site, "value"))
                })
                .collect()
        })
        .unwrap_or_default();
    if sites.is_empty() {
        (
            "none yet, so the browser opens nothing".to_string(),
            Role::Secondary,
        )
    } else {
        (
            format!("{} · others are refused", sites.join(", ")),
            Role::Text,
        )
    }
}

fn granted_lines(access: &Value, width: usize) -> Vec<Line> {
    let mut lines = Vec::new();
    let on = access
        .get("browser")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let (box_words, role) = if on {
        ("[x] on", Role::Success)
    } else {
        ("[ ] off", Role::Text)
    };
    lines.push(row(
        "browser",
        box_words,
        role,
        "level 0 · hutch browser · its own profile",
        width,
    ));
    lines.push(row(
        "desktop",
        "[ ] off",
        Role::Text,
        "level 1 · not in this version",
        width,
    ));
    let (sites, role) = sites_words(access);
    let mut line = Line::new();
    push_span(
        &mut line,
        format!("{:<22}", "sites"),
        Style::new().fg(Role::Secondary),
    );
    push_span(&mut line, sites, Style::new().fg(role));
    lines.push(fit_line(&line, width));
    lines.push(row(
        "never",
        "pay, sign, delete · secret fields",
        Role::Text,
        "",
        width,
    ));
    lines
}

fn access_lines(app: &App, width: usize) -> Vec<Line> {
    let Some((id, name)) = app.computer_agent() else {
        return vec![
            section_header("AGENT ACCESS", width),
            row("agents", "none yet", Role::Secondary, "", width),
        ];
    };
    let title = if name.is_empty() { id.clone() } else { name };
    let mut lines = vec![section_header(
        &format!("AGENT ACCESS · {}", title.to_uppercase()),
        width,
    )];
    let access = app
        .work
        .computer
        .access
        .as_ref()
        .filter(|access| text(access, "agent_id") == id);
    let Some(access) = access else {
        lines.push(row("browser", "reading", Role::Secondary, "", width));
        return lines;
    };
    lines.extend(granted_lines(access, width));
    lines
}

fn session_lines(app: &App, width: usize) -> Vec<Line> {
    let mut lines = vec![section_header("BROWSERS OPEN NOW", width)];
    let sessions = app
        .work
        .computer
        .sessions
        .as_ref()
        .and_then(Value::as_array);
    match sessions {
        Some(items) if !items.is_empty() => lines.extend(items.iter().map(|item| {
            let bot = text(item, "bot_id");
            let who = app
                .bots
                .iter()
                .find(|b| b.id == bot)
                .map(|b| b.name.clone())
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| bot.to_string());
            let doing = if item.get("busy").and_then(Value::as_bool) == Some(true) {
                "working on a step".to_string()
            } else {
                text(item, "url").to_string()
            };
            let mut line = Line::new();
            push_span(
                &mut line,
                format!("{who} · {doing}"),
                Style::new().fg(Role::Text),
            );
            fit_line(&line, width)
        })),
        Some(_) => lines.push(row(
            "none",
            "",
            Role::Secondary,
            "a browser opens when an agent needs a page and closes after 5 minutes idle",
            width,
        )),
        None => lines.push(row("browsers", "reading", Role::Secondary, "", width)),
    }
    lines
}

fn body_lines(app: &App, width: usize) -> Vec<Line> {
    let mut lines = check_lines(app, width);
    lines.push(Line::new());
    lines.extend(access_lines(app, width));
    lines.push(Line::new());
    lines.extend(session_lines(app, width));
    if let Some(error) = &app.work.computer.error {
        lines.push(Line::new());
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

fn site_overlay_lines(
    app: &App,
    agent: &str,
    value: &str,
    include_subdomains: bool,
    error: Option<&str>,
) -> Vec<Line> {
    let text_line = |text: String, role: Role| {
        let mut line = Line::new();
        push_span(&mut line, text, Style::new().fg(role));
        line
    };
    let mut lines = Vec::new();
    let mut title = Line::new();
    push_span(
        &mut title,
        format!("Add a site for {agent}"),
        Style::new().fg(Role::Text).bold(),
    );
    lines.push(title);
    lines.push(Line::new());
    let mut field = Line::new();
    push_span(&mut field, "> ", Style::new().fg(Role::Primary).bold());
    let shown = if value.is_empty() {
        "shop.example.com".to_string()
    } else {
        format!("{value}{}", if app.unicode { "▌" } else { "|" })
    };
    push_span(
        &mut field,
        shown,
        Style::new().fg(if value.is_empty() {
            Role::Tertiary
        } else {
            Role::Text
        }),
    );
    lines.push(field);
    let box_mark = if include_subdomains { "[x]" } else { "[ ]" };
    let mut scope = text_line(format!("{box_mark} also allow its subdomains"), Role::Text);
    push_span(&mut scope, "  (tab)", Style::new().fg(Role::Tertiary));
    lines.push(scope);
    lines.push(Line::new());
    lines.push(text_line(
        "A site opens only when your policy also allows it. Any other site stays refused."
            .to_string(),
        Role::Tertiary,
    ));
    if let Some(error) = error {
        lines.push(text_line(error.to_string(), Role::Error));
    }
    lines.push(text_line(
        "tab subdomains · enter add · esc cancel".to_string(),
        Role::Tertiary,
    ));
    lines
}

/// The add-a-site dialog over Settings · Computer use: type the site, tab
/// toggles whether its subdomains are included, enter sends it.
#[allow(clippy::too_many_arguments)]
pub fn render_site_overlay(
    buffer: &mut CellBuffer,
    app: &App,
    width: usize,
    height: usize,
    agent: &str,
    value: &str,
    include_subdomains: bool,
    error: Option<&str>,
) {
    let box_w = width.saturating_sub(4).clamp(40, 72);
    let box_h = 10.min(height.saturating_sub(2)).max(8);
    let x = centered_x(width, box_w);
    let y = centered_x(height, box_h);
    draw_panel(
        buffer,
        x,
        y,
        box_w,
        box_h,
        PanelStyle::new(Role::Panel, Role::Focus, app.unicode, true),
    );
    let inner_w = box_w.saturating_sub(4);
    for (offset, line) in site_overlay_lines(app, agent, value, include_subdomains, error)
        .iter()
        .enumerate()
    {
        if y + 1 + offset >= y + box_h - 1 {
            break;
        }
        draw_line(
            buffer,
            x + 2,
            y + 1 + offset,
            &fit_line(line, inner_w),
            inner_w,
        );
    }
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
        "Settings · Computer use",
        "k check again",
        "hutch checks and explains · each agent gets its own browser and profile, never yours",
    );
    let mut y = frame.y + header_h + 1;
    if y >= content_bottom || inner_w < 20 {
        return;
    }
    settings_tabs(buffer, app, inner_x, y, inner_w, 6);
    y += 2;
    let lines = body_lines(app, inner_w);
    for line in lines {
        if y >= content_bottom {
            break;
        }
        draw_line(buffer, inner_x, y, &line, inner_w);
        y += 1;
    }
}
