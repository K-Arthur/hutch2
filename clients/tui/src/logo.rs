use crate::cell::{CellBuffer, Style};

pub const MARK_WIDTH: usize = 17;
pub const MARK_HEIGHT: usize = 14;
pub const WORDMARK_PIXEL_WIDTH: usize = 32;
pub const WORDMARK_PIXEL_HEIGHT: usize = 7;

const fn bits(start: usize, end: usize) -> u32 {
    (((1u64 << (end - start)) - 1) << start) as u32
}

const ROW_0: u32 = bits(5, 13);
const ROW_1: u32 = bits(3, 15);
const ROW_2: u32 = bits(2, 16);
const ROW_3: u32 = bits(1, 17);
const ROW_4: u32 = bits(1, 4) | bits(14, 17);
const ROW_5: u32 = bits(1, 3) | bits(5, 7) | bits(11, 13) | bits(15, 17);
const ROW_6: u32 = ROW_5;
const ROW_7: u32 = ROW_4;
const ROW_8: u32 = bits(1, 17);
const ROW_9: u32 = ROW_8;
const ROW_10: u32 = bits(2, 5) | bits(7, 11) | bits(13, 16);
const ROW_11: u32 = ROW_10;
const ROW_12: u32 = bits(3, 5) | bits(8, 10) | bits(13, 15);

pub const MARK_ROWS: [u32; MARK_HEIGHT] = [
    ROW_0, ROW_1, ROW_2, ROW_3, ROW_4, ROW_5, ROW_6, ROW_7, ROW_8, ROW_9, ROW_10, ROW_11, ROW_12, 0,
];

const GLYPH_H: [u8; 7] = [0x01, 0x01, 0x0D, 0x13, 0x11, 0x11, 0x11];
const GLYPH_U: [u8; 7] = [0x00, 0x00, 0x11, 0x11, 0x11, 0x11, 0x16];
const GLYPH_T: [u8; 7] = [0x04, 0x04, 0x1F, 0x04, 0x04, 0x04, 0x18];
const GLYPH_C: [u8; 7] = [0x00, 0x00, 0x0E, 0x11, 0x01, 0x11, 0x0E];

pub const LETTER_OFFSETS: [usize; 5] = [0, 6, 12, 18, 24];
pub const PERIOD_COLUMN: usize = 30;

pub fn wordmark_row(row: usize) -> u32 {
    if row >= WORDMARK_PIXEL_HEIGHT {
        return 0;
    }
    let glyphs = [
        GLYPH_H[row],
        GLYPH_U[row],
        GLYPH_T[row],
        GLYPH_C[row],
        GLYPH_H[row],
    ];
    let mut mask = 0u32;
    for (index, offset) in LETTER_OFFSETS.iter().enumerate() {
        mask |= u32::from(glyphs[index]) << offset;
    }
    if row >= 5 {
        mask |= 3u32 << PERIOD_COLUMN;
    }
    mask
}

pub fn unicode_width() -> usize {
    MARK_WIDTH
}

pub fn unicode_height() -> usize {
    12
}

pub fn logo_width(unicode: bool) -> usize {
    if unicode { MARK_WIDTH } else { 6 }
}

pub fn logo_height(unicode: bool) -> usize {
    if unicode { 12 } else { 1 }
}

pub fn wordmark_width(unicode: bool) -> usize {
    if unicode { 16 } else { 6 }
}

pub fn wordmark_height(unicode: bool) -> usize {
    if unicode { 4 } else { 1 }
}

pub fn draw_wordmark_only(
    buffer: &mut CellBuffer,
    x: usize,
    y: usize,
    unicode: bool,
    style_text: Style,
    style_primary: Style,
) {
    if !unicode {
        buffer.put_text(x, y, "hutch", style_text, 5);
        buffer.set(x + 5, y, '.', style_primary);
        return;
    }
    draw_wordmark(buffer, x, y, style_text, style_primary);
}

