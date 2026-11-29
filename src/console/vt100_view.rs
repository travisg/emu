// vim: ts=4:sw=4:expandtab:
/*
 * Copyright (c) 2026 Travis Geiselbrecht
 *
 * Use of this source code is governed by a MIT-style
 * license that can be found in the LICENSE file or at
 * https://opensource.org/licenses/MIT
 */
//! A VT100's [`Screen`] as it is seen: the 80 by 24 cells drawn into a
//! [`Framebuffer`], which the SDL window ([`super::vt100_window`]) puts on
//! a texture and the web page on a canvas.
//!
//! Each dot of the 8x13 character is two pixels wide and two scan lines
//! tall, the second line dimmer, for the raster a CRT draws; bold is the
//! brighter intensity, reverse lights the cell behind dark characters,
//! underscore is a line under the baseline, and blink and the cursor -- a
//! blinking block, the VT100's default -- go on and off with
//! [`ScreenView::tick`]. The phosphor's color is invented.

use super::surface::{Color, Framebuffer, Surface};
use super::vt100::{attr, Screen, COLS, ROWS};
use super::vt100_font::{BASELINE, GLYPHS, GLYPH_H, GLYPH_W};

const DOT_W: usize = 2;
const DOT_H: usize = 2;
const MARGIN: usize = 24;
/// Half a period of the cursor's and blink's flashing, in milliseconds.
const BLINK_MS: u64 = 530;

/// The glass, between and around the characters.
pub const BACKGROUND: Color = Color::RGB(0x0b, 0x0d, 0x0c);
const NORMAL: Color = Color::RGB(0xb4, 0xbe, 0xb8);
const BOLD: Color = Color::RGB(0xf4, 0xff, 0xfa);
/// The scan line under each lit one, as a share of it in 256ths.
const SCAN_SHARE: u16 = 140;

pub struct ScreenView {
    screen: Screen,
    /// The cursor and blinking cells are showing.
    blink_on: bool,
    /// Something other than the guest changed what shows: the first frame,
    /// a blink.
    needs_redraw: bool,
}

impl ScreenView {
    pub const WIDTH: u32 = (COLS * GLYPH_W * DOT_W + 2 * MARGIN) as u32;
    pub const HEIGHT: u32 = (ROWS * GLYPH_H * DOT_H + 2 * MARGIN) as u32;

    pub fn new(screen: Screen) -> Self {
        ScreenView { screen, blink_on: true, needs_redraw: true }
    }

    pub fn screen(&self) -> &Screen {
        &self.screen
    }

    /// The time, in milliseconds from any start: the cursor and blinking
    /// text flash by it.
    pub fn tick(&mut self, now_ms: u64) {
        let on = (now_ms / BLINK_MS).is_multiple_of(2);
        if on != self.blink_on {
            self.blink_on = on;
            let flashes = self.screen.with(|t| t.cursor_visible() || t.any_blink());
            self.needs_redraw |= flashes;
        }
    }

    /// Draw it again whatever changed: the window was uncovered or resized.
    pub fn invalidate(&mut self) {
        self.needs_redraw = true;
    }

    /// Whether the screen wants drawing again.
    pub fn take_redraw(&mut self) -> bool {
        let guest = self.screen.take_dirty();
        std::mem::take(&mut self.needs_redraw) | guest
    }

    /// The screen, drawn into `fb`, which is [`Self::WIDTH`] by
    /// [`Self::HEIGHT`].
    pub fn render(&self, fb: &mut Framebuffer) {
        fb.clear(BACKGROUND);
        self.screen.with(|t| {
            let (crow, ccol) = t.cursor();
            let cursor = t.cursor_visible() && self.blink_on;
            for row in 0..ROWS {
                for col in 0..COLS {
                    let cell = t.cell(row, col);
                    let ink = if cell.attr & attr::BOLD != 0 { BOLD } else { NORMAL };
                    let shown = cell.attr & attr::BLINK == 0 || self.blink_on;
                    let mut flip = cell.attr & attr::REVERSE != 0;
                    if cursor && (row, col) == (crow, ccol) {
                        flip = !flip;
                    }
                    let x0 = MARGIN + col * GLYPH_W * DOT_W;
                    let y0 = MARGIN + row * GLYPH_H * DOT_H;
                    for (y, &row) in GLYPHS[cell.glyph as usize].iter().enumerate() {
                        let mut bits = if shown { row } else { 0 };
                        if shown && cell.attr & attr::UNDERLINE != 0 && y == BASELINE + 1 {
                            bits = 0xff;
                        }
                        if flip {
                            bits = !bits;
                        }
                        if bits != 0 {
                            dots(fb, x0, y0 + y * DOT_H, bits, ink);
                        }
                    }
                }
            }
        });
    }
}

