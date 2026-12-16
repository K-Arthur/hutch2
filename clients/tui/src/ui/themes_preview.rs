use crate::cell::{CellBuffer, Line, Style, draw_line, push_span, wrap_text};
use crate::theme::{Rgb, Role, Theme};
use crate::ui::components::fit_line;

#[allow(clippy::too_many_arguments)]
pub fn draw_preview_body(
    buffer: &mut CellBuffer,
    theme: &Theme,
    active: bool,
    unicode: bool,
    x: usize,
    y: usize,
    width: usize,
    height: usize,
) {
    let ground = theme.color(Role::Ground);
    let panel = theme.color(Role::Panel);
    buffer.fill_rect(x, y, width, height, ' ', Style::new().bg_rgb(ground));
    let lines = preview_lines(theme, active, unicode, width, height);
    for (offset, line) in lines.iter().take(height).enumerate() {
        let fitted = fit_line(line, width);
        draw_line(buffer, x, y + offset, &fitted, width);
    }
    let _ = panel;
}

fn preview_lines(
    theme: &Theme,
    active: bool,
    unicode: bool,
    width: usize,
    max_h: usize,
) -> Vec<Line> {
    let ground = theme.color(Role::Ground);
    let mut lines = Vec::new();
    let mut header = Line::new();
    push_span(
        &mut header,
        if active {
            "LIVE PREVIEW · "
        } else {
            "PREVIEW · "
        },
        Style::new()
            .fg_rgb(theme.color(Role::Tertiary))
            .bg_rgb(ground)
            .bold(),
    );
    push_span(
        &mut header,
        theme.name.to_string(),
        Style::new()
            .fg_rgb(theme.color(Role::Text))
            .bg_rgb(ground)
            .bold(),
    );
    if !active {
        push_span(
            &mut header,
            " · enter applies",
            Style::new()
                .fg_rgb(theme.color(Role::Secondary))
                .bg_rgb(ground),
        );
    }
    lines.extend(crate::cell::wrap_spans(&header, width));
    push_contrast(&mut lines, theme, unicode, width);
    push_preview_sample(&mut lines, theme, unicode, width, max_h);
    push_role_values(&mut lines, theme, width, max_h);
    lines
}

fn push_contrast(lines: &mut Vec<Line>, theme: &Theme, unicode: bool, width: usize) {
    let ground = theme.color(Role::Ground);
    let verdict = if theme.passes_contrast_bar() && unicode {
        "AA ✓"
    } else if theme.passes_contrast_bar() {
        "AA ok"
    } else {
        "LOW CONTRAST"
    };
    let text = format!(
        "{} · {} · contrast text {:.2} · secondary {:.2} · tertiary {:.2} · {verdict}",
        theme.appearance(),
        theme.name,
        theme.contrast_ratio(Role::Text, Role::Ground),
        theme.contrast_ratio(Role::Secondary, Role::Ground),
        theme.contrast_ratio(Role::Tertiary, Role::Ground),
    );
    lines.extend(wrap_text(
        &text,
        width,
        Style::new()
            .fg_rgb(theme.color(Role::Secondary))
            .bg_rgb(ground),
    ));
}

fn push_preview_sample(
    lines: &mut Vec<Line>,
    theme: &Theme,
    unicode: bool,
    width: usize,
    max_h: usize,
) {
    let panel = theme.color(Role::Panel);
    let ground = theme.color(Role::Ground);
    let samples = [
        (
            if unicode {
                "hutch · main  ● working 3/5 · posture ask"
            } else {
                "hutch · main  * working 3/5 · posture ask"
            },
            Role::Primary,
            panel,
            true,
        ),
        (
            "Grouped November receipts by vendor.",
            Role::Text,
            ground,
            false,
        ),
        (
            if unicode {
                "● file.read · receipts-nov.pdf   running · 1.2s"
            } else {
                "* file.read · receipts-nov.pdf   running · 1.2s"
            },
            Role::Success,
            panel,
            false,
        ),
        (
            if unicode {
                "◐ WAITING ON YOU · delete duplicate.pdf   a approve · d deny"
            } else {
                "~ WAITING ON YOU · delete duplicate.pdf   a approve · d deny"
            },
            Role::Warning,
            panel,
            false,
        ),
    ];
    for (text, role, bg, bold) in samples {
        if lines.len() >= max_h {
            return;
        }
        let mut style = Style::new().fg_rgb(theme.color(role)).bg_rgb(bg);
        if bold {
            style = style.bold();
        }
        lines.extend(wrap_text(text, width, style));
    }
}

fn push_role_values(lines: &mut Vec<Line>, theme: &Theme, width: usize, max_h: usize) {
    if lines.len() + 2 > max_h {
        return;
    }
    let ground = theme.color(Role::Ground);
    let mut heading = Line::new();
    push_span(
        &mut heading,
        "SEMANTIC TOKEN ROLES",
        Style::new()
            .fg_rgb(theme.color(Role::Tertiary))
            .bg_rgb(ground)
            .bold(),
    );
    lines.push(fit_line(&heading, width));
    let roles = [
        (Role::Ground, "ground"),
        (Role::Panel, "panel"),
        (Role::Raised, "raised"),
        (Role::Text, "text"),
        (Role::Primary, "primary"),
        (Role::Success, "success"),
        (Role::Warning, "warning"),
        (Role::Error, "error"),
    ];
    for pair in roles.chunks(2) {
        if lines.len() >= max_h {
            break;
        }
        lines.push(role_pair_line(pair, theme, ground, width));
    }
}

fn role_pair_line(pair: &[(Role, &str)], theme: &Theme, ground: Rgb, width: usize) -> Line {
    let mut line = Line::new();
    for (index, (role, name)) in pair.iter().enumerate() {
        if index > 0 {
            push_span(
                &mut line,
                " · ",
                Style::new()
                    .fg_rgb(theme.color(Role::Tertiary))
                    .bg_rgb(ground),
            );
        }
        push_span(
            &mut line,
            "■ ",
            Style::new().fg_rgb(theme.color(*role)).bg_rgb(ground),
        );
        push_span(
            &mut line,
            format!("{name} "),
            Style::new()
                .fg_rgb(theme.color(Role::Secondary))
                .bg_rgb(ground),
        );
        push_span(
            &mut line,
            theme.color(*role).to_string(),
            Style::new().fg_rgb(theme.color(Role::Text)).bg_rgb(ground),
        );
    }
    fit_line(&line, width)
}