pub fn draw_logo(
    buffer: &mut CellBuffer,
    x: usize,
    y: usize,
    unicode: bool,
    style_primary: Style,
    style_text: Style,
) {
    if !unicode {
        buffer.put_text(x, y, "hutch", style_text, 5);
        buffer.set(x + 5, y, '.', style_primary);
        return;
    }
    draw_mark(buffer, x, y, style_primary);
    draw_wordmark(buffer, x, y + 8, style_text, style_primary);
}

fn draw_mark(buffer: &mut CellBuffer, x: usize, y: usize, style: Style) {
    for cell_y in 0..7 {
        let top = MARK_ROWS[cell_y * 2];
        let bottom = MARK_ROWS[cell_y * 2 + 1];
        for cell_x in 0..MARK_WIDTH {
            let upper = bit(top, cell_x);
            let lower = bit(bottom, cell_x);
            if !upper && !lower {
                continue;
            }
            let ch = match (upper, lower) {
                (true, true) => '\u{2588}',
                (true, false) => '\u{2580}',
                (false, true) => '\u{2584}',
                (false, false) => continue,
            };
            buffer.set(x + cell_x, y + cell_y, ch, style);
        }
    }
}

fn draw_wordmark(
    buffer: &mut CellBuffer,
    x: usize,
    y: usize,
    style_text: Style,
    style_primary: Style,
) {
    for cell_y in 0..4 {
        for cell_x in 0..16 {
            let code = quadrant_code(cell_x, cell_y);
            if code == 0 {
                continue;
            }
            let style = if cell_x * 2 >= PERIOD_COLUMN {
                style_primary
            } else {
                style_text
            };
            buffer.set(x + cell_x, y + cell_y, quadrant_char(code), style);
        }
    }
}

fn quadrant_code(cell_x: usize, cell_y: usize) -> u8 {
    let top = wordmark_row(cell_y * 2);
    let bottom = wordmark_row(cell_y * 2 + 1);
    let mut code = 0u8;
    if bit(top, cell_x * 2) {
        code |= 1;
    }
    if bit(top, cell_x * 2 + 1) {
        code |= 2;
    }
    if bit(bottom, cell_x * 2) {
        code |= 4;
    }
    if bit(bottom, cell_x * 2 + 1) {
        code |= 8;
    }
    code
}

fn bit(row: u32, column: usize) -> bool {
    column < 32 && (row & (1u32 << column)) != 0
}

fn quadrant_char(code: u8) -> char {
    const GLYPHS: [char; 16] = [
        ' ', '\u{2598}', '\u{259d}', '\u{2580}', '\u{2596}', '\u{258c}', '\u{259e}', '\u{259b}',
        '\u{2597}', '\u{259a}', '\u{2590}', '\u{259c}', '\u{2584}', '\u{2599}', '\u{259f}',
        '\u{2588}',
    ];
    GLYPHS[usize::from(code.min(15))]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mark_rows_stay_within_seventeen_columns() {
        for (row, mask) in MARK_ROWS.iter().enumerate() {
            assert!(*mask <= 0x1ffff, "row {row} spills past 17 bits");
        }
        assert_eq!(MARK_ROWS[13], 0);
    }

    #[test]
    fn wordmark_rows_place_the_period_at_the_baseline() {
        assert_eq!(wordmark_row(0) & 0x1f, 0x01);
        assert_eq!(wordmark_row(5) & (3 << 30), 3 << 30);
        assert_eq!(wordmark_row(4) & (3 << 30), 0);
    }

    #[test]
    fn logo_renders_inside_a_small_buffer() {
        let mut buffer = CellBuffer::new(30, 20, Style::new());
        draw_logo(
            &mut buffer,
            2,
            1,
            true,
            Style::new().fg(crate::theme::Role::Primary),
            Style::new(),
        );
        let lines = buffer.lines();
        assert!(lines[1].chars().any(|ch| ch != ' '));
        assert!(lines[9].chars().any(|ch| ch != ' '));
    }
}
