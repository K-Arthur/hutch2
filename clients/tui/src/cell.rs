use std::io::{self, Write};

use crate::theme::{Rgb, Role, Theme};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Style {
    pub fg: Role,
    pub bg: Role,
    pub bold: bool,
    pub fg_rgb: Option<Rgb>,
    pub bg_rgb: Option<Rgb>,
}

impl Style {
    pub const fn new() -> Self {
        Self {
            fg: Role::Text,
            bg: Role::Ground,
            bold: false,
            fg_rgb: None,
            bg_rgb: None,
        }
    }

    pub const fn fg(mut self, role: Role) -> Self {
        self.fg = role;
        self
    }

    pub const fn bg(mut self, role: Role) -> Self {
        self.bg = role;
        self
    }

    pub const fn bold(mut self) -> Self {
        self.bold = true;
        self
    }

    pub const fn bold_if(mut self, on: bool) -> Self {
        self.bold = on;
        self
    }

    pub const fn fg_rgb(mut self, rgb: Rgb) -> Self {
        self.fg_rgb = Some(rgb);
        self
    }

    pub const fn bg_rgb(mut self, rgb: Rgb) -> Self {
        self.bg_rgb = Some(rgb);
        self
    }
}

impl Default for Style {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell {
    pub ch: char,
    pub style: Style,
}

impl Cell {
    fn blank(style: Style) -> Self {
        Self { ch: ' ', style }
    }
}

#[derive(Clone, Debug)]
pub struct CellBuffer {
    pub width: usize,
    pub height: usize,
    pub cells: Vec<Cell>,
}

impl CellBuffer {
    pub fn new(width: usize, height: usize, style: Style) -> Self {
        Self {
            width,
            height,
            cells: vec![Cell::blank(style); width * height],
        }
    }

    pub fn clear(&mut self, style: Style) {
        self.cells.fill(Cell::blank(style));
    }

    pub fn set(&mut self, x: usize, y: usize, ch: char, style: Style) {
        if x < self.width
            && y < self.height
            && let Some(cell) = self.cells.get_mut(y * self.width + x)
        {
            *cell = Cell { ch, style };
        }
    }

    pub fn get(&self, x: usize, y: usize) -> Option<&Cell> {
        if x < self.width && y < self.height {
            self.cells.get(y * self.width + x)
        } else {
            None
        }
    }

    pub fn put_text(
        &mut self,
        x: usize,
        y: usize,
        text: &str,
        style: Style,
        max_width: usize,
    ) -> usize {
        let mut cursor = x;
        let end = x.saturating_add(max_width);
        for ch in text.chars() {
            if cursor >= end || cursor >= self.width {
                break;
            }
            if ch == '\n' {
                break;
            }
            let clean = clean_char(ch);
            self.set(cursor, y, clean, style);
            cursor += 1;
        }
        cursor
    }

    pub fn fill_rect(
        &mut self,
        x: usize,
        y: usize,
        width: usize,
        height: usize,
        ch: char,
        style: Style,
    ) {
        for row in y..y.saturating_add(height) {
            for col in x..x.saturating_add(width) {
                self.set(col, row, ch, style);
            }
        }
    }

    pub fn draw_box(
        &mut self,
        x: usize,
        y: usize,
        width: usize,
        height: usize,
        style: Style,
        unicode: bool,
    ) {
        if width < 2 || height < 2 {
            return;
        }
        let (tl, tr, bl, br, h, v) = if unicode {
            (
                '\u{250c}', '\u{2510}', '\u{2514}', '\u{2518}', '\u{2500}', '\u{2502}',
            )
        } else {
            ('+', '+', '+', '+', '-', '|')
        };
        self.set(x, y, tl, style);
        self.set(x + width - 1, y, tr, style);
        self.set(x, y + height - 1, bl, style);
        self.set(x + width - 1, y + height - 1, br, style);
        for col in x + 1..x + width - 1 {
            self.set(col, y, h, style);
            self.set(col, y + height - 1, h, style);
        }
        for row in y + 1..y + height - 1 {
            self.set(x, row, v, style);
            self.set(x + width - 1, row, v, style);
        }
    }

