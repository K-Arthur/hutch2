use crate::app::App;
use crate::cell::{CellBuffer, Line, Style, draw_line, push_span, wrap_spans, wrap_text};
use crate::theme::Role;
use crate::ui::chrome::{reserve_footer, screen_frame};
use crate::ui::components::{PanelStyle, draw_panel, fit_line};
use crate::ui::t5_common::{draw_header, keep_visible, section_header, settings_tabs};
use crate::ui::text::chips_line;
use crate::work::models::ModelChoice;
use crate::work::providers::{ConfiguredProvider, ProviderKeyRow};

const HINTS: [(&str, &str); 8] = [
    ("j/k", "move"),
    ("enter", "details"),
    ("r", "reload"),
    ("t", "test key"),
    ("x", "remove key"),
    ("1-4", "tabs"),
    ("pgup/pgdn", "scroll"),
    ("esc", "back"),
];

struct Built {
    lines: Vec<Line>,
    ranges: Vec<(usize, usize)>,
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
        "Settings · Providers & Keys",
        "keys stay in the OS keychain",
        "Configured providers, models and routing from live provider, router and credential records; test, remove and add keys through the daemon.",
    );
    let mut y = frame.y + header_h + 1;
    if y >= content_bottom || inner_w < 20 {
        return;
    }
    settings_tabs(buffer, app, inner_x, y, inner_w, 3);
    y += 2;
    if y >= content_bottom {
        return;
    }
    let panel_h = content_bottom.saturating_sub(y);
    if panel_h < 3 {
        return;
    }
    draw_panel(
        buffer,
        inner_x,
        y,
        inner_w,
        panel_h,
        PanelStyle::new(Role::Panel, Role::Tertiary, app.unicode, false),
    );
    let content_w = inner_w.saturating_sub(2);
    let visible_h = panel_h.saturating_sub(2);
    let built = build_lines(app, content_w);
    let selected = app.work.providers_selected;
    let (sel_start, sel_end) = built.ranges.get(selected).copied().unwrap_or((0, 0));
    let max_start = built.lines.len().saturating_sub(visible_h);
    let start = if app.work.providers_scroll == 0 {
        keep_visible(sel_start, sel_end, visible_h).min(max_start)
    } else {
        app.work.providers_scroll.min(max_start)
    };
    for (offset, line) in built.lines.iter().skip(start).take(visible_h).enumerate() {
        draw_line(
            buffer,
            inner_x + 1,
            y + 1 + offset,
            &fit_line(line, content_w),
            content_w,
        );
    }
}

fn build_lines(app: &App, width: usize) -> Built {
    let mut built = Built {
        lines: Vec::new(),
        ranges: Vec::new(),
    };
    let view = app.work.providers_view.as_ref();
    let providers = view.map(|item| item.providers.as_slice()).unwrap_or(&[]);
    section(
        &mut built,
        &format!("CONFIGURED PROVIDERS · {}", providers.len()),
        width,
    );
    if let Some(error) = view.and_then(|item| item.error.as_ref()) {
        push_wrapped(
            &mut built,
            &format!("records error: {error}"),
            Role::Warning,
            width,
        );
    }
    if let Some(error) = &app.providers_error {
        push_wrapped(
            &mut built,
            &format!("provider keys route error: {error}"),
            Role::Warning,
            width,
        );
    }
    if providers.is_empty() {
        push_wrapped(
            &mut built,
            "no configured provider records in the shared providers folder; press n to connect a key",
            Role::Secondary,
            width,
        );
    }
    for (index, provider) in providers.iter().enumerate() {
        let selected = index == app.work.providers_selected;
        let start = built.lines.len();
        push_provider(&mut built, provider, selected, app.unicode, width);
        let end = built.lines.len().saturating_sub(1);
        built.ranges.push((start, end));
    }
    if let Some(view) = view {
        push_routing(&mut built, view, width);
        push_models(&mut built, view, width);
    }
    push_actions(&mut built, width);
    crate::ui::provider_catalog::push_catalogs(&mut built.lines, app, width);
    built
}

