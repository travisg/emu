// vim: ts=4:sw=4:expandtab:
/*
 * Copyright (c) 2026 Travis Geiselbrecht
 *
 * Use of this source code is governed by a MIT-style
 * license that can be found in the LICENSE file or at
 * https://opensource.org/licenses/MIT
 */
//! A DEC VT100's screen: the console terminal of either Altair.
//!
//! A [`Screen`] is the [`Paper`](super::Paper) shape -- a `Clone` handle
//! over a mutex plus a dirty flag, written by the CPU thread through the
//! console's `Write` sink and drawn by the window on the main thread or by
//! the web page. Inside it a [`Terminal`] is 80 columns by 24 lines of
//! cells and the parser that turns the guest's bytes into what a VT100 does
//! with them, written from the *VT100 User Guide* (EK-VT100-UG, chapter 3):
//!
//! - controls: BEL, BS, HT, LF/VT/FF (an index, with a carriage return too
//!   in newline mode), CR, SO/SI (G1 and G0), CAN/SUB ending a sequence, and
//!   ESC; DEL and the rest do nothing;
//! - `ESC D` index, `M` reverse index, `E` next line, `7`/`8` save and
//!   restore the cursor with its rendition and character sets, `H` a tab
//!   stop, `c` reset, `Z` identify, `(`/`)` designate G0/G1 (`B` ASCII, `A`
//!   the UK set, `0` the Special Graphics' line drawing), `#8` the
//!   alignment screen of E's;
//! - CSI `A`-`D` cursor moves, `H`/`f` cursor position, `J`/`K` erase in
//!   display and line, `m` the renditions (bold, underscore, blink,
//!   reverse), `r` the scrolling region, `g` clearing tab stops, `c` device
//!   attributes, `n` status and cursor position reports, and `h`/`l` the
//!   modes: newline (20) and the private cursor keys (`?1`), origin (`?6`),
//!   autowrap (`?7`) and the cursor's visibility (`?25`, the VT220's, which
//!   software written for both sends).
//!
//! That is the set CP/M software installed for a VT100 sends: SuperCalc 2
//! keeps to cursor position, the erases and the renditions, and the
//! Altair Clone's LADDER and CATCHUM to cursor position and erase. What the
//! VT100 does not have -- the VT102's insert and delete line and character
//! among them -- it ignores, and so does this, as it does the VT52 mode,
//! double-size lines, the keypad's application mode and smooth scroll.
//!
//! The last column wraps late, as the VT100 does: a character written there
//! leaves the cursor on it, and the next printable one starts the next line,
//! so a program that writes all 80 columns of a line and then a CR LF does
//! not get a blank line. Answers to the guest (identify, the reports) wait
//! in the terminal until its host takes them for the keyboard
//! ([`Screen::take_replies`]).
//!
//! The parser takes whatever the guest sends: seven bits of each byte (the
//! eighth is parity to a VT100, and the 8800's port is raw), parameters
//! saturating, at most sixteen of them, and every move clamped to the
//! screen.

use super::vt100_font::SPECIAL_FIRST;
use std::io::{self, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

pub const COLS: usize = 80;
pub const ROWS: usize = 24;

/// A cell's renditions.
pub mod attr {
    pub const BOLD: u8 = 1 << 0;
    pub const UNDERLINE: u8 = 1 << 1;
    pub const BLINK: u8 = 1 << 2;
    pub const REVERSE: u8 = 1 << 3;
}

/// One character position: the glyph shown (an index into
/// [`super::vt100_font::GLYPHS`]) and its renditions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Cell {
    pub glyph: u8,
    pub attr: u8,
}

const BLANK: Cell = Cell { glyph: 0, attr: 0 };
const MAX_PARAMS: usize = 16;
/// The largest parameter kept; the VT100 itself takes up to 16383.
const MAX_PARAM: u16 = 9999;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Charset {
    Ascii,
    Uk,
    Special,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Ground,
    Escape,
    /// An escape sequence with its intermediate, waiting for the final.
    EscInter(u8),
    Csi,
    /// A control sequence this terminal has no use for, to its final.
    CsiIgnore,
}

