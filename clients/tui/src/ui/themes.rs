use crate::app::App;
use crate::cell::{CellBuffer, Line, Style, draw_line, line_width, push_span};
use crate::theme::{Role, Theme};
use crate::ui::chrome::{reserve_footer, screen_frame};
use crate::ui::components::{PanelStyle, draw_panel, fit_line};
use crate::ui::t5_common::{draw_header, settings_tabs};
use crate::ui::themes_preview::draw_preview_body;

const HINTS: [(&str, &str); 7] = [
    ("j/k", "move"),
    ("enter", "apply & save"),
    ("/", "filter"),
    ("r", "reset"),
    ("1-5", "tabs"),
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
    let left_w = if inner_w >= 80 { 34 } else { 30 };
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
    let title_text = themes_title_text(app);
    push_span(
        &mut title,
        title_text,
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

fn themes_title_text(app: &App) -> String {
    if app.work.t6.themes_filtering {
        format!("FILTER > {}\u{258c}", app.work.t6.themes_filter)
    } else if !app.work.t6.themes_filter.is_empty() {
        format!("THEMES · {}", app.work.t6.themes_filter)
    } else {
        format!("THEMES · {}", app.themes.len())
    }
}

fn theme_row(theme: &Theme, selected: bool, active: bool, width: usize, unicode: bool) -> Line {
    let bg = if selected {
        Role::Selection
    } else {
        Role::Panel
    };
    let base = if selected {
        Style::new().fg(Role::Text).bg(bg).bold()
    } else {
        Style::new().fg(Role::Secondary).bg(bg)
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
    let swatch_w = 5usize;
    let tag_w = if tag.is_empty() { 0 } else { tag.len() + 1 };
    let used = line_width(&line);
    if used + swatch_w + tag_w < width {
        push_span(&mut line, " ".repeat(width - used - swatch_w - tag_w), base);
        let sq = if unicode { '■' } else { '#' };
        for role in [Role::Ground, Role::Primary, Role::Success, Role::Warning] {
            push_span(
                &mut line,
                sq.to_string(),
                Style::new().fg_rgb(theme.color(role)).bg(bg),
            );
        }
        if !tag.is_empty() {
            push_span(&mut line, format!(" {tag}"), base);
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
    draw_preview_body(
        buffer,
        theme,
        active,
        app.unicode,
        x + 1,
        y + 1,
        inner_w,
        inner_h,
    );
}