/// A row of a character's dots, bit 7 leftmost: each `DOT_W` pixels wide,
/// a lit scan line over a dimmer one.
fn dots(fb: &mut Framebuffer, x0: usize, y: usize, bits: u8, ink: Color) {
    let scan = |c: u8| (c as u16 * SCAN_SHARE / 256) as u8;
    let dim = Color::RGB(scan(ink.r), scan(ink.g), scan(ink.b));
    for x in 0..GLYPH_W {
        if bits & (0x80 >> x) != 0 {
            let px = (x0 + x * DOT_W) as i32;
            fb.fill_rect(px, y as i32, DOT_W as u32, 1, ink);
            fb.fill_rect(px, y as i32 + 1, DOT_W as u32, DOT_H as u32 - 1, dim);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lit(fb: &Framebuffer, x0: usize, y0: usize, w: usize, h: usize) -> usize {
        let mut n = 0;
        for y in y0..y0 + h {
            for x in x0..x0 + w {
                let o = (y * fb.width as usize + x) * 4;
                if fb.pixels[o..o + 3] != [BACKGROUND.r, BACKGROUND.g, BACKGROUND.b] {
                    n += 1;
                }
            }
        }
        n
    }

    const CELL_W: usize = GLYPH_W * DOT_W;
    const CELL_H: usize = GLYPH_H * DOT_H;

    fn cell_lit(fb: &Framebuffer, row: usize, col: usize) -> usize {
        lit(fb, MARGIN + col * CELL_W, MARGIN + row * CELL_H, CELL_W, CELL_H)
    }

    #[test]
    fn characters_land_in_their_cells() {
        let screen = Screen::new();
        let mut v = ScreenView::new(screen.clone());
        assert!(v.take_redraw(), "the first frame");
        assert!(!v.take_redraw());
        screen.feed(b"\x1b[?25l\x1b[3;5HR");
        assert!(v.take_redraw(), "the guest wrote");
        let mut fb = Framebuffer::new(ScreenView::WIDTH, ScreenView::HEIGHT);
        v.render(&mut fb);
        assert!(cell_lit(&fb, 2, 4) > 20, "an R");
        assert_eq!(cell_lit(&fb, 2, 5), 0);
        assert_eq!(lit(&fb, 0, 0, fb.width as usize, MARGIN), 0, "nothing in the margin");
    }

    /// Reverse lights the cell, and the cursor flashes as a block that
    /// reverses what is under it.
    #[test]
    fn reverse_and_the_cursor_flash() {
        let screen = Screen::new();
        let mut v = ScreenView::new(screen.clone());
        screen.feed(b"\x1b[7m \x1b[m");
        let mut fb = Framebuffer::new(ScreenView::WIDTH, ScreenView::HEIGHT);
        v.tick(0);
        v.render(&mut fb);
        assert_eq!(cell_lit(&fb, 0, 0), CELL_W * CELL_H, "a reversed space is all lit");
        assert_eq!(cell_lit(&fb, 0, 1), CELL_W * CELL_H, "the cursor's block, on");
        v.take_redraw();
        v.tick(BLINK_MS);
        assert!(v.take_redraw(), "the cursor flashed");
        v.render(&mut fb);
        assert_eq!(cell_lit(&fb, 0, 1), 0, "and is off");
        screen.feed(b"\x1b[?25l");
        v.take_redraw();
        v.tick(2 * BLINK_MS);
        assert!(!v.take_redraw(), "no cursor and nothing blinking: nothing to flash");
    }

    #[test]
    fn bold_is_brighter_and_underscore_underlines() {
        let screen = Screen::new();
        let v = ScreenView::new(screen.clone());
        screen.feed(b"\x1b[?25l\x1b[1mI\x1b[0;4m ");
        let mut fb = Framebuffer::new(ScreenView::WIDTH, ScreenView::HEIGHT);
        v.render(&mut fb);
        let brightest = fb.pixels.chunks(4).map(|p| p[1]).max().unwrap();
        assert_eq!(brightest, BOLD.g);
        assert_eq!(cell_lit(&fb, 0, 1), CELL_W * DOT_H, "one dot row under the baseline");
    }
}