/// What DECSC keeps.
#[derive(Clone, Copy)]
struct Saved {
    row: usize,
    col: usize,
    attr: u8,
    g: [Charset; 2],
    shift_out: bool,
    origin: bool,
}

pub struct Terminal {
    cells: [[Cell; COLS]; ROWS],
    row: usize,
    col: usize,
    /// A character went into the last column: the next printable one wraps
    /// first.
    wrap_pending: bool,
    attr: u8,
    g: [Charset; 2],
    /// SO is in force: G1 is the characters, else G0.
    shift_out: bool,
    /// The scrolling region, first and last line, inclusive.
    top: usize,
    bottom: usize,
    tabs: [bool; COLS],
    /// DECOM: cursor positions are within the scrolling region.
    origin: bool,
    /// DECAWM.
    autowrap: bool,
    /// DECCKM: the cursor keys send their application codes.
    cursor_keys_application: bool,
    /// LNM: a line feed returns the carriage too, and Return sends CR LF.
    newline: bool,
    cursor_visible: bool,
    saved: Option<Saved>,
    state: State,
    params: Vec<u16>,
    /// The parameter being read has a digit.
    param_open: bool,
    private: Option<u8>,
    replies: Vec<u8>,
    bells: u32,
}

impl Default for Terminal {
    fn default() -> Self {
        Self::new()
    }
}

impl Terminal {
    pub fn new() -> Self {
        let mut t = Terminal {
            cells: [[BLANK; COLS]; ROWS],
            row: 0,
            col: 0,
            wrap_pending: false,
            attr: 0,
            g: [Charset::Ascii; 2],
            shift_out: false,
            top: 0,
            bottom: ROWS - 1,
            tabs: [false; COLS],
            origin: false,
            autowrap: true,
            cursor_keys_application: false,
            newline: false,
            cursor_visible: true,
            saved: None,
            state: State::Ground,
            params: Vec::new(),
            param_open: false,
            private: None,
            replies: Vec::new(),
            bells: 0,
        };
        t.reset_tabs();
        t
    }

    /// Power on, or `ESC c`: the screen blank, every mode at its default,
    /// a tab stop every eight columns.
    fn reset(&mut self) {
        let bells = self.bells;
        *self = Terminal::new();
        self.bells = bells;
    }

    fn reset_tabs(&mut self) {
        for (c, t) in self.tabs.iter_mut().enumerate() {
            *t = c % 8 == 0 && c > 0;
        }
    }

    pub fn cell(&self, row: usize, col: usize) -> Cell {
        self.cells[row][col]
    }

    /// Where the cursor is, line and column from 0.
    pub fn cursor(&self) -> (usize, usize) {
        (self.row, self.col)
    }

    pub fn cursor_visible(&self) -> bool {
        self.cursor_visible
    }

    /// Whether any cell blinks, so a host knows the screen changes with the
    /// blink as well as with the cursor.
    pub fn any_blink(&self) -> bool {
        self.cells.iter().flatten().any(|c| c.attr & attr::BLINK != 0)
    }

    /// How many times the guest has rung the bell.
    pub fn bells(&self) -> u32 {
        self.bells
    }

    /// What the keyboard sends for a cursor key, 'A' up, 'B' down, 'C'
    /// right, 'D' left: `ESC [` in cursor mode, `ESC O` in application mode.
    pub fn cursor_key(&self, key: u8) -> [u8; 3] {
        [0x1b, if self.cursor_keys_application { b'O' } else { b'[' }, key]
    }

