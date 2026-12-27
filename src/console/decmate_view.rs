// vim: ts=4:sw=4:expandtab:
/*
 * Copyright (c) 2026 Travis Geiselbrecht
 *
 * Use of this source code is governed by a MIT-style
 * license that can be found in the LICENSE file or at
 * https://opensource.org/licenses/MIT
 */
//! The DECmate II's screen as it is seen: a [`Frame`] of its video's drawn
//! into a [`Framebuffer`] with the character generator's own dots.
//!
//! A character is a cell of ten dots by ten scan lines, of which the rom has
//! eight; the last two are blank, or lit with the eighth. A scan line is two
//! pixels tall, the second dimmer. The attributes are the specification's
//! (4.2.2 and 4.2.5.18): bold is a level of brightness up, blink alternates
//! with a level down, reverse and the reversed screen swap which of the
//! character and its background is lit, and the underline is scan line 8
//! from one edge of the cell to the other. The levels' colors are invented.

use super::surface::{Color, Framebuffer, Surface};
use crate::dev::decmate_video::{attr, control, Frame, Row, RowSize, Screen};

const CELL_DOTS: usize = 10;
const CELL_LINES: usize = 10;
const UNDERLINE: usize = 8;
const LINE_H: usize = 2;
const MARGIN: usize = 24;

/// The four levels, no light first, and the scan line under each.
const LEVELS: [[Color; 2]; 4] = [
    [Color::RGB(0x0b, 0x0d, 0x0c); 2],
    [Color::RGB(0x6c, 0x74, 0x70), Color::RGB(0x3c, 0x40, 0x3e)],
    [Color::RGB(0xb4, 0xbe, 0xb8), Color::RGB(0x62, 0x68, 0x65)],
    [Color::RGB(0xf4, 0xff, 0xfa), Color::RGB(0x86, 0x8c, 0x89)],
];

pub struct DecmateView {
    screen: Screen,
    /// The character generator, sixteen lines a character.
    font: Vec<u8>,
    frame: Frame,
    needs_redraw: bool,
}

impl DecmateView {
    /// The picture of 80 columns, which wider rows are squeezed into.
    pub const WIDTH: u32 = (80 * CELL_DOTS + 2 * MARGIN) as u32;
    pub const HEIGHT: u32 = (24 * CELL_LINES * LINE_H + 2 * MARGIN) as u32;

    pub fn new(screen: Screen, font: Vec<u8>) -> Self {
        DecmateView { frame: screen.frame(), screen, font, needs_redraw: true }
    }

    pub fn invalidate(&mut self) {
        self.needs_redraw = true;
    }

    /// Whether the screen wants drawing again.
    pub fn take_redraw(&mut self) -> bool {
        if let Some(frame) = self.screen.take() {
            self.frame = frame;
            self.needs_redraw = true;
        }
        std::mem::take(&mut self.needs_redraw)
    }

    /// The picture: a dot to a pixel, so as wide as the rows are.
    pub fn render(&self) -> Framebuffer {
        let columns = self.frame.columns.max(80);
        let mut fb = Framebuffer::new((columns * CELL_DOTS + 2 * MARGIN) as u32, Self::HEIGHT);
        fb.clear(LEVELS[0][0]);
        for (n, row) in self.frame.rows.iter().enumerate().take(24) {
            let cursor = self.frame.cursor.filter(|c| c.0 == n).map(|c| c.1);
            self.row(&mut fb, MARGIN + n * CELL_LINES * LINE_H, row, cursor);
        }
        fb
    }

