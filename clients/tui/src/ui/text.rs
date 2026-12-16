use crate::cell::{Line, Style, line_width, push_span, wrap_spans, wrap_text};
use crate::theme::Role;

pub fn wrap_line(line: &Line, width: usize) -> Vec<Line> {
    wrap_spans(line, width)
}

pub fn push_wrapped(lines: &mut Vec<Line>, text: &str, style: Style, width: usize) {
    let mut wrapped = wrap_text(text, width, style);
    if wrapped.is_empty() {
        wrapped.push(Line::new());
    }
    lines.extend(wrapped);
}

pub fn push_kv(lines: &mut Vec<Line>, key: &str, value: &str, width: usize) {
    let mut line = Line::new();
    push_span(
        &mut line,
        format!("{key}: "),
        Style::new().fg(Role::Secondary).bold(),
    );
    push_span(&mut line, value.to_string(), Style::new().fg(Role::Text));
    let mut wrapped = wrap_spans(&line, width);
    if wrapped.is_empty() {
        wrapped.push(Line::new());
    }
    lines.extend(wrapped);
}

pub fn push_heading(lines: &mut Vec<Line>, text: &str, width: usize) {
    push_wrapped(lines, text, Style::new().fg(Role::Text).bold(), width);
}

pub fn chips_line(width: usize, hints: &[(&str, &str)], warning_flags: &[bool]) -> Line {
    let mut line = Line::new();
    let mut used = 0usize;
    for (index, (key, label)) in hints.iter().enumerate() {
        let item_width = key.chars().count() + 1 + label.chars().count();
        let gap = if index == 0 { 0 } else { 2 };
        if used + gap + item_width > width {
            break;
        }
        if gap > 0 {
            push_span(&mut line, " ".repeat(gap), Style::default());
        }
        let warning = warning_flags.get(index).copied().unwrap_or(false);
        let key_style = if warning {
            Style::new().fg(Role::Warning).bg(Role::Raised).bold()
        } else {
            Style::new().fg(Role::Text).bg(Role::Raised).bold()
        };
        push_span(&mut line, *key, key_style);
        push_span(
            &mut line,
            format!(" {label}"),
            Style::new().fg(if warning {
                Role::Warning
            } else {
                Role::Secondary
            }),
        );
        used += gap + item_width;
    }
    line
}

pub fn push_chip(line: &mut Line, key: &str, label: &str) {
    push_span(
        line,
        key.to_string(),
        Style::new().fg(Role::Text).bg(Role::Raised).bold(),
    );
    push_span(line, format!(" {label}"), Style::new().fg(Role::Secondary));
}

pub fn fit_to(line: &Line, width: usize) -> Line {
    if line_width(line) <= width {
        return line.clone();
    }
    crate::ui::components::fit_line(line, width)
}
