use crate::cell::{CellBuffer, Line, Style, draw_line, push_span};
use crate::theme::Role;
use crate::ui::components::fit_line;
use crate::work::feed::FeedVersion;

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_wide_body(
    buffer: &mut CellBuffer,
    x: usize,
    y: usize,
    width: usize,
    height: usize,
    content: &str,
    cursor: usize,
    content_focused: bool,
    versions: &[FeedVersion],
    version_selected: usize,
    versions_focused: bool,
) {
    let side_w = 24.min(width / 3);
    let main_w = width.saturating_sub(side_w + 2);
    draw_content(
        buffer,
        x,
        y,
        main_w,
        height,
        content,
        cursor,
        content_focused,
    );
    draw_versions(
        buffer,
        x + main_w + 2,
        y,
        side_w,
        height,
        versions,
        version_selected,
        versions_focused,
    );
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_narrow_body(
    buffer: &mut CellBuffer,
    x: usize,
    y: usize,
    width: usize,
    height: usize,
    content: &str,
    cursor: usize,
    content_focused: bool,
    versions: &[FeedVersion],
    version_selected: usize,
    versions_focused: bool,
) {
    let list_h = 4.min(height.saturating_sub(3));
    draw_content(
        buffer,
        x,
        y,
        width,
        height.saturating_sub(list_h + 1),
        content,
        cursor,
        content_focused,
    );
    draw_versions(
        buffer,
        x,
        y + height.saturating_sub(list_h),
        width,
        list_h,
        versions,
        version_selected,
        versions_focused,
    );
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_content(
    buffer: &mut CellBuffer,
    x: usize,
    y: usize,
    width: usize,
    height: usize,
    content: &str,
    cursor: usize,
    focused: bool,
) {
    if width < 6 || height == 0 {
        return;
    }
    let lines: Vec<&str> = content.split('\n').collect();
    let (cursor_line, cursor_col) = line_column(content, cursor);
    let gutter_w = lines.len().max(1).to_string().len().max(2);
    // Line number, one space, then the two-cell prompt: gutter + 3 columns.
    let text_w = width.saturating_sub(gutter_w + 3);
    // Every line scrolls together so the cursor column is always on screen.
    let scroll = (cursor_col + 1).saturating_sub(text_w);
    let start = cursor_line
        .saturating_sub(height / 2)
        .min(lines.len().saturating_sub(height));
    let bg = if focused {
        Role::Selection
    } else {
        Role::Panel
    };
    for (offset, text) in lines.iter().skip(start).take(height).enumerate() {
        let index = start + offset;
        let current = index == cursor_line && focused;
        let line = content_line(
            index + 1,
            text,
            gutter_w,
            text_w,
            scroll,
            current.then_some(cursor_col),
        );
        buffer.fill_rect(x, y + offset, width, 1, ' ', Style::new().bg(bg));
        draw_line(buffer, x, y + offset, &fit_line(&line, width), width);
    }
}

/// One editor row. `caret` is the cursor column on the current line, which is
/// drawn as a filled cell; `scroll` is how many columns the view is shifted.
fn content_line(
    line_no: usize,
    text: &str,
    gutter_w: usize,
    text_w: usize,
    scroll: usize,
    caret: Option<usize>,
) -> Line {
    let focused = caret.is_some();
    let bg = if focused {
        Role::Selection
    } else {
        Role::Panel
    };
    let number_color = if focused { Role::Text } else { Role::Tertiary };
    let mut line = Line::new();
    push_span(
        &mut line,
        format!("{line_no:>gutter_w$} "),
        Style::new().fg(number_color).bg(bg).bold(),
    );
    push_span(
        &mut line,
        if focused { "› " } else { "  " }.to_string(),
        Style::new().fg(Role::Primary).bg(bg).bold(),
    );
    let text_style = Style::new().fg(Role::Text).bg(bg);
    let visible: Vec<char> = text.chars().skip(scroll).take(text_w).collect();
    let Some(column) = caret else {
        push_span(&mut line, visible.iter().collect::<String>(), text_style);
        return line;
    };
    let at = column.saturating_sub(scroll).min(visible.len());
    push_span(
        &mut line,
        visible[..at].iter().collect::<String>(),
        text_style,
    );
    let under = visible.get(at).copied().unwrap_or(' ');
    push_span(
        &mut line,
        under.to_string(),
        Style::new().fg(Role::Ground).bg(Role::Primary).bold(),
    );
    if at < visible.len() {
        push_span(
            &mut line,
            visible[at + 1..].iter().collect::<String>(),
            text_style,
        );
    }
    line
}

#[allow(clippy::too_many_arguments)]
fn draw_versions(
    buffer: &mut CellBuffer,
    x: usize,
    y: usize,
    width: usize,
    height: usize,
    versions: &[FeedVersion],
    selected: usize,
    focused: bool,
) {
    if width < 8 || height == 0 {
        return;
    }
    draw_versions_heading(buffer, x, y, width);
    if height <= 1 {
        return;
    }
    let earlier: Vec<&FeedVersion> = versions.iter().skip(1).collect();
    if earlier.is_empty() {
        draw_versions_empty(buffer, x, y + 1, width);
        return;
    }
    let target = selected.min(earlier.len().saturating_sub(1));
    let start = (target + 1).saturating_sub(height - 1);
    for (offset, version) in earlier.iter().skip(start).take(height - 1).enumerate() {
        let active = focused && start + offset == target;
        let bg = if active { Role::Selection } else { Role::Panel };
        let line = version_line(version, active, width);
        buffer.fill_rect(x, y + 1 + offset, width, 1, ' ', Style::new().bg(bg));
        draw_line(buffer, x, y + 1 + offset, &fit_line(&line, width), width);
    }
}

fn draw_versions_heading(buffer: &mut CellBuffer, x: usize, y: usize, width: usize) {
    let mut heading = Line::new();
    push_span(
        &mut heading,
        "EARLIER VERSIONS",
        Style::new().fg(Role::Tertiary).bold(),
    );
    draw_line(buffer, x, y, &fit_line(&heading, width), width);
}

fn draw_versions_empty(buffer: &mut CellBuffer, x: usize, y: usize, width: usize) {
    let mut line = Line::new();
    push_span(
        &mut line,
        "No earlier versions saved yet.",
        Style::new().fg(Role::Secondary),
    );
    draw_line(buffer, x, y, &fit_line(&line, width), width);
}

fn version_line(version: &FeedVersion, active: bool, width: usize) -> Line {
    let bg = if active { Role::Selection } else { Role::Panel };
    let mut line = Line::new();
    push_span(
        &mut line,
        if active { "> " } else { "  " }.to_string(),
        Style::new().fg(Role::Primary).bg(bg).bold(),
    );
    let label: String = version
        .label_or_id()
        .chars()
        .take(width.saturating_sub(4))
        .collect();
    push_span(&mut line, label, Style::new().fg(Role::Text).bg(bg));
    line
}

fn line_column(content: &str, cursor: usize) -> (usize, usize) {
    let mut line = 0usize;
    let mut column = 0usize;
    for (index, ch) in content.chars().enumerate() {
        if index >= cursor {
            break;
        }
        if ch == '\n' {
            line += 1;
            column = 0;
        } else {
            column += 1;
        }
    }
    (line, column)
}