    fn row(&self, fb: &mut Framebuffer, y0: usize, row: &Row, cursor: Option<usize>) {
        // a row of wide characters has half as many
        let wide = if row.size == RowSize::Normal { 1 } else { 2 };
        for (column, &cell) in row.cells.iter().enumerate().take(row.cells.len() / wide) {
            let x0 = MARGIN + column * CELL_DOTS * wide;
            for y in 0..CELL_LINES {
                let line = match row.size {
                    RowSize::Normal | RowSize::Wide => y,
                    RowSize::Top => y / 2,
                    RowSize::Bottom => (y + CELL_LINES) / 2,
                };
                let (dots, ink, paper) = self.line(cell, line, cursor == Some(column));
                for dot in 0..CELL_DOTS {
                    let level = if dots >> (CELL_DOTS - 1 - dot) & 1 != 0 { ink } else { paper };
                    if level != 0 {
                        for (n, color) in LEVELS[level].into_iter().enumerate() {
                            fb.fill_rect((x0 + dot * wide) as i32, (y0 + y * LINE_H + n) as i32, wide as u32, 1, color);
                        }
                    }
                }
            }
        }
    }

    /// A scan line of a cell: its ten dots, first dot highest, and the levels
    /// of those that are on and off.
    fn line(&self, cell: u16, line: usize, cursor: bool) -> (u16, usize, usize) {
        let on = |bit| self.frame.control & bit != 0;
        let extended = on(control::EXTENDED);
        let code = (cell & 0o377) as usize;
        let byte = if extended && cell & attr::BLINK != 0 {
            if on(control::USER_SET) {
                self.frame.user.get((code & 0o177) * 16 + line)
            } else {
                self.font.get((0o400 | code) * 16 + line)
            }
        } else {
            self.font.get(code * 16 + line)
        };
        let byte = byte.copied().unwrap_or(0) as u16;
        let mut dots = byte << 2 | if byte & 1 != 0 { 0b11 } else { 0 };
        if line == UNDERLINE && cell & attr::UNDERLINE != 0 {
            dots = 0o1777;
        }
        if cursor && (line == UNDERLINE || !on(control::UNDERLINE_CURSOR)) {
            dots ^= 0o1777;
        }
        let blinks = !extended && cell & attr::BLINK != 0;
        let level = 2 + (cell & attr::BOLD != 0) as usize - (blinks && self.frame.dim) as usize;
        if (cell & attr::REVERSE != 0) != on(control::REVERSE) {
            (dots, 0, level)
        } else {
            (dots, level, 0)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A generator whose every character has its own code on every line.
    fn font() -> Vec<u8> {
        (0..512 * 16).map(|n| (n / 16) as u8).collect()
    }

    fn view(cells: &[u16], size: RowSize, control: u16) -> DecmateView {
        let mut v = DecmateView::new(Screen::default(), font());
        let mut row = Row { size, cells: cells.to_vec() };
        row.cells.resize(80, 0);
        v.frame = Frame { columns: 80, rows: vec![row], control, user: vec![0o252; 128 * 16], ..Frame::default() };
        v
    }

    /// The level of a pixel, and whether it is on the dimmer scan line.
    fn at(fb: &Framebuffer, x: usize, y: usize) -> (usize, usize) {
        let o = ((MARGIN + y) * fb.width as usize + MARGIN + x) * 4;
        let p = &fb.pixels[o..o + 3];
        let found = LEVELS.iter().enumerate().flat_map(|(l, c)| [(l, 0, c[0]), (l, 1, c[1])]);
        found.into_iter().find(|(_, _, c)| p == [c.r, c.g, c.b]).map(|(l, n, _)| (l, n)).unwrap()
    }

    /// The levels across the ten dots of a cell on scan line `line`.
    fn across(fb: &Framebuffer, column: usize, line: usize) -> Vec<usize> {
        (0..10).map(|x| at(fb, column * 10 + x, line * 2).0).collect()
    }

    #[test]
    fn a_cell_is_the_generators_eight_dots_and_two_more() {
        let fb = view(&[0o202, 0o3], RowSize::Normal, 0).render();
        assert_eq!(across(&fb, 0, 4), [2, 0, 0, 0, 0, 0, 2, 0, 0, 0]);
        assert_eq!(across(&fb, 1, 4), [0, 0, 0, 0, 0, 0, 2, 2, 2, 2], "filled on the right");
        assert_eq!((at(&fb, 0, 8), at(&fb, 0, 9)), ((2, 0), (2, 1)), "two pixels tall");
        assert_eq!((fb.width, fb.height), (DecmateView::WIDTH, DecmateView::HEIGHT));
    }

    #[test]
    fn the_attributes_are_levels_and_which_of_two_is_lit() {
        use attr::*;
        let cells = [0o200, 0o200 | BOLD, 0o200 | BLINK, 0o200 | BOLD | BLINK, 0o200 | REVERSE, 0o200 | BOLD | REVERSE];
        let first_two = |v: &DecmateView| {
            let fb = v.render();
            (0..6).map(|c| (across(&fb, c, 0)[0], across(&fb, c, 0)[1])).collect::<Vec<_>>()
        };
        let mut v = view(&cells, RowSize::Normal, 0);
        assert_eq!(first_two(&v), [(2, 0), (3, 0), (2, 0), (3, 0), (0, 2), (0, 3)]);
        v.frame.dim = true;
        assert_eq!(first_two(&v)[2..4], [(1, 0), (2, 0)]);
        v.frame.control = control::REVERSE;
        assert_eq!(first_two(&v), [(0, 2), (0, 3), (0, 1), (0, 2), (2, 0), (3, 0)]);
    }

    #[test]
    fn the_underline_and_the_cursor() {
        let mut v = view(&[attr::UNDERLINE, 0], RowSize::Normal, 0);
        let fb = v.render();
        assert_eq!((across(&fb, 0, 8), across(&fb, 0, 7)), (vec![2; 10], vec![0; 10]));
        v.frame.cursor = Some((0, 1));
        let fb = v.render();
        assert_eq!((across(&fb, 1, 0), across(&fb, 1, 9), across(&fb, 2, 0)), (vec![2; 10], vec![2; 10], vec![0; 10]));
        v.frame.control = control::UNDERLINE_CURSOR;
        let fb = v.render();
        assert_eq!((across(&fb, 1, 0), across(&fb, 1, 8)), (vec![0; 10], vec![2; 10]));
    }

    /// The ninth bit is the rom's upper half or the user's characters, and
    /// no blink.
    #[test]
    fn the_ninth_bit_of_a_code() {
        let mut v = view(&[attr::BLINK | 0o1], RowSize::Normal, control::EXTENDED);
        v.font[0o401 * 16] = 0o360;
        v.frame.dim = true;
        assert_eq!(across(&v.render(), 0, 0), [2, 2, 2, 2, 0, 0, 0, 0, 0, 0]);
        v.frame.control |= control::USER_SET;
        assert_eq!(across(&v.render(), 0, 0), [2, 0, 2, 0, 2, 0, 2, 0, 0, 0]);
    }

    #[test]
    fn wide_and_tall_rows() {
        let line = |size, y: usize| {
            let mut v = view(&[0, 0], size, 0);
            // character 0 has a dot on line 3 and another on line 7
            v.font[3] = 0o200;
            v.font[7] = 0o100;
            let fb = v.render();
            (0..5).map(|x| at(&fb, x, y * 2).0).collect::<Vec<_>>()
        };
        assert_eq!(line(RowSize::Normal, 3), [2, 0, 0, 0, 0]);
        assert_eq!(line(RowSize::Wide, 3), [2, 2, 0, 0, 0]);
        assert_eq!([5, 6, 7, 8].map(|y| line(RowSize::Top, y)[0]), [0, 2, 2, 0]);
        assert_eq!([3, 4, 5, 6].map(|y| line(RowSize::Bottom, y)[2]), [0, 2, 2, 0]);
        let mut v = view(&[0o200; 80], RowSize::Wide, 0);
        v.frame.columns = 80;
        assert_eq!(at(&v.render(), 78 * 10, 0).0, 2, "the fortieth character");
    }

    #[test]
    fn a_wide_screen_is_a_wider_picture() {
        let mut v = view(&[], RowSize::Normal, 0);
        v.frame.columns = 132;
        assert_eq!(v.render().width, 132 * 10 + 48);
        v.frame.rows.clear();
        assert!(v.render().pixels.chunks(4).all(|p| p[0] == LEVELS[0][0].r), "a blank screen");
    }
}
