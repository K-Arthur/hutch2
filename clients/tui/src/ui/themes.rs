use crate::app::App;
use crate::cell::{CellBuffer, Line, Style, draw_line, line_width, push_span, wrap_text};
use crate::theme::{Role, Theme};
use crate::ui::chrome::{reserve_footer, screen_frame};
use crate::ui::components::{PanelStyle, draw_panel, fit_line};
use crate::ui::t5_common::{draw_header, settings_tabs};

const HINTS: [(&str, &str); 5] = [
    ("j/k", "move"),
    ("enter", "apply & save"),
    ("1-4", "tabs"),
    ("ctrl+shift+t", "cycle"),
    ("esc", "back"),
];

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
        "Settings · Themes",
        "18 themes · applies live · saved locally",
        "18 colour-role tables. Enter applies and saves; ctrl+shift+t cycles from any screen. Contrast is measured, not eyeballed.",
    );
    let mut y = frame.y + header_h + 1;
    if y >= content_bottom || inner_w < 20 {
        return;
    }
    settings_tabs(buffer, app, inner_x, y, inner_w, 4);
    y += 2;
    if y >= content_bottom {
        return;
    }
    let content_h = content_bottom.saturating_sub(y);
    if content_h < 4 {
        return;
    }
    let left_w = if inner_w >= 80 { 32 } else { 30 };
    let right_w = inner_w.saturating_sub(left_w + 2);
    draw_theme_list(buffer, app, inner_x, y, left_w, content_h);
    if right_w >= 20 {
        draw_preview(buffer, app, inner_x + left_w + 2, y, right_w, content_h);
    }
}

fn draw_theme_list(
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
    if inner_h == 0 {
        return;
    }
    let mut title = Line::new();
    push_span(
        &mut title,
        format!("THEMES · {}", app.themes.len()),
        Style::new().fg(Role::Tertiary).bold(),
    );
    draw_line(buffer, x + 1, y + 1, &fit_line(&title, inner_w), inner_w);
    let visible = inner_h.saturating_sub(1);
    let selected = app
        .work
        .themes_selected
        .min(app.themes.len().saturating_sub(1));
    let start = selected.saturating_sub(visible.saturating_sub(1));
    for (offset, (index, theme)) in app
        .themes
        .iter()
        .enumerate()
        .skip(start)
        .take(visible)
        .enumerate()
    {
        let line = theme_row(
            theme,
            index == selected,
            index == app.theme_index,
            inner_w,
            app.unicode,
        );
        draw_line(
            buffer,
            x + 1,
            y + 2 + offset,
            &fit_line(&line, inner_w),
            inner_w,
        );
    }
}

fn theme_row(theme: &Theme, selected: bool, active: bool, width: usize, unicode: bool) -> Line {
    let base = if selected {
        Style::new().fg(Role::Text).bg(Role::Selection).bold()
    } else {
        Style::new().fg(Role::Secondary).bg(Role::Panel)
    };
    let mut line = Line::new();
    push_span(&mut line, if selected { "> " } else { "  " }, base);
    push_span(
        &mut line,
        if active {
            if unicode { "● " } else { "* " }
        } else if unicode {
            "○ "
        } else {
            ". "
        },
        base,
    );
    push_span(&mut line, theme.name.to_string(), base);
    let tag = if active {
        "active"
    } else if selected {
        "preview"
    } else {
        ""
    };
    if !tag.is_empty() {
        let used = line_width(&line);
        if used + 1 + tag.len() <= width {
            push_span(&mut line, " ".repeat(width - used - tag.len()), base);
            push_span(&mut line, tag, base);
        }
    }
    line
}

fn draw_preview(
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
    let selected = app
        .work
        .themes_selected
        .min(app.themes.len().saturating_sub(1));
    let Some(theme) = app.themes.get(selected) else {
        return;
    };
    let active = selected == app.theme_index;
    let lines = preview_lines(theme, active, app.unicode, inner_w, inner_h);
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

fn preview_lines(
    theme: &Theme,
    active: bool,
    unicode: bool,
    width: usize,
    max_h: usize,
) -> Vec<Line> {
    let mut lines = Vec::new();
    let mut header = Line::new();
    push_span(
        &mut header,
        if active {
            "LIVE PREVIEW · "
        } else {
            "PREVIEW · "
        },
        Style::new().fg(Role::Tertiary).bold(),
    );
    push_span(
        &mut header,
        theme.name.to_string(),
        Style::new().fg(Role::Text).bold(),
    );
    if !active {
        push_span(
            &mut header,
            " · enter applies",
            Style::new().fg(Role::Secondary),
        );
    }
    lines.extend(crate::cell::wrap_spans(&header, width));
    push_contrast(&mut lines, theme, unicode, width);
    push_role_values(&mut lines, theme, width, max_h);
    push_preview_sample(&mut lines, unicode, width, max_h);
    lines
}

fn push_contrast(lines: &mut Vec<Line>, theme: &Theme, unicode: bool, width: usize) {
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
    lines.extend(wrap_text(&text, width, Style::new().fg(Role::Secondary)));
}

fn push_role_values(lines: &mut Vec<Line>, theme: &Theme, width: usize, max_h: usize) {
    if lines.len() + 2 > max_h {
        return;
    }
    let mut heading = Line::new();
    push_span(
        &mut heading,
        "SEMANTIC TOKEN ROLES",
        Style::new().fg(Role::Tertiary).bold(),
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
        let mut line = Line::new();
        for (index, (role, name)) in pair.iter().enumerate() {
            if index > 0 {
                push_span(&mut line, " · ", Style::new().fg(Role::Tertiary));
            }
            push_span(
                &mut line,
                format!("{name} "),
                Style::new().fg(Role::Secondary),
            );
            push_span(
                &mut line,
                theme.color(*role).to_string(),
                Style::new().fg(Role::Text),
            );
        }
        lines.push(fit_line(&line, width));
    }
}

fn push_preview_sample(lines: &mut Vec<Line>, unicode: bool, width: usize, max_h: usize) {
    let samples = [
        (
            if unicode {
                "hutch · main  ● working 3/5 · posture ask"
            } else {
                "hutch · main  * working 3/5 · posture ask"
            },
            Role::Primary,
            true,
        ),
        ("Grouped November receipts by vendor.", Role::Text, false),
        (
            if unicode {
                "● file.read · receipts-nov.pdf   running · 1.2s"
            } else {
                "* file.read · receipts-nov.pdf   running · 1.2s"
            },
            Role::Success,
            false,
        ),
        (
            if unicode {
                "◐ WAITING ON YOU · delete duplicate.pdf   a approve · d deny"
            } else {
                "~ WAITING ON YOU · delete duplicate.pdf   a approve · d deny"
            },
            Role::Warning,
            false,
        ),
    ];
    for (text, role, bold) in samples {
        if lines.len() >= max_h {
            return;
        }
        let style = if bold {
            Style::new().fg(role).bold()
        } else {
            Style::new().fg(role)
        };
        lines.extend(wrap_text(text, width, style));
    }
}
