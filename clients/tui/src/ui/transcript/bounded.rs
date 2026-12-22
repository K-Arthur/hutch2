use crate::cell::{Line, Style, push_span};

fn clean_char(ch: char) -> char {
    if ch == '\t' || ch.is_control() {
        ' '
    } else {
        ch
    }
}

fn chars_line(chars: &[(char, Style)]) -> Line {
    let mut line = Line::new();
    let mut buffer = String::new();
    let mut current: Option<Style> = None;
    for (ch, style) in chars {
        if current != Some(*style) {
            if let Some(previous) = current {
                push_span(&mut line, std::mem::take(&mut buffer), previous);
            }
            current = Some(*style);
        }
        buffer.push(*ch);
    }
    if let Some(previous) = current {
        push_span(&mut line, buffer, previous);
    }
    line
}

/// Wraps like `wrap_text` but stops once `max_lines` lines are emitted.
pub(super) fn wrap_text_bounded(
    text: &str,
    width: usize,
    style: Style,
    max_lines: usize,
) -> (Vec<Line>, bool) {
    let width = width.max(1);
    let mut out = Vec::new();
    for paragraph in text.split('\n') {
        if paragraph.is_empty() {
            continue;
        }
        let mut buffer: Vec<(char, Style)> = Vec::new();
        for ch in paragraph.chars() {
            buffer.push((clean_char(ch), style));
            while buffer.len() > width {
                if out.len() >= max_lines {
                    return (out, true);
                }
                let split = buffer[..width]
                    .iter()
                    .rposition(|(ch, _)| *ch == ' ')
                    .filter(|space| *space > 0)
                    .unwrap_or(width);
                out.push(chars_line(&buffer[..split]));
                let mut consume = split;
                if buffer.get(consume).is_some_and(|(ch, _)| *ch == ' ') {
                    consume += 1;
                }
                buffer.drain(..consume);
            }
        }
        if !buffer.is_empty() {
            if out.len() >= max_lines {
                return (out, true);
            }
            out.push(chars_line(&buffer));
        }
    }
    if out.is_empty() {
        out.push(Line::new());
    }
    (out, false)
}

/// The first `max_chars` of `text.split_whitespace().collect().join(" ")`.
pub(super) fn flatten_preview(text: &str, max_chars: usize) -> String {
    let mut out = String::new();
    let mut used = 0usize;
    for word in text.split_whitespace() {
        if !out.is_empty() {
            if used >= max_chars {
                break;
            }
            out.push(' ');
            used += 1;
        }
        for ch in word.chars() {
            if used >= max_chars {
                return out;
            }
            out.push(ch);
            used += 1;
        }
    }
    out
}
