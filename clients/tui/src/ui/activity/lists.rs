use super::*;
use crate::work::activity::{ActivityEntry, ActivityTone};
use crate::work::time::short_time;

pub(super) fn activity_lines(
    app: &App,
    entries: &[ActivityEntry],
    selected: usize,
    focused: bool,
    width: usize,
) -> Vec<Line> {
    let mut lines = Vec::new();
    for (index, entry) in entries.iter().enumerate() {
        let is_selected = focused && index == selected;
        let style = if is_selected {
            Style::new().fg(Role::Text).bg(Role::Selection).bold()
        } else {
            Style::new().fg(Role::Text)
        };
        let mut first = Line::new();
        push_span(
            &mut first,
            if is_selected { "> " } else { "  " },
            Style::new().fg(Role::Primary).bold(),
        );
        let glyph = tone_glyph(app, entry.tone);
        push_span(
            &mut first,
            format!("{glyph} "),
            Style::new().fg(tone_role(entry.tone)).bold(),
        );
        push_span(
            &mut first,
            format!("{} ", short_time(&entry.at)),
            Style::new().fg(Role::Tertiary),
        );
        push_span(&mut first, entry.text.clone(), style);
        lines.push(fit_line(&first, width));
        let mut second = Line::new();
        push_span(&mut second, "    ", Style::new().fg(Role::Tertiary));
        push_span(
            &mut second,
            format!("{} · {}", entry.kind, entry.trace),
            Style::new().fg(Role::Tertiary),
        );
        lines.push(fit_line(&second, width));
    }
    lines
}

fn tone_glyph(app: &App, tone: ActivityTone) -> char {
    match tone {
        ActivityTone::Good => run_glyph("completed", app.unicode),
        ActivityTone::Warn => daemon_glyph("waiting_approval", app.unicode),
        ActivityTone::Bad => run_glyph("failed", app.unicode),
        ActivityTone::Neutral => run_glyph("cancelled", app.unicode),
        ActivityTone::Info => {
            if app.unicode {
                '·'
            } else {
                '.'
            }
        }
    }
}

fn tone_role(tone: ActivityTone) -> Role {
    match tone {
        ActivityTone::Good => Role::Success,
        ActivityTone::Warn => Role::Warning,
        ActivityTone::Bad => Role::Error,
        ActivityTone::Neutral | ActivityTone::Info => Role::Secondary,
    }
}

pub(super) fn rule_lines(
    app: &App,
    selected: usize,
    focused: bool,
    width: usize,
    confirm: Option<&str>,
) -> Vec<Line> {
    let mut lines = Vec::new();
    for (index, rule) in app.work.rules.iter().enumerate() {
        let is_selected = focused && index == selected;
        lines.extend(rule_rows(app, rule, is_selected, width, confirm));
    }
    lines
}

fn rule_rows(
    app: &App,
    rule: &crate::work::rules::StandingRule,
    is_selected: bool,
    width: usize,
    confirm: Option<&str>,
) -> Vec<Line> {
    let mut lines = vec![rule_first_line(app, rule, is_selected, width)];
    let mut second = Line::new();
    push_span(&mut second, "  ", Style::new().fg(Role::Tertiary));
    push_span(
        &mut second,
        format!(
            "{} · {} · {} use(s) used",
            rule.detail_label(),
            rule.uses_label(),
            rule.uses_used
        ),
        Style::new().fg(Role::Secondary),
    );
    lines.push(fit_line(&second, width));
    lines.push(fit_line(
        &revoke_confirm_line(rule.id.as_str(), confirm),
        width,
    ));
    lines
}

fn rule_first_line(
    app: &App,
    rule: &crate::work::rules::StandingRule,
    is_selected: bool,
    width: usize,
) -> Line {
    let glyph = match rule.state.as_str() {
        "active" => run_glyph("completed", app.unicode),
        "revoked" => run_glyph("failed", app.unicode),
        "expired" => run_glyph("interrupted", app.unicode),
        _ => run_glyph("cancelled", app.unicode),
    };
    let role = if rule.state == "active" {
        Role::Success
    } else {
        Role::Secondary
    };
    let mut first = Line::new();
    push_span(
        &mut first,
        if is_selected { "> " } else { "  " },
        Style::new().fg(Role::Primary).bold(),
    );
    push_span(
        &mut first,
        format!("{glyph} "),
        Style::new().fg(role).bold(),
    );
    push_span(&mut first, rule.scope_label(), Style::new().fg(Role::Text));
    push_span(
        &mut first,
        format!(" · {} · rule {}", rule.state_word(), short_id(&rule.id)),
        Style::new().fg(Role::Secondary),
    );
    if rule.state == "active" {
        push_span(
            &mut first,
            "  x revoke".to_string(),
            Style::new().fg(Role::Text).bg(Role::Raised).bold(),
        );
        push_span(&mut first, " revoke", Style::new().fg(Role::Secondary));
    }
    fit_line(&first, width)
}

fn revoke_confirm_line(rule_id: &str, confirm: Option<&str>) -> Line {
    let mut third = Line::new();
    if confirm != Some(rule_id) {
        return third;
    }
    push_span(
        &mut third,
        "  revoke this rule now? ",
        Style::new().fg(Role::Warning).bold(),
    );
    push_span(
        &mut third,
        "y",
        Style::new().fg(Role::Text).bg(Role::Raised).bold(),
    );
    push_span(&mut third, " confirm · ", Style::new().fg(Role::Secondary));
    push_span(
        &mut third,
        "esc",
        Style::new().fg(Role::Text).bg(Role::Raised).bold(),
    );
    push_span(&mut third, " cancel", Style::new().fg(Role::Secondary));
    third
}
