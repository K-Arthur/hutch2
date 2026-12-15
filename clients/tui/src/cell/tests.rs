use super::*;
use crate::theme::themes;

#[test]
fn writes_clip_at_the_edges_and_sanitize_controls() {
    let mut buffer = CellBuffer::new(5, 2, Style::new());
    let end = buffer.put_text(4, 0, "abcdef", Style::new(), 10);
    assert_eq!(end, 5);
    assert_eq!(buffer.put_text(0, 1, "a\x1bb", Style::new(), 5), 3);
    assert_eq!(buffer.get(1, 1).map(|cell| cell.ch), Some(' '));
    assert_eq!(buffer.get(2, 1).map(|cell| cell.ch), Some('b'));
    assert_eq!(buffer.lines()[0], "    a");
}

#[test]
fn wraps_words_and_hard_breaks() {
    let lines = wrap_text("one two three", 7, Style::new());
    assert_eq!(
        lines.iter().map(|line| line_text(line)).collect::<Vec<_>>(),
        vec!["one", "two", "three"]
    );
    let lines = wrap_text("abcdefgh", 3, Style::new());
    assert_eq!(
        lines.iter().map(|line| line_text(line)).collect::<Vec<_>>(),
        vec!["abc", "def", "gh"]
    );
}

#[test]
fn wraps_spans_preserving_style_runs() {
    let style = Style::new().fg(Role::Primary);
    let lines = wrap_spans(&[Span::new("ab", Style::new()), Span::new("cd", style)], 2);
    assert_eq!(lines.len(), 2);
    assert_eq!(line_text(&lines[0]), "ab");
    assert_eq!(line_text(&lines[1]), "cd");
    assert_eq!(lines[1][0].style.fg, Role::Primary);
}

#[test]
fn diff_skips_unchanged_rows() {
    let theme = themes().remove(0);
    let mut previous = CellBuffer::new(4, 2, Style::new());
    let mut next = CellBuffer::new(4, 2, Style::new());
    let mut out = Vec::new();
    render_diff(&mut previous, &next, &mut out, &theme).expect("render");
    assert!(out.is_empty());
    next.set(0, 1, 'x', Style::new());
    render_diff(&mut previous, &next, &mut out, &theme).expect("render");
    let text = String::from_utf8(out).expect("utf8");
    assert!(text.contains("2;1H"));
    assert!(!text.contains("1;1H"));
}