    /// What Return sends: CR, or CR LF in newline mode.
    pub fn return_key(&self) -> &'static [u8] {
        if self.newline {
            b"\r\n"
        } else {
            b"\r"
        }
    }

    /// The answers the terminal has for the guest, taken.
    pub fn take_replies(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.replies)
    }

    /// A line of the screen as text, the line drawing as its Unicode.
    pub fn line_text(&self, row: usize) -> String {
        self.cells[row]
            .iter()
            .map(|c| {
                let g = c.glyph as usize;
                if g < SPECIAL_FIRST {
                    (0x20 + g as u8) as char
                } else {
                    char::from_u32(SPECIAL_UNICODE[g - SPECIAL_FIRST]).unwrap_or('?')
                }
            })
            .collect()
    }

    /// One byte from the guest.
    pub fn feed(&mut self, byte: u8) {
        let b = byte & 0x7f;
        // the controls act in the middle of a sequence too
        if b < 0x20 {
            return self.control(b);
        }
        match self.state {
            State::Ground => {
                if b != 0x7f {
                    self.print(b);
                }
            }
            State::Escape => self.escape(b),
            State::EscInter(i) => {
                self.state = State::Ground;
                self.escape_inter(i, b);
            }
            State::Csi | State::CsiIgnore => self.csi_byte(b),
        }
    }

    fn control(&mut self, b: u8) {
        match b {
            0x07 => self.bells = self.bells.wrapping_add(1),
            0x08 => {
                self.col = self.col.saturating_sub(1);
                self.wrap_pending = false;
            }
            0x09 => {
                self.col = (self.col + 1..COLS).find(|&c| self.tabs[c]).unwrap_or(COLS - 1);
                self.wrap_pending = false;
            }
            0x0a..=0x0c => {
                self.index();
                if self.newline {
                    self.col = 0;
                }
            }
            0x0d => {
                self.col = 0;
                self.wrap_pending = false;
            }
            0x0e => self.shift_out = true,
            0x0f => self.shift_out = false,
            0x18 | 0x1a => self.state = State::Ground,
            0x1b => self.state = State::Escape,
            _ => {}
        }
    }

    fn print(&mut self, b: u8) {
        if self.wrap_pending && self.autowrap {
            self.col = 0;
            self.index();
        }
        self.wrap_pending = false;
        let set = self.g[self.shift_out as usize];
        let glyph = match set {
            Charset::Special if (0x5f..=0x7e).contains(&b) => SPECIAL_FIRST + (b - 0x5f) as usize,
            // the UK set's one difference: # is the pound sign
            Charset::Uk if b == b'#' => SPECIAL_FIRST + (0x7d - 0x5f),
            _ => (b - 0x20) as usize,
        };
        self.cells[self.row][self.col] = Cell { glyph: glyph as u8, attr: self.attr };
        if self.col == COLS - 1 {
            self.wrap_pending = self.autowrap;
        } else {
            self.col += 1;
        }
    }

    /// Down a line, scrolling the region at its bottom.
    fn index(&mut self) {
        self.wrap_pending = false;
        if self.row == self.bottom {
            self.cells[self.top..=self.bottom].rotate_left(1);
            self.cells[self.bottom] = [BLANK; COLS];
        } else if self.row < ROWS - 1 {
            self.row += 1;
        }
    }

    /// Up a line, scrolling the region down at its top.
    fn reverse_index(&mut self) {
        self.wrap_pending = false;
        if self.row == self.top {
            self.cells[self.top..=self.bottom].rotate_right(1);
            self.cells[self.top] = [BLANK; COLS];
        } else if self.row > 0 {
            self.row -= 1;
        }
    }

    fn escape(&mut self, b: u8) {
        self.state = State::Ground;
        match b {
            b'[' => {
                self.state = State::Csi;
                self.params.clear();
                self.param_open = false;
                self.private = None;
            }
            0x20..=0x2f => self.state = State::EscInter(b),
            b'D' => self.index(),
            b'M' => self.reverse_index(),
            b'E' => {
                self.col = 0;
                self.index();
            }
            b'7' => {
                self.saved = Some(Saved {
                    row: self.row,
                    col: self.col,
                    attr: self.attr,
                    g: self.g,
                    shift_out: self.shift_out,
                    origin: self.origin,
                })
            }
            b'8' => {
                let s = self.saved.unwrap_or(Saved {
                    row: 0,
                    col: 0,
                    attr: 0,
                    g: [Charset::Ascii; 2],
                    shift_out: false,
                    origin: false,
                });
                (self.row, self.col, self.attr, self.g, self.shift_out, self.origin) =
                    (s.row, s.col, s.attr, s.g, s.shift_out, s.origin);
                self.wrap_pending = false;
            }
            b'H' => self.tabs[self.col] = true,
            b'c' => self.reset(),
            b'Z' => self.replies.extend_from_slice(DEVICE_ATTRIBUTES),
            _ => {}
        }
    }

    fn escape_inter(&mut self, inter: u8, b: u8) {
        let set = match b {
            b'A' => Some(Charset::Uk),
            b'0' => Some(Charset::Special),
            b'B' | b'1' | b'2' => Some(Charset::Ascii),
            _ => None,
        };
        match (inter, b) {
            (b'(', _) => self.g[0] = set.unwrap_or(self.g[0]),
            (b')', _) => self.g[1] = set.unwrap_or(self.g[1]),
            (b'#', b'8') => {
                self.cells = [[Cell { glyph: b'E' - 0x20, attr: 0 }; COLS]; ROWS];
                (self.row, self.col, self.wrap_pending) = (0, 0, false);
            }
            _ => {}
        }
    }

    fn csi_byte(&mut self, b: u8) {
        match b {
            b'0'..=b'9' if self.state == State::Csi => {
                if !self.param_open {
                    self.param_open = true;
                    if self.params.len() == MAX_PARAMS {
                        self.state = State::CsiIgnore;
                        return;
                    }
                    self.params.push(0);
                }
                let p = self.params.last_mut().unwrap();
                *p = (*p as u32 * 10 + (b - b'0') as u32).min(MAX_PARAM as u32) as u16;
            }
            b';' if self.state == State::Csi => {
                if !self.param_open {
                    if self.params.len() == MAX_PARAMS {
                        self.state = State::CsiIgnore;
                        return;
                    }
                    self.params.push(0);
                }
                self.param_open = false;
            }
            0x3c..=0x3f if self.state == State::Csi && self.params.is_empty() && self.private.is_none() => {
                self.private = Some(b);
            }
            0x40..=0x7e => {
                let run = self.state == State::Csi;
                self.state = State::Ground;
                if run {
                    self.csi(b);
                }
            }
            // an intermediate, or a parameter byte out of place
            _ => self.state = State::CsiIgnore,
        }
    }

    /// Parameter `i`, `default` when absent or 0.
    fn param(&self, i: usize, default: u16) -> u16 {
        match self.params.get(i) {
            Some(&0) | None => default,
            Some(&p) => p,
        }
    }

    fn csi(&mut self, b: u8) {
        if let Some(p) = self.private {
            if p == b'?' && (b == b'h' || b == b'l') {
                self.private_modes(b == b'h');
            }
            return;
        }
        let n = self.param(0, 1) as usize;
        match b {
            b'A' => {
                let stop = if self.row >= self.top { self.top } else { 0 };
                self.row = self.row.saturating_sub(n).max(stop);
            }
            b'B' => {
                let stop = if self.row <= self.bottom { self.bottom } else { ROWS - 1 };
                self.row = (self.row + n).min(stop);
            }
            b'C' => self.col = (self.col + n).min(COLS - 1),
            b'D' => self.col = self.col.saturating_sub(n),
            b'H' | b'f' => {
                let (base, last) = if self.origin { (self.top, self.bottom) } else { (0, ROWS - 1) };
                self.row = (base + self.param(0, 1) as usize - 1).min(last);
                self.col = (self.param(1, 1) as usize - 1).min(COLS - 1);
            }
            b'J' => {
                let (r, c) = (self.row, self.col);
                match self.params.first().copied().unwrap_or(0) {
                    0 => {
                        self.cells[r][c..].fill(BLANK);
                        self.cells[r + 1..].iter_mut().for_each(|l| *l = [BLANK; COLS]);
                    }
                    1 => {
                        self.cells[r][..=c].fill(BLANK);
                        self.cells[..r].iter_mut().for_each(|l| *l = [BLANK; COLS]);
                    }
                    2 => self.cells = [[BLANK; COLS]; ROWS],
                    _ => {}
                }
            }
            b'K' => {
                let (r, c) = (self.row, self.col);
                match self.params.first().copied().unwrap_or(0) {
                    0 => self.cells[r][c..].fill(BLANK),
                    1 => self.cells[r][..=c].fill(BLANK),
                    2 => self.cells[r] = [BLANK; COLS],
                    _ => {}
                }
            }
            b'm' => {
                if self.params.is_empty() {
                    self.attr = 0;
                }
                for &p in &self.params {
                    match p {
                        0 => self.attr = 0,
                        1 => self.attr |= attr::BOLD,
                        4 => self.attr |= attr::UNDERLINE,
                        5 => self.attr |= attr::BLINK,
                        7 => self.attr |= attr::REVERSE,
                        _ => {}
                    }
                }
            }
            b'r' => {
                let top = self.param(0, 1) as usize - 1;
                let bottom = (self.param(1, ROWS as u16) as usize).min(ROWS) - 1;
                if top < bottom {
                    (self.top, self.bottom) = (top, bottom);
                    self.row = if self.origin { self.top } else { 0 };
                    self.col = 0;
                }
            }
            b'g' => match self.params.first().copied().unwrap_or(0) {
                0 => self.tabs[self.col] = false,
                3 => self.tabs = [false; COLS],
                _ => {}
            },
            b'h' | b'l' => {
                if self.params.contains(&20) {
                    self.newline = b == b'h';
                }
            }
            b'c' if self.param(0, 0) == 0 => self.replies.extend_from_slice(DEVICE_ATTRIBUTES),
            b'n' => match self.param(0, 0) {
                5 => self.replies.extend_from_slice(b"\x1b[0n"),
                6 => {
                    // a restored cursor may sit above the region origin
                    // mode measures from
                    let row = self.row.saturating_sub(if self.origin { self.top } else { 0 });
                    let report = format!("\x1b[{};{}R", row + 1, self.col + 1);
                    self.replies.extend_from_slice(report.as_bytes());
                }
                _ => {}
            },
            _ => {}
        }
        if b != b'm' {
            self.wrap_pending = false;
        }
    }

    fn private_modes(&mut self, set: bool) {
        for &p in &self.params.clone() {
            match p {
                1 => self.cursor_keys_application = set,
                6 => {
                    self.origin = set;
                    self.row = if set { self.top } else { 0 };
                    self.col = 0;
                    self.wrap_pending = false;
                }
                7 => self.autowrap = set,
                25 => self.cursor_visible = set,
                _ => {}
            }
        }
    }
}