fn push_provider(
    built: &mut Built,
    provider: &ConfiguredProvider,
    selected: bool,
    unicode: bool,
    width: usize,
) {
    let mut title = Line::new();
    let style = one_style(selected).bold();
    push_span(&mut title, if selected { "> " } else { "  " }, style);
    push_span(&mut title, if unicode { "● " } else { "* " }, style);
    push_span(&mut title, provider.name.clone(), style);
    let mut suffix = format!(" · {}", provider.kind);
    if provider.selected {
        suffix.push_str(" · selected for runs");
    }
    push_span(&mut title, suffix, style);
    push_wrapped_line(built, &title, width, selected);
    push_wrapped(
        built,
        &format!("    api base: {}", provider.api_base),
        Role::Secondary,
        width,
    );
    let mut key = Line::new();
    push_span(&mut key, "    key ref: ", one_style(selected));
    push_span(&mut key, provider.key_label(), one_style(selected));
    push_span(
        &mut key,
        format!(" · {}", provider.zdr_label()),
        one_style(selected),
    );
    if !provider.fetched_at.trim().is_empty() {
        push_span(
            &mut key,
            format!(" · fetched {}", provider.fetched_at.trim()),
            one_style(selected),
        );
    }
    push_wrapped_line(built, &key, width, selected);
    let models = if provider.models.is_empty() {
        "no models listed in the record".to_string()
    } else {
        provider.models.join(", ")
    };
    push_wrapped(
        built,
        &format!("    models: {models}"),
        Role::Secondary,
        width,
    );
    for key in &provider.bot_keys {
        push_bot_key(built, key, width);
    }
}

fn push_bot_key(built: &mut Built, key: &ProviderKeyRow, width: usize) {
    let text = format!(
        "    bot {} · key {} · provider limit {} · enforced by {} · hutch cap {}",
        key.bot_id,
        key.key_ref,
        limit_label(key.provider_spend_limit_usd),
        if key.limit_enforced_by.trim().is_empty() {
            "not recorded"
        } else {
            key.limit_enforced_by.as_str()
        },
        limit_label(key.hutch_cap_usd)
    );
    push_wrapped(built, &text, Role::Secondary, width);
}

fn limit_label(value: Option<f64>) -> String {
    value
        .map(|amount| format!("${amount:.2}"))
        .unwrap_or_else(|| "not recorded".to_string())
}

fn push_routing(built: &mut Built, view: &crate::work::providers::ProvidersView, width: usize) {
    built.lines.push(Line::new());
    section(built, "CURRENT ROUTING · router.json", width);
    if view.router_bots.is_empty() {
        push_wrapped(
            built,
            "no bot routing entries recorded in router.json",
            Role::Secondary,
            width,
        );
    }
    for bot in &view.router_bots {
        let route = match (&bot.provider, &bot.model) {
            (Some(provider), Some(model)) => format!("{provider}/{model}"),
            (Some(provider), None) => format!("{provider}/not set"),
            (None, Some(model)) => format!("not set/{model}"),
            (None, None) => "not set".to_string(),
        };
        let zdr = match bot.zdr {
            Some(true) => "zdr true",
            Some(false) => "zdr false",
            None => "zdr not set",
        };
        push_wrapped(
            built,
            &format!(
                "bot {} → {route} · {zdr} · sticky {}",
                bot.bot_id, bot.sticky
            ),
            Role::Secondary,
            width,
        );
    }
    push_rules(built, view, width);
}