    pub fn lines(&self) -> Vec<String> {
        (0..self.height)
            .map(|row| {
                (0..self.width)
                    .map(|col| self.cells[row * self.width + col].ch)
                    .collect()
            })
            .collect()
    }
}

fn clean_char(ch: char) -> char {
    if ch == '\t' || ch.is_control() {
        ' '
    } else {
        ch
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub text: String,
    pub style: Style,
}

impl Span {
    pub fn new(text: impl Into<String>, style: Style) -> Self {
        Self {
            text: text.into(),
            style,
        }
    }
}

pub type Line = Vec<Span>;

pub fn push_span(line: &mut Line, text: impl Into<String>, style: Style) {
    let text = text.into();
    if text.is_empty() {
        return;
    }
    if let Some(last) = line.last_mut()
        && last.style == style
    {
        last.text.push_str(&text);
        return;
    }
    line.push(Span::new(text, style));
}

pub fn line_text(line: &[Span]) -> String {
    line.iter().map(|span| span.text.as_str()).collect()
}

pub fn line_width(line: &[Span]) -> usize {
    line.iter().map(|span| span.text.chars().count()).sum()
}

pub fn wrap_text(text: &str, width: usize, style: Style) -> Vec<Line> {
    wrap_spans(&[Span::new(text, style)], width)
}

pub fn wrap_spans(spans: &[Span], width: usize) -> Vec<Line> {
    let width = width.max(1);
    let mut paragraphs: Vec<Vec<(char, Style)>> = vec![Vec::new()];
    for span in spans {
        for ch in span.text.chars() {
            if ch == '\n' {
                paragraphs.push(Vec::new());
            } else {
                if let Some(paragraph) = paragraphs.last_mut() {
                    paragraph.push((clean_char(ch), span.style));
                }
            }
        }
    }
    let mut out = Vec::new();
    for paragraph in paragraphs {
        wrap_paragraph(&paragraph, width, &mut out);
    }
    if out.is_empty() {
        out.push(Vec::new());
    }
    out
}

fn wrap_paragraph(chars: &[(char, Style)], width: usize, out: &mut Vec<Line>) {
    let mut rest = chars;
    while !rest.is_empty() {
        if rest.len() <= width {
            out.push(span_row(rest));
            break;
        }
        let mut split = width;
        if let Some(space) = rest[..width].iter().rposition(|(ch, _)| *ch == ' ')
            && space > 0
        {
            split = space;
        }
        out.push(span_row(&rest[..split]));
        let mut next = split;
        if rest.get(next).is_some_and(|(ch, _)| *ch == ' ') {
            next += 1;
        }
        rest = &rest[next..];
    }
}

fn span_row(chars: &[(char, Style)]) -> Line {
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

pub fn draw_line(buffer: &mut CellBuffer, x: usize, y: usize, line: &[Span], max_width: usize) {
    let mut cursor = x;
    let end = x.saturating_add(max_width).min(buffer.width);
    for span in line {
        for ch in span.text.chars() {
            if cursor >= end {
                return;
            }
            buffer.set(cursor, y, clean_char(ch), span.style);
            cursor += 1;
        }
    }
}

pub fn render_diff(
    previous: &mut CellBuffer,
    next: &CellBuffer,
    out: &mut impl Write,
    theme: &Theme,
) -> io::Result<()> {
    render_diff_mode(previous, next, out, theme, true, false)
}

pub fn render_diff_mode(
    previous: &mut CellBuffer,
    next: &CellBuffer,
    out: &mut impl Write,
    theme: &Theme,
    color: bool,
    force: bool,
) -> io::Result<()> {
    if previous.width != next.width || previous.height != next.height {
        *previous = CellBuffer::new(next.width, next.height, Style::new());
        out.write_all(b"\x1b[2J")?;
    }
    let mut output = String::new();
    for row in 0..next.height {
        let start = row * next.width;
        let end = start + next.width;
        if !force && previous.cells[start..end] == next.cells[start..end] {
            continue;
        }
        append_row(&mut output, row, &next.cells[start..end], theme, color);
    }
    if !output.is_empty() {
        out.write_all(output.as_bytes())?;
        out.flush()?;
    }
    previous.cells.copy_from_slice(&next.cells);
    previous.width = next.width;
    previous.height = next.height;
    Ok(())
}

fn append_row(output: &mut String, row: usize, cells: &[Cell], theme: &Theme, color: bool) {
    use std::fmt::Write as _;
    let _ = write!(output, "\x1b[{};1H\x1b[0m", row + 1);
    let mut active: Option<Style> = None;
    for cell in cells {
        if active != Some(cell.style) {
            output.push_str("\x1b[0m");
            if color {
                let fg = cell
                    .style
                    .fg_rgb
                    .unwrap_or_else(|| theme.color(cell.style.fg));
                let bg = cell
                    .style
                    .bg_rgb
                    .unwrap_or_else(|| theme.color(cell.style.bg));
                let _ = write!(
                    output,
                    "\x1b[38;2;{};{};{}m\x1b[48;2;{};{};{}m",
                    fg.r, fg.g, fg.b, bg.r, bg.g, bg.b
                );
            }
            if cell.style.bold {
                output.push_str("\x1b[1m");
            }
            active = Some(cell.style);
        }
        output.push(cell.ch);
    }
    output.push_str("\x1b[0m");
}

#[cfg(test)]
mod tests;