/// A VT100 with no options: what it answers to `ESC [ c` and `ESC Z`.
const DEVICE_ATTRIBUTES: &[u8] = b"\x1b[?1;0c";

/// The Special Graphics glyphs' Unicode, for `line_text`.
const SPECIAL_UNICODE: [u32; 32] = [
    0x00a0, 0x25c6, 0x2592, 0x2409, 0x240c, 0x240d, 0x240a, 0x00b0, 0x00b1, 0x2424, 0x240b, 0x2518, 0x2510, 0x250c,
    0x2514, 0x253c, 0x23ba, 0x23bb, 0x2500, 0x23bc, 0x23bd, 0x251c, 0x2524, 0x2534, 0x252c, 0x2502, 0x2264, 0x2265,
    0x03c0, 0x2260, 0x00a3, 0x00b7,
];

/// The terminal shared between the guest's output and the window that
/// shows it.
#[derive(Clone, Default)]
pub struct Screen(Arc<ScreenShared>);

#[derive(Default)]
struct ScreenShared {
    term: Mutex<Terminal>,
    dirty: AtomicBool,
}

impl Screen {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn feed(&self, bytes: &[u8]) {
        let mut t = self.0.term.lock().unwrap();
        for &b in bytes {
            t.feed(b);
        }
        self.0.dirty.store(true, Ordering::Release);
    }