fn push_rules(built: &mut Built, view: &crate::work::providers::ProvidersView, width: usize) {
    if view.models.rules.is_empty() {
        push_wrapped(
            built,
            "no difficulty rules recorded in router.json",
            Role::Secondary,
            width,
        );
    }
    for rule in &view.models.rules {
        let target = match (&rule.provider, &rule.model) {
            (Some(provider), Some(model)) => format!("{provider}/{model}"),
            (Some(provider), None) => provider.clone(),
            (None, Some(model)) => model.clone(),
            (None, None) => "router".to_string(),
        };
        let mut text = format!("rule {} · {} → {target}", rule.difficulty, rule.tier);
        if !rule.reason.trim().is_empty() {
            text.push_str(&format!(" · {}", rule.reason.trim()));
        }
        push_wrapped(built, &text, Role::Secondary, width);
    }
    if !view.models.provider_order.is_empty() {
        push_wrapped(
            built,
            &format!("provider order: {}", view.models.provider_order.join(" → ")),
            Role::Secondary,
            width,
        );
    }
}

fn push_models(built: &mut Built, view: &crate::work::providers::ProvidersView, width: usize) {
    built.lines.push(Line::new());
    section(built, "AVAILABLE MODELS · live provider metadata", width);
    if view.models.choices.is_empty() {
        push_wrapped(
            built,
            "no models from live provider metadata; the client keeps no hand-set list",
            Role::Secondary,
            width,
        );
        return;
    }
    for (label, group) in view.models.groups() {
        push_wrapped(
            built,
            &format!("{label} · {} models", group.len()),
            Role::Primary,
            width,
        );
        for choice in group {
            push_model_line(built, choice, width);
        }
    }
}

fn push_model_line(built: &mut Built, choice: &ModelChoice, width: usize) {
    let marker = if choice.current { "✓ " } else { "  " };
    let text = format!(
        "  {marker}{} · tier {} · {} · {}",
        choice.label(),
        empty_or(choice.tier.as_str(), "tier not recorded"),
        context_label(choice.context_length),
        choice.price_label()
    );
    push_wrapped(built, &text, Role::Secondary, width);
}

fn context_label(context: Option<u64>) -> String {
    match context {
        Some(tokens) if tokens >= 1_000_000 => format!("ctx {:.1}M", tokens as f64 / 1_000_000.0),
        Some(tokens) if tokens >= 1_000 => format!("ctx {}k", tokens / 1_000),
        Some(tokens) => format!("ctx {tokens}"),
        None => "ctx unknown".to_string(),
    }
}

fn empty_or(value: &str, fallback: &str) -> String {
    if value.trim().is_empty() {
        fallback.to_string()
    } else {
        value.trim().to_string()
    }
}

fn push_actions(built: &mut Built, width: usize) {
    built.lines.push(Line::new());
    section(built, "CREDENTIAL ACTIONS · daemon", width);
    push_wrapped(
        built,
        "Test, remove, add or replace keys via the daemon; ZDR stays desktop-only.",
        Role::Secondary,
        width,
    );
    let chips = chips_line(
        width,
        &[
            ("n", "add/replace key"),
            ("t", "test key"),
            ("x", "remove key"),
            ("z", "ZDR (desktop)"),
        ],
        &[false, false, false, false],
    );
    built.lines.push(fit_line(&chips, width));
}

fn section(built: &mut Built, text: &str, width: usize) {
    built.lines.push(section_header(text, width));
}

fn push_wrapped(built: &mut Built, text: &str, role: Role, width: usize) {
    for line in wrap_text(text, width, Style::new().fg(role)) {
        built.lines.push(line);
    }
}

fn push_wrapped_line(built: &mut Built, line: &Line, width: usize, selected: bool) {
    for wrapped in wrap_spans(line, width) {
        let line = if selected {
            recolor(&wrapped, Style::new().fg(Role::Text).bg(Role::Selection))
        } else {
            recolor(&wrapped, Style::new().fg(Role::Secondary).bg(Role::Panel))
        };
        built.lines.push(line);
    }
}

fn recolor(line: &Line, base: Style) -> Line {
    let mut out = Vec::new();
    for span in line {
        let style = if span.style.bold { base.bold() } else { base };
        push_span(&mut out, span.text.clone(), style);
    }
    out
}

fn one_style(selected: bool) -> Style {
    if selected {
        Style::new().fg(Role::Text).bg(Role::Selection).bold()
    } else {
        Style::new().fg(Role::Secondary).bg(Role::Panel)
    }
}
