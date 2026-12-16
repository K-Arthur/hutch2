use crate::cell::{Line, Style, push_span};
use crate::theme::Role;
use crate::ui::components::fit_line;

pub(crate) fn on_off(value: bool) -> &'static str {
    if value { "on" } else { "off" }
}

pub(crate) fn label_line(label: &str, right: &str, selected: bool, width: usize) -> Line {
    let base = row_style(selected, Role::Panel);
    let mut line = Line::new();
    push_span(&mut line, if selected { "> " } else { "  " }, base);
    push_span(&mut line, label.to_string(), base.bold());
    let used = crate::cell::line_width(&line);
    if used + 2 + right.chars().count() <= width {
        push_span(
            &mut line,
            " ".repeat(width - used - right.chars().count()),
            base,
        );
        push_span(&mut line, right, base);
    } else {
        push_span(&mut line, format!("  {right}"), base);
    }
    fit_line(&line, width)
}

pub(crate) fn row_style(selected: bool, panel: Role) -> Style {
    if selected {
        Style::new().fg(Role::Text).bg(Role::Selection).bold()
    } else {
        Style::new().fg(Role::Secondary).bg(panel)
    }
}

pub(crate) fn tint_selected(mut line: Line, selected: bool) -> Line {
    for span in &mut line {
        let fg = if selected { Role::Text } else { span.style.fg };
        let bg = if selected {
            Role::Selection
        } else {
            Role::Panel
        };
        let mut style = Style::new().fg(fg).bg(bg);
        if span.style.bold {
            style = style.bold();
        }
        span.style = style;
    }
    line
}