    /// The terminal as it stands.
    pub fn with<R>(&self, f: impl FnOnce(&Terminal) -> R) -> R {
        f(&self.0.term.lock().unwrap())
    }

    /// Whether the guest has written since the last call.
    pub fn take_dirty(&self) -> bool {
        self.0.dirty.swap(false, Ordering::AcqRel)
    }

    /// The terminal's answers for the guest, for its host to send as keys.
    pub fn take_replies(&self) -> Vec<u8> {
        self.0.term.lock().unwrap().take_replies()
    }
}

impl Write for Screen {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.feed(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn term(bytes: &[u8]) -> Terminal {
        let mut t = Terminal::new();
        for &b in bytes {
            t.feed(b);
        }
        t
    }

    fn line(t: &Terminal, row: usize) -> String {
        t.line_text(row).trim_end().to_string()
    }

    #[test]
    fn text_goes_where_the_cursor_is_and_cr_lf_are_separate() {
        let t = term(b"HELLO\r\nWORLD\rJ");
        assert_eq!(line(&t, 0), "HELLO");
        assert_eq!(line(&t, 1), "JORLD");
        assert_eq!(t.cursor(), (1, 1));
        let t = term(b"AB\nC");
        assert_eq!(line(&t, 1), "  C", "a line feed alone keeps the column");
    }

    #[test]
    fn cursor_position_and_the_erases() {
        let t = term(b"\x1b[2J\x1b[5;10HX\x1b[HY");
        assert_eq!(t.line_text(4).find('X'), Some(9));
        assert_eq!(line(&t, 0), "Y");
        let t = term(b"ABCDEF\x1b[1;3H\x1b[K");
        assert_eq!(line(&t, 0), "AB");
        let t = term(b"ABCDEF\x1b[1;3H\x1b[1K");
        assert_eq!(line(&t, 0), "   DEF");
        let t = term(b"ONE\r\nTWO\r\nTHREE\x1b[2;2H\x1b[J");
        assert_eq!((line(&t, 0), line(&t, 1), line(&t, 2)), ("ONE".into(), "T".into(), "".into()));
        let t = term(b"ONE\r\nTWO\r\nTHREE\x1b[2;2H\x1b[1J");
        assert_eq!((line(&t, 0), line(&t, 1), line(&t, 2)), ("".into(), "  O".into(), "THREE".into()));
    }

    /// SuperCalc's own opening, as captured off the Altair Clone's disk.
    #[test]
    fn supercalc_draws_its_border() {
        let t = term(b"\x1b[2J\x1b[H\x1b[1;5H\x1b[7m\x1b[0m|   A   ||\x1b[2;1H  1|\x1b[23;1H\x1b[0K\x1b[1mWidth:  9");
        assert_eq!(line(&t, 0), "    |   A   ||");
        assert_eq!(line(&t, 1), "  1|");
        assert_eq!(line(&t, 22), "Width:  9");
        assert_eq!(t.cell(22, 0).attr, attr::BOLD);
        assert_eq!(t.cell(0, 4).attr, 0, "reverse turned off again before the text");
    }

    #[test]
    fn renditions_combine_and_reset() {
        let t = term(b"\x1b[1;7mA\x1b[4mB\x1b[mC\x1b[5mD");
        assert_eq!(t.cell(0, 0).attr, attr::BOLD | attr::REVERSE);
        assert_eq!(t.cell(0, 1).attr, attr::BOLD | attr::REVERSE | attr::UNDERLINE);
        assert_eq!(t.cell(0, 2).attr, 0);
        assert_eq!(t.cell(0, 3).attr, attr::BLINK);
        assert!(t.any_blink());
    }

    /// A sequence split across writes is the same sequence.
    #[test]
    fn a_sequence_may_arrive_a_byte_at_a_time() {
        let whole = term(b"\x1b[12;40H*");
        let mut t = Terminal::new();
        for part in [&b"\x1b"[..], b"[1", b"2;", b"4", b"0H", b"*"] {
            for &b in part {
                t.feed(b);
            }
        }
        assert_eq!(t.cursor(), whole.cursor());
        assert_eq!(t.cell(11, 39), whole.cell(11, 39));
        assert_eq!(t.cell(11, 39).glyph, b'*' - 0x20);
    }

    /// The last column wraps late: 80 characters and a CR LF are one line.
    #[test]
    fn the_last_column_wraps_on_the_next_character() {
        let mut t = term(&[b'X'; 80]);
        assert_eq!(t.cursor(), (0, 79), "the cursor stays on the last column");
        for &b in b"\r\nY" {
            t.feed(b);
        }
        assert_eq!(line(&t, 1), "Y", "no blank line between");
        let t = term(&[b'X'; 81]);
        assert_eq!(line(&t, 1), "X");
        assert_eq!(t.cursor(), (1, 1));
        let t = term(b"\x1b[?7l\x1b[1;79HABC");
        assert_eq!(t.line_text(0)[78..].to_string(), "AC", "no wrap: the last column overwritten");
        assert_eq!(line(&t, 1), "");
    }

    #[test]
    fn the_bottom_line_scrolls_and_the_region_holds_the_rest() {
        let mut t = Terminal::new();
        for i in 0..30u8 {
            for &b in format!("L{i}\r\n").as_bytes() {
                t.feed(b);
            }
        }
        assert_eq!(line(&t, 0), "L7");
        assert_eq!(line(&t, 22), "L29");
        assert_eq!(line(&t, 23), "");
        // a region of lines 3-5: the lines outside it stay put
        let mut t = term(b"TOP\x1b[24;1HBOTTOM\x1b[3;5r\x1b[3;1HA\r\nB\r\nC\r\nD");
        assert_eq!((line(&t, 2), line(&t, 3), line(&t, 4)), ("B".into(), "C".into(), "D".into()));
        assert_eq!((line(&t, 0), line(&t, 23)), ("TOP".into(), "BOTTOM".into()));
        // reverse index at the region's top scrolls it down
        for &b in b"\x1b[3;1H\x1bMZ" {
            t.feed(b);
        }
        assert_eq!((line(&t, 2), line(&t, 3), line(&t, 4)), ("Z".into(), "B".into(), "C".into()));
        // origin mode puts line 1 at the region's top
        for &b in b"\x1b[?6h\x1b[1;1HO" {
            t.feed(b);
        }
        assert_eq!(line(&t, 2), "O");
    }

    #[test]
    fn save_restore_tabs_and_line_drawing() {
        let t = term(b"\x1b[5;5H\x1b[1m\x1b7\x1b[H\x1b[mX\x1b8Y");
        assert_eq!(t.cell(4, 4), Cell { glyph: b'Y' - 0x20, attr: attr::BOLD });
        let t = term(b"\tA\tB");
        assert_eq!(t.line_text(0).find('A'), Some(8));
        assert_eq!(t.line_text(0).find('B'), Some(16));
        let t = term(b"\x1b[3g\x1b[1;5H\x1bH\r\tC");
        assert_eq!(t.line_text(0).find('C'), Some(4));
        let t = term(b"\x1b(0lqk\x1b(B q");
        assert_eq!(line(&t, 0), "┌─┐ q");
        let t = term(b"\x1b)0a\x0eq\x0fq");
        assert_eq!(line(&t, 0), "a─q", "SO picks G1, SI G0");
    }

    #[test]
    fn the_terminal_answers_what_it_is_asked() {
        let mut t = term(b"\x1b[c\x1b[5n\x1b[3;7H\x1b[6n\x1bZ");
        assert_eq!(t.take_replies(), b"\x1b[?1;0c\x1b[0n\x1b[3;7R\x1b[?1;0c");
        assert!(t.take_replies().is_empty());
        let t = term(b"\x1b[?1h");
        assert_eq!(t.cursor_key(b'A'), *b"\x1bOA");
        assert_eq!(Terminal::new().cursor_key(b'D'), *b"\x1b[D");
        let t = term(b"\x1b[20hA\nB");
        assert_eq!((line(&t, 0), line(&t, 1)), ("A".into(), "B".into()), "newline mode returns the carriage");
        assert_eq!(t.return_key(), b"\r\n");
    }

    #[test]
    fn what_a_vt100_does_not_do_is_ignored() {
        // the VT102's insert line, a double-width line, an unknown private
        // mode, the VT52's cursor up: none of them moves anything
        let t = term(b"AB\x1b[L\x1b#6\x1b[?99h\x1bAC");
        assert_eq!(line(&t, 0), "ABC");
        let t = term(b"A\x1b[1\x18B");
        assert_eq!(line(&t, 0), "AB", "CAN ends a sequence");
        let mut t = term(b"\x07\x07");
        assert_eq!(t.bells(), 2);
        t.feed(0x1b);
        t.feed(b'c');
        assert_eq!(t.bells(), 2, "a reset leaves the count");
        assert_eq!(line(&t, 0), "");
    }

    /// Huge, missing and far too many parameters, and bytes of every value:
    /// the cursor stays on the screen and nothing panics.
    #[test]
    fn garbage_keeps_the_cursor_on_the_screen() {
        let t = term(b"\x1b[99999;99999H*");
        assert_eq!(t.cursor(), (23, 79));
        let t = term(b"\x1b[;H*\x1b[0;0f");
        assert_eq!(t.cursor(), (0, 0));
        assert_eq!(line(&t, 0), "*");
        let t = term(b"\x1b[999A\x1b[999D\x1b[999B\x1b[999C\x1b[50;1r");
        assert!(t.cursor().0 < ROWS && t.cursor().1 < COLS);
        // origin mode restored by DECRC with the cursor above a new region
        let mut t = term(b"\x1b[5;10r\x1b[?6h\x1b7\x1b[?6l\x1b[15;20r\x1b8\x1b[6n");
        assert_eq!(t.take_replies(), b"\x1b[1;1R");
        let mut many = b"\x1b[".to_vec();
        for _ in 0..100 {
            many.extend_from_slice(b"1;");
        }
        many.extend_from_slice(b"mZ");
        let t = term(&many);
        assert_eq!(line(&t, 0), "Z");
        let mut t = Terminal::new();
        let mut x: u32 = 1;
        for _ in 0..200_000 {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            t.feed(x as u8);
            let (r, c) = t.cursor();
            assert!(r < ROWS && c < COLS && t.top < t.bottom && t.bottom < ROWS);
        }
    }

    #[test]
    fn the_eighth_bit_is_parity() {
        let t = term(&[b'A' | 0x80, 0x9b, b'[', b'2', b'C' | 0x80, b'B']);
        assert_eq!(line(&t, 0), "A  B");
    }

    #[test]
    fn the_shared_screen_marks_itself_dirty() {
        let mut s = Screen::new();
        assert!(!s.take_dirty());
        s.write_all(b"\x1b[c").unwrap();
        assert!(s.take_dirty());
        assert!(!s.take_dirty());
        assert_eq!(s.take_replies(), b"\x1b[?1;0c");
    }
}
