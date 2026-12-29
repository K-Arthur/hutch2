use crate::app::App;
use crate::cell::{CellBuffer, Line, Style, draw_line, push_span};
use crate::theme::Role;
use crate::ui::components::{PanelStyle, centered_x, draw_panel, fit_line};
use crate::ui::text::chips_line;
use crate::work::state::FeedEditorField;

mod parts;
pub(crate) use parts::draw_content;
use parts::{draw_narrow_body, draw_wide_body};

#[allow(clippy::too_many_arguments)]
pub fn render(
    buffer: &mut CellBuffer,
    app: &App,
    width: usize,
    height: usize,
    content: &str,
    label: &str,
    cursor: usize,
    field: FeedEditorField,
    version_selected: usize,
    error: Option<&str>,
) {
    let box_w = width.saturating_sub(4).clamp(40, 104);
    let box_h = height.saturating_sub(2).clamp(10, 34);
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
    draw_title(buffer, x + 2, y + 1, inner_w, field);
    let footer_y = y + box_h - 2;
    let error_y = footer_y.saturating_sub(1);
    let body_y = y + 3;
    let body_h = error_y.saturating_sub(body_y + 1);
    if body_h >= 2 {
        draw_body(
            buffer,
            app,
            x + 2,
            body_y,
            inner_w,
            body_h,
            content,
            cursor,
            field,
            version_selected,
        );
        draw_label(
            buffer,
            app,
            x + 2,
            error_y.saturating_sub(1),
            inner_w,
            label,
            field,
        );
    }
    if let Some(error) = error {
        draw_error(buffer, x + 2, error_y, inner_w, error);
    }
    draw_footer(buffer, x + 2, footer_y, inner_w);
}

#[allow(clippy::too_many_arguments)]
fn draw_body(
    buffer: &mut CellBuffer,
    app: &App,
    x: usize,
    y: usize,
    width: usize,
    height: usize,
    content: &str,
    cursor: usize,
    field: FeedEditorField,
    version_selected: usize,
) {
    let versions = app
        .work
        .feed_instructions
        .as_ref()
        .map(|view| view.versions.as_slice())
        .unwrap_or(&[]);
    let content_focused = field == FeedEditorField::Content;
    let versions_focused = field == FeedEditorField::Versions;
    if width >= 58 {
        draw_wide_body(
            buffer,
            x,
            y,
            width,
            height,
            content,
            cursor,
            content_focused,
            versions,
            version_selected,
            versions_focused,
        );
        return;
    }
    draw_narrow_body(
        buffer,
        x,
        y,
        width,
        height,
        content,
        cursor,
        content_focused,
        versions,
        version_selected,
        versions_focused,
    );
}

fn draw_title(buffer: &mut CellBuffer, x: usize, y: usize, width: usize, field: FeedEditorField) {
    let mut line = Line::new();
    push_span(
        &mut line,
        "Feed instructions",
        Style::new().fg(Role::Text).bold(),
    );
    let field_name = match field {
        FeedEditorField::Content => "content",
        FeedEditorField::Label => "label",
        FeedEditorField::Versions => "earlier versions",
    };
    push_span(
        &mut line,
        format!(" · editing {field_name}"),
        Style::new().fg(Role::Primary),
    );
    draw_line(buffer, x, y, &fit_line(&line, width), width);
}

fn draw_label(
    buffer: &mut CellBuffer,
    app: &App,
    x: usize,
    y: usize,
    width: usize,
    label: &str,
    field: FeedEditorField,
) {
    let focused = field == FeedEditorField::Label;
    let mut line = Line::new();
    push_span(
        &mut line,
        "LABEL ",
        Style::new()
            .fg(if focused {
                Role::Primary
            } else {
                Role::Tertiary
            })
            .bold(),
    );
    let text = if label.trim().is_empty() {
        "optional · press tab to edit".to_string()
    } else {
        label.to_string()
    };
    push_span(
        &mut line,
        text,
        Style::new().fg(if focused { Role::Text } else { Role::Secondary }),
    );
    if focused {
        push_span(
            &mut line,
            if app.unicode { "▌" } else { "|" }.to_string(),
            Style::new().fg(Role::Focus).bold(),
        );
    }
    draw_line(buffer, x, y, &fit_line(&line, width), width);
}

fn draw_error(buffer: &mut CellBuffer, x: usize, y: usize, width: usize, error: &str) {
    let mut line = Line::new();
    push_span(&mut line, error.to_string(), Style::new().fg(Role::Warning));
    draw_line(buffer, x, y, &fit_line(&line, width), width);
}

fn draw_footer(buffer: &mut CellBuffer, x: usize, y: usize, width: usize) {
    let hints = [
        ("ctrl+s", "save"),
        ("tab", "field"),
        ("enter", "line/restore"),
        ("esc", "cancel"),
    ];
    let line = chips_line(width, &hints, &[false; 4]);
    draw_line(buffer, x, y, &fit_line(&line, width), width);
}
